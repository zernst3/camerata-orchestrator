//! Each sample holds a statement that a reader could take for a protection, with one part that the
//! check does not read or can't know: a savepoint, a condition, another role, a helper. The fault
//! under it is asserted as if that statement were not there.

use super::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker;
use super::rls_checker::SupabaseRlsChecker;
use super::search_path_checker::SupabaseFnSearchPathChecker;
use super::whole_reason_tests::{all, all_files, BIKES, LATER, LOOSE, MIGRATION, REMOVE};

const ON: &str = "alter table public.bikes enable row level security;";

/// Each `sql` after `first`, in the same migration.
fn after(first: &str, cases: &[(&'static str, &str)]) -> Vec<(&'static str, String)> {
    let cases = cases.iter();
    cases
        .map(|(name, sql)| (*name, format!("{first}{sql}\n")))
        .collect()
}

// ── Undone back to a savepoint ─────────────────────────────────────────────────────────────

#[test]
fn what_is_undone_back_to_a_savepoint_does_not_stay() {
    let undone = [
        ("to savepoint", "begin; savepoint a; S rollback to savepoint a; commit;"),
        ("to", "begin; savepoint a; S rollback to a; commit;"),
        ("work to", "begin; savepoint a; S rollback work to a; commit;"),
        ("over two lines", "begin; savepoint a; S rollback\ntransaction\nto savepoint \"A b\"; commit;"),
        ("an inner one", "begin; savepoint a; savepoint b; S rollback to savepoint a; commit;"),
        ("released", "begin; savepoint a; savepoint b; S release savepoint b; rollback to a; commit;"),
        ("the name again", "begin; savepoint a; S savepoint a; select 1; rollback to a; release a; rollback to a; commit;"),
    ];
    let with = |statement: &str| undone.map(|(name, sql)| (name, sql.replace('S', statement)));
    let cases = |first: &str, statement: &str| {
        let later = with(statement).into_iter();
        later
            .map(|(name, sql)| (name, first.to_string(), sql))
            .collect::<Vec<_>>()
    };
    let run = |checker: &dyn crate::arch_checker::ArchChecker, expected, first, statement| {
        let cases = cases(first, statement);
        let files: Vec<(&str, Vec<(&str, &str)>)> = cases
            .iter()
            .map(|(name, first, sql)| {
                (
                    *name,
                    vec![(MIGRATION, first.as_str()), (LATER, sql.as_str())],
                )
            })
            .collect();
        all_files(checker, expected, &files);
    };
    run(&SupabaseRlsChecker, "defect/critical", BIKES, ON);
    run(
        &SupabaseRlsChecker,
        "defect/critical",
        BIKES,
        "drop table public.bikes;",
    );
    let path = &SupabaseFnSearchPathChecker;
    run(
        path,
        "defect/high",
        LOOSE,
        "drop function public.tidy(text);",
    );
    let revoke =
        "revoke all on function public.remove_order(uuid) from public, anon, authenticated;";
    run(
        &PrivilegedFunctionNoAuthzChecker,
        "defect/high",
        REMOVE,
        revoke,
    );
    // Before the first savepoint and after the last way back, a statement stays.
    let kept = [
        (
            "before",
            "begin; drop table public.bikes; savepoint a; select 1; rollback to a; commit;",
        ),
        (
            "after",
            "begin; savepoint a; select 1; rollback to a; drop table public.bikes; commit;",
        ),
    ];
    all(&SupabaseRlsChecker, "quiet", &after(BIKES, &kept));
}

// ── Blocks and event triggers ──────────────────────────────────────────────────────────────

const LOOP: &str =
    "do $$ declare r record; sql text; begin for r in select tablename from pg_tables \
                    where schemaname = 'public' loop";
const BUILT: &str =
    "sql := format('alter table public.%I enable row level security', r.tablename);";
const EACH: &str =
    "execute format('alter table public.%I enable row level security', r.tablename);";

#[test]
fn a_block_that_is_not_read_in_full_protects_no_table() {
    let of = |body: &str| {
        body.replace("LOOP", LOOP)
            .replace("BUILT", BUILT)
            .replace("EACH", EACH)
    };
    let cases = [
        ("a text that is run under a condition", "LOOP BUILT if current_setting('app.env', true) = 'prod' then execute sql; end if; end loop; end $$;"),
        ("a text that is run for some", "LOOP BUILT if r.tablename like 'app_%' then execute sql; end if; end loop; end $$;"),
        ("a text that is overwritten", "LOOP BUILT sql := 'select 1'; execute sql; end loop; end $$;"),
        ("a text that is run after the loop", "LOOP BUILT end loop; execute sql; end $$;"),
        ("a condition for the row", "LOOP if r.tablename = 'orders' then EACH end if; end loop; end $$;"),
        ("some rows left out", "LOOP continue when r.tablename like 'b%'; EACH end loop; end $$;"),
        ("another catalog filter", "do $$ declare r record; begin for r in select tablename from pg_tables where schemaname = 'public' and tableowner = 'x' loop EACH end loop; end $$;"),
        ("a union", "do $$ declare r record; begin for r in select tablename from pg_tables where schemaname = 'public' except select 'bikes' loop EACH end loop; end $$;"),
        ("another column", "do $$ declare r record; begin for r in select 'orders' as tablename from pg_tables where schemaname = 'public' loop EACH end loop; end $$;"),
        ("a slice of the list", "do $$ declare t text; begin foreach t in array (array['orders', 'bikes'])[1:1] loop execute format('alter table public.%I enable row level security', t); end loop; end $$;"),
        ("the text cut short", "LOOP execute replace(format('alter table public.%I enable row level security', r.tablename), 'enable', 'disable'); end loop; end $$;"),
        ("another table", "LOOP execute format('alter table public.%I enable row level security', r.tablename || '_old'); end loop; end $$;"),
        ("one of two texts", "do $$ begin execute case when current_database() = 'prod' then 'alter table public.bikes enable row level security' else version() end; end $$;"),
        ("a function of that name", "do $$ begin if exists (select 1 from pg_proc where proname = 'bikes') then alter table public.bikes enable row level security; end if; end $$;"),
        ("a joined condition", "do $$ begin if exists (select 1 from pg_class c join pg_namespace n on n.nspowner = c.relowner and c.reltuples > 10 where c.relname = 'bikes') then alter table public.bikes enable row level security; end if; end $$;"),
        ("another path", "do $$ begin set local search_path = app; alter table bikes enable row level security; end $$;"),
        ("another path by a call", "do $$ begin perform set_config('search_path', 'app', true); alter table if exists bikes enable row level security; end $$;"),
    ];
    let cases = cases.map(|(name, sql)| (name, of(sql)));
    let cases: Vec<(&str, &str)> = cases.iter().map(|(n, sql)| (*n, sql.as_str())).collect();
    all(
        &SupabaseRlsChecker,
        "defect/critical",
        &after(BIKES, &cases),
    );
}

#[test]
fn a_block_that_is_not_read_in_full_closes_no_function() {
    let revoke =
        "revoke all on function public.remove_order(uuid) from public, anon, authenticated;";
    let when = "if exists (select 1 from C) then S end if;";
    let blocks = [
        ("a block that is left early", "<<b>> begin if current_database() <> 'ci' then exit b; end if; S end;".to_string()),
        ("a table of that name", when.replace('C', "pg_tables where tablename = 'remove_order'")),
        ("a name in upper case", when.replace('C', "pg_proc where proname = 'Remove_Order'")),
        ("a joined condition", when.replace('C', "pg_proc p join pg_namespace n on n.oid = p.pronamespace and p.prosecdef and n.nspname = 'x' where p.proname = 'remove_order'")),
        ("a look for a table", "if to_regclass('public.remove_order') is not null then S end if;".to_string()),
        ("one of two texts", "execute case when current_database() = 'prod' then 'S' else version() end;".to_string()),
    ];
    let cases = blocks.map(|(name, body)| {
        let body = body.replace('S', revoke);
        (name, format!("{REMOVE}do $$ begin {body} end $$;\n"))
    });
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &cases);
    // The condition is false as long as the function is not there.
    let body = when
        .replace('C', "pg_proc where proname = 'remove_order'")
        .replace('S', revoke);
    let made = REMOVE.replace("create function", "create or replace function");
    let early = [(
        "before it is made",
        format!("do $$ begin {body} end $$;\n{made}"),
    )];
    all(&PrivilegedFunctionNoAuthzChecker, "defect/high", &early);
}

#[test]
fn a_path_that_is_no_plain_list_of_schemas_is_not_fixed() {
    let values = [
        ("where everybody can create first", "= pg_temp, public"),
        ("in the middle", "= public, pg_temp, extensions"),
        ("whatever holds now", "from current"),
        ("the same as a text", "to 'public', 'pg_temp', 'app'"),
    ];
    let cases = values.map(|(name, value)| {
        let alter = format!("alter function public.tidy(text) set search_path {value};\n");
        (name, format!("{LOOSE}{alter}"))
    });
    all(&SupabaseFnSearchPathChecker, "defect/high", &cases);
}

#[test]
fn an_event_trigger_protects_no_table_for_sure() {
    let made =
        "create event trigger auto_rls on ddl_command_end execute function public.auto_rls();\n";
    let trigger = |condition: &str, more: &str| {
        format!(
            "create function public.auto_rls() returns event_trigger language plpgsql as $$ declare \
             cmd record; begin for cmd in select * from pg_event_trigger_ddl_commands() loop if \
             {condition} then execute format('alter table %s enable row level security', \
             cmd.object_identity); end if; end loop; end; $$;\n{made}{more}{BIKES}"
        )
    };
    let table = "cmd.command_tag = 'CREATE TABLE'";
    let cases = [
        (
            "another command",
            trigger("cmd.command_tag = 'CREATE TABLE AS'", ""),
        ),
        ("views", trigger("cmd.object_type = 'view'", "")),
        (
            "one other table",
            trigger("cmd.object_identity = 'public.orders'", ""),
        ),
        (
            "all but tables",
            trigger("cmd.command_tag <> 'CREATE TABLE'", ""),
        ),
        (
            "another schema by a pattern",
            trigger("cmd.object_identity like 'app.%'", ""),
        ),
        (
            "only on replicas",
            trigger(table, "alter event trigger auto_rls enable replica;\n"),
        ),
        (
            "switched off for the session",
            trigger(table, "set session_replication_role = replica;\n"),
        ),
        (
            "dropped with its function",
            trigger(table, "drop function public.auto_rls() cascade;\n"),
        ),
        (
            "dropped in a block",
            trigger(table, "do $$ begin drop event trigger auto_rls; end $$;\n"),
        ),
        (
            "dropped under its new name",
            trigger(
                table,
                "alter event trigger auto_rls rename to b;\ndrop event trigger b;\n",
            ),
        ),
    ];
    all(&SupabaseRlsChecker, "defect/critical", &cases);
}

// ── Rights that arrive through another role ────────────────────────────────────────────────

#[test]
fn rights_are_gone_for_sure_only_when_the_files_name_no_other_role() {
    let taken = format!("{BIKES}revoke all on public.bikes from anon, authenticated, public;\n");
    let closed =
        format!("{BIKES}revoke usage on schema public from anon, authenticated, public;\n");
    let roles = [
        ("a role of the sign-in service", "create role member nologin; grant member to authenticator; grant select, insert, update, delete on public.bikes to member;"),
        ("the same without its birth", "grant select, insert, update, delete on public.bikes to member;"),
        ("a role of PostgreSQL", "grant pg_read_all_data to authenticated;"),
        ("a member", "grant web_user to anon;"),
        ("a role that is made", "create role web_user in role anon;"),
        ("a role that is made in a block", "do $$ begin create role web_user role authenticator; end $$;"),
        ("a role that is made by a text", "do $$ begin execute 'create role web_user role authenticator'; end $$;"),
        ("a group", "alter group writers add user authenticator;"),
        ("more than a role may", "alter role authenticated superuser;"),
        ("the owner", "alter table public.bikes owner to web_user;"),
        ("the owner of everything", "reassign owned by postgres to web_user;"),
        ("on all tables", "grant select on all tables in schema public to web_user;"),
    ];
    all(
        &SupabaseRlsChecker,
        "defect/critical",
        &after(&taken, &roles),
    );
    all(
        &SupabaseRlsChecker,
        "defect/critical",
        &after(&closed, &roles[2..11]),
    );
    let schema = [
        ("a grant to another role", "grant usage on schema public to web_user;"),
        ("in a loop", "do $$ declare s text; begin foreach s in array array['public'] loop execute format('grant usage on schema %I to anon', s); end loop; end $$;"),
        ("the schema's owner", "alter schema public owner to web_user;"),
    ];
    all(
        &SupabaseRlsChecker,
        "defect/critical",
        &after(&closed, &schema),
    );
    let defaults = "alter default privileges in schema public revoke all on tables from anon, authenticated;\nalter default privileges for role web_user in schema public grant all on tables to anon;\n";
    let defaults = [("defaults of another role", format!("{defaults}{BIKES}"))];
    all(&SupabaseRlsChecker, "defect/critical", &defaults);
    // Not the right to use the schema.
    let create =
        format!("{BIKES}revoke create on schema public from public, anon, authenticated;\n");
    all(
        &SupabaseRlsChecker,
        "defect/critical",
        &[("only the right to create", create)],
    );
    // In a file beside the migrations.
    let roles = "create role web_user;\ngrant web_user to authenticator;\n";
    let given = "grant all on public.bikes to anon;\n";
    let files = |path, text| vec![(MIGRATION, taken.as_str()), (path, text)];
    let beside = [
        ("the roles file", files("supabase/roles.sql", roles)),
        ("a grant in a script", files("scripts/rights.sql", given)),
        ("a grant in the block of a script", files("scripts/rights.sql", "do $$ begin grant execute on function public.f() to anon; grant all on public.bikes to anon; end $$;")),
        ("roles of the declarative files", files("supabase/schemas/a.sql", roles)),
    ];
    all_files(&SupabaseRlsChecker, "defect/critical", &beside);
    let known = [
        ("nobody", ""),
        (
            "the server's role",
            "grant all on public.bikes to service_role, postgres;",
        ),
        (
            "a setting of a role",
            "alter role authenticator set statement_timeout = '8s';",
        ),
        (
            "the usual owner",
            "alter table public.bikes owner to postgres;",
        ),
        (
            "a function",
            "grant execute on function public.f() to web_user;",
        ),
    ];
    all(&SupabaseRlsChecker, "held/critical", &after(&taken, &known));
}
