//! The three function rules together (#1637): who can call a function, what it runs and what
//! counts as a check on the caller. Every planted case has a clean twin.

use super::cross_tenant_definer_read_checker::CrossTenantDefinerReadChecker;
use super::dynamic_sql_exec_checker::DynamicSqlExecInjectionChecker;
use super::privileged_no_authz_checker::PrivilegedFunctionNoAuthzChecker;
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, SEVERITY_CRITICAL, SEVERITY_HIGH};

const MIGRATION: &str = "supabase/migrations/0001_fn.sql";

fn check(checker: &dyn ArchChecker, files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, sql)| ((*path).to_string(), (*sql).to_string()))
        .collect();
    checker.check(&RepoView {
        spec: "acme/api",
        files: &files,
    })
}

fn dynamic(sql: &str) -> Vec<ArchViolation> {
    check(&DynamicSqlExecInjectionChecker, &[(MIGRATION, sql)])
}

fn writes(sql: &str) -> Vec<ArchViolation> {
    check(&PrivilegedFunctionNoAuthzChecker, &[(MIGRATION, sql)])
}

fn reads(sql: &str) -> Vec<ArchViolation> {
    check(&CrossTenantDefinerReadChecker, &[(MIGRATION, sql)])
}

/// A plpgsql function with `params`, `declare` and `body`.
fn plpgsql(params: &str, declare: &str, body: &str) -> String {
    format!(
        "create function public.run_sql({params}) returns void language plpgsql \
         security definer as $$ {declare} begin {body} end; $$;\n"
    )
}

const WRITE: &str = "create function public.wipe(p_id uuid) returns void \
    language plpgsql security definer as $$ begin delete from invoices where id = p_id; end; $$;\n";
const READ: &str = "create function public.invoices_of(p_org uuid) returns setof invoices \
    language sql security definer as $$ select * from invoices where org_id = p_org $$;\n";

/// Both reachability rules on the same rights statements around their own planted function.
fn both(before: &str, after: &str) -> (usize, usize) {
    let after_read = after.replace("wipe", "invoices_of");
    (
        writes(&format!("{before}{WRITE}{after}")).len(),
        reads(&format!("{before}{READ}{after_read}")).len(),
    )
}

// ── 1. SQL sent by the caller ───────────────────────────────────────────────────────────────

#[test]
fn a_function_that_executes_its_parameter_is_one_critical_finding() {
    let vs = dynamic(&plpgsql("q text", "", "execute q;"));
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    let message = &vs[0].message;
    assert!(
        message.contains("runs any SQL its caller sends"),
        "{message}"
    );
    assert!(message.contains("remove the function"), "{message}");
    assert!(message.contains("one single named job"), "{message}");
    assert!(!message.contains("%L"), "quoting is no fix here: {message}");
}

#[test]
fn every_way_to_run_the_parameter_as_the_whole_statement_fires() {
    for (params, declare, body) in [
        ("q text", "", "return query execute q;"),
        ("q text", "", "execute q into result;"),
        ("q text, a int", "", "execute q using a;"),
        (
            "q text",
            "declare r record;",
            "for r in execute q loop raise notice 'x'; end loop;",
        ),
        ("q text", "", "execute (q);"),
        ("q text", "", "execute q::text;"),
        ("q text", "", "execute run_sql.q;"),
        ("text", "", "execute $1;"),
        ("a int, inout q text default 'select 1'", "", "execute Q;"),
        ("q text", "declare v text;", "v := q; execute v;"),
        ("q text", "declare v text := q;", "execute v;"),
        ("q text", "declare v text default q;", "execute v;"),
        ("q text", "declare v text;", "v = q; execute v;"),
        (
            "q text",
            "declare v text; w text;",
            "v := q; w := v; execute w;",
        ),
        (
            "q text, r text",
            "declare v text;",
            "if true then v := q; else v := r; end if; execute v;",
        ),
    ] {
        let vs = dynamic(&plpgsql(params, declare, body));
        assert_eq!(vs.len(), 1, "({params}) {declare} {body}: {vs:#?}");
        assert!(
            vs[0].message.contains("runs any SQL its caller sends"),
            "({params}) {declare} {body}: {}",
            vs[0].message
        );
    }
}

#[test]
fn a_statement_the_caller_does_not_send_whole_is_silent() {
    for (params, declare, body) in [
        // The clean twin: one named job.
        (
            "p_id uuid",
            "",
            "execute 'delete from jobs where id = $1' using p_id;",
        ),
        // A variable set from a parameter and then changed.
        (
            "q text",
            "declare v text;",
            "v := q; v := 'select 1'; execute v;",
        ),
        (
            "q text",
            "declare v text;",
            "v := q; select body into v from jobs limit 1; execute v;",
        ),
        (
            "q text",
            "declare v text;",
            "v := q; for v in select body from jobs loop execute v; end loop;",
        ),
        // The parameter itself is replaced first.
        ("q text", "", "q := 'select 1'; execute q;"),
        // Not a parameter: a fixed text, a column of a table, an OUT parameter.
        ("q text", "declare v text := 'select 1';", "execute v;"),
        (
            "q text",
            "declare v text;",
            "select body into v from jobs where name = q; execute v;",
        ),
        ("out q text", "", "execute q;"),
        // Mentioned, never executed.
        (
            "q text",
            "",
            "raise notice 'execute q'; perform log_text(q);",
        ),
        ("q text", "", "-- execute q;\n null;"),
    ] {
        let vs = dynamic(&plpgsql(params, declare, body));
        assert!(vs.is_empty(), "({params}) {declare} {body}: {vs:#?}");
    }
}

#[test]
fn caller_sql_that_nobody_outside_can_reach_stays_high() {
    let run = plpgsql("q text", "", "execute q;");
    let revoked = format!(
        "{run}revoke execute on function public.run_sql(text) from public, anon, authenticated;"
    );
    let vs = dynamic(&revoked);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert!(!vs[0].message.contains("nonymous"), "{}", vs[0].message);

    let private = run.replace("public.run_sql", "private.run_sql");
    let vs = dynamic(&private);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
}

#[test]
fn a_sql_file_outside_a_supabase_project_keeps_needing_a_grant_to_be_critical() {
    let run = plpgsql("q text", "", "execute q;");
    let plain = check(&DynamicSqlExecInjectionChecker, &[("db/schema.sql", &run)]);
    assert_eq!(plain.len(), 1, "{plain:#?}");
    assert_eq!(plain[0].severity, SEVERITY_HIGH);
    let api = format!("{run}grant select on invoices to anon;");
    let api = check(&DynamicSqlExecInjectionChecker, &[("db/schema.sql", &api)]);
    assert_eq!(api[0].severity, SEVERITY_CRITICAL);
}

// ── 2. Who can call it ──────────────────────────────────────────────────────────────────────

#[test]
fn a_privileged_function_with_no_grant_is_reported_by_both_rules() {
    assert_eq!(both("", ""), (1, 1));
    let vs = writes(WRITE);
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert!(
        vs[0].message.contains("nothing in this SQL revokes it"),
        "{}",
        vs[0].message
    );
}

#[test]
fn the_rights_statements_are_read_in_order_and_the_last_one_wins() {
    for (before, after, reported, case) in [
        ("", "revoke execute on function public.wipe(uuid) from public, anon, authenticated;", 0, "revoked from all three"),
        ("", "revoke execute on function public.wipe(uuid) from public;", 1, "revoked from public only"),
        ("", "revoke execute on function public.wipe(uuid) from public, anon;", 1, "authenticated is left"),
        ("", "revoke execute on function public.wipe(uuid) from public;\nrevoke execute on function public.wipe(uuid) from anon;\nrevoke execute on function public.wipe(uuid) from authenticated;", 0, "revoked one role at a time"),
        ("", "revoke all on function public.wipe from public, anon, authenticated;", 0, "revoke all, no list"),
        ("", "revoke all privileges on function wipe(uuid) from public, anon, authenticated cascade;", 0, "revoke all privileges"),
        ("", "revoke execute on all functions in schema public from public, anon, authenticated;", 0, "whole schema"),
        ("", "revoke execute on all functions in schema public from public;", 1, "whole schema, public only"),
        ("", "revoke execute on function public.wipe(uuid) from public, anon, authenticated;\ngrant execute on function public.wipe(uuid) to service_role;", 0, "revoked, then the server only"),
        ("", "grant execute on function public.wipe(uuid) to service_role;", 1, "a grant to the server closes nothing"),
        ("", "revoke execute on function public.wipe(uuid) from public, anon, authenticated;\ngrant execute on function public.wipe(uuid) to authenticated;", 1, "revoke then grant"),
        ("", "grant execute on function public.wipe(uuid) to public, anon;\nrevoke execute on function public.wipe(uuid) from public, anon, authenticated;", 0, "grant then revoke"),
        ("", "grant execute on function public.wipe(uuid) to anon;\nrevoke execute on function public.wipe(uuid) from public, authenticated;", 1, "anon holds it by name"),
        ("", "revoke execute on function public.wipe(uuid) from anon, authenticated;", 1, "public still holds it"),
        ("", "revoke grant option for execute on function public.wipe(uuid) from public, anon, authenticated;", 1, "the grant option only"),
        ("", "revoke execute on function public.other(uuid) from public, anon, authenticated;", 1, "another function"),
        ("", "revoke execute on all functions in schema private from public, anon, authenticated;", 1, "another schema"),
        ("revoke execute on all functions in schema public from public, anon, authenticated;\n", "", 1, "whole schema, before it was created"),
        ("alter default privileges revoke execute on functions from public;\nalter default privileges in schema public revoke execute on functions from anon, authenticated;\n", "", 0, "both defaults revoked, as Supabase shows it"),
        ("alter default privileges for role postgres revoke all on functions from public;\nalter default privileges for role postgres in schema public revoke all on routines from anon, authenticated;\n", "", 0, "both defaults revoked for a role"),
        ("alter default privileges revoke execute on functions from public;\n", "", 1, "default revoked from public only"),
        ("alter default privileges revoke execute on functions from public, anon, authenticated;\n", "", 1, "a global revoke does not undo a grant made for one schema"),
        ("alter default privileges in schema public revoke execute on functions from public, anon, authenticated;\n", "", 1, "a revoke for one schema does not undo the global default"),
        ("", "alter default privileges revoke execute on functions from public;\nalter default privileges in schema public revoke execute on functions from anon, authenticated;\n", 1, "defaults revoked too late"),
        ("alter default privileges revoke execute on functions from public;\nalter default privileges in schema public revoke execute on functions from anon, authenticated;\nalter default privileges in schema public grant execute on functions to anon;\n", "", 1, "default given to anon by name"),
        ("alter default privileges revoke execute on functions from public;\nalter default privileges in schema public revoke execute on functions from anon, authenticated;\n", "grant execute on function public.wipe(uuid) to anon;", 1, "defaults revoked, then granted to anon"),
        ("alter default privileges revoke execute on functions from public;\nalter default privileges in schema public revoke execute on functions from anon, authenticated;\n", "grant execute on function public.wipe(uuid) to authenticated;", 1, "defaults revoked, then granted to authenticated"),
        ("alter default privileges revoke execute on functions from public;\nalter default privileges in schema public revoke execute on functions from anon, authenticated;\n", "grant execute on function public.wipe(uuid) to service_role;", 0, "defaults revoked, then the server only"),
        ("", "drop function public.wipe(uuid);", 0, "dropped"),
        ("", "alter function public.wipe(uuid) set schema private;", 0, "moved to a private schema"),
    ] {
        assert_eq!(both(before, after), (reported, reported), "{case}");
    }
}

#[test]
fn a_finding_says_so_when_the_migrations_do_not_show_the_grants_of_the_project() {
    let left_open = format!("{WRITE}revoke execute on function public.wipe(uuid) from public;");
    let vs = writes(&left_open);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    let message = &vs[0].message;
    assert!(message.contains("It may still be open"), "{message}");
    assert!(message.contains("do not show which kind"), "{message}");
    assert!(
        !message.contains("nothing in this SQL revokes it"),
        "{message}"
    );

    let run = plpgsql("q text", "", "execute q;");
    let run = format!("{run}revoke execute on function public.run_sql(text) from public;");
    let vs = dynamic(&run);
    assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    assert!(
        vs[0].message.contains("do not show which kind"),
        "{}",
        vs[0].message
    );
}

#[test]
fn outside_the_public_schema_a_revoke_from_public_is_enough() {
    // The grants by name are made for new functions in the schema `public` alone.
    let write = WRITE.replace("public.wipe", "api.wipe");
    let closed = format!("{write}revoke execute on function api.wipe(uuid) from public;");
    for (sql, reported) in [(&write, 1), (&closed, 0)] {
        let files = [
            ("supabase/config.toml", "[api]\nschemas = [\"api\"]\n"),
            (MIGRATION, sql.as_str()),
        ];
        let vs = check(&PrivilegedFunctionNoAuthzChecker, &files);
        assert_eq!(vs.len(), reported, "{sql}: {vs:#?}");
    }
}

#[test]
fn replacing_a_function_keeps_its_rights_and_recreating_it_does_not() {
    let revoke = "revoke execute on function public.wipe(uuid) from public, anon, authenticated;\n";
    let again = WRITE.replace("create function", "create or replace function");
    assert!(writes(&format!("{WRITE}{revoke}{again}")).is_empty());
    let vs = writes(&format!(
        "{WRITE}{revoke}drop function public.wipe(uuid);\n{WRITE}"
    ));
    assert_eq!(vs.len(), 1, "{vs:#?}");
    // One more parameter makes a new function, with the default rights.
    let wider = again.replace("p_id uuid", "p_id uuid, p_force boolean");
    let vs = writes(&format!("{WRITE}{revoke}{wider}"));
    assert_eq!(vs.len(), 1, "{vs:#?}");
}

#[test]
fn a_revoke_in_a_file_that_sorts_before_the_function_still_counts() {
    let revoke = "revoke execute on function public.wipe(uuid) from public, anon, authenticated;";
    let files = [
        ("supabase/a_rights.sql", revoke),
        ("supabase/b_functions.sql", WRITE),
    ];
    assert!(check(&PrivilegedFunctionNoAuthzChecker, &files).is_empty());
}

#[test]
fn the_undo_half_of_a_migration_changes_nothing() {
    let both_ways =
        format!("-- migrate:up\n{WRITE}-- migrate:down\ndrop function public.wipe(uuid);\n");
    assert_eq!(writes(&both_ways).len(), 1);
    let files = [
        ("supabase/migrations/1_fn.sql", WRITE),
        (
            "supabase/migrations/2_x.down.sql",
            "drop function public.wipe(uuid);",
        ),
    ];
    assert_eq!(check(&PrivilegedFunctionNoAuthzChecker, &files).len(), 1);
}

#[test]
fn a_function_the_api_does_not_expose_is_silent_even_with_a_grant() {
    let write = WRITE.replace("public.wipe", "private.wipe");
    let read = READ.replace("public.invoices_of", "private.invoices_of");
    assert!(writes(&write).is_empty());
    assert!(reads(&read).is_empty());
    let granted = format!("{write}grant execute on function private.wipe(uuid) to authenticated;");
    assert!(writes(&granted).is_empty());
    // The same function once the project exposes that schema.
    for config in ["supabase/config.toml", "apps/api/supabase/config.toml"] {
        let files = [
            (config, "[api]\nschemas = [\"private\"]\n"),
            (MIGRATION, write.as_str()),
        ];
        assert_eq!(
            check(&PrivilegedFunctionNoAuthzChecker, &files).len(),
            1,
            "{config}"
        );
    }
}

#[test]
fn a_trigger_function_is_never_reported() {
    for returned in ["trigger", "TRIGGER", "event_trigger"] {
        let sql = format!(
            "create function public.on_signup() returns {returned} language plpgsql \
             security definer as $$ begin insert into profiles (id) values (new.id); \
             return new; end; $$;\n"
        );
        assert!(writes(&sql).is_empty(), "{returned}");
        let granted = format!("{sql}grant execute on function public.on_signup() to anon;");
        assert!(writes(&granted).is_empty(), "{returned}, granted");
    }
    let void = "create function public.on_signup() returns void language plpgsql \
        security definer as $$ begin insert into profiles (id) values (gen_random_uuid()); end; $$;";
    assert_eq!(writes(void).len(), 1);
}

#[test]
fn a_dump_that_quotes_names_and_grants_all_is_read() {
    let dump = "CREATE OR REPLACE FUNCTION \"public\".\"wipe\"(\"p_id\" \"uuid\") RETURNS \"void\"\n\
        LANGUAGE \"plpgsql\" SECURITY DEFINER AS $$ begin delete from invoices where id = p_id; end; $$;\n\
        REVOKE ALL ON FUNCTION \"public\".\"wipe\"(\"p_id\" \"uuid\") FROM PUBLIC;\n\
        REVOKE ALL ON FUNCTION \"public\".\"wipe\"(\"p_id\" \"uuid\") FROM \"anon\", \"authenticated\";\n";
    assert!(writes(dump).is_empty());
    let open = format!(
        "{dump}GRANT ALL ON FUNCTION \"public\".\"wipe\"(\"p_id\" \"uuid\") TO \"anon\";\n"
    );
    let vs = writes(&open);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(
        vs[0].message.contains("grants EXECUTE"),
        "{}",
        vs[0].message
    );
}

#[test]
fn a_yes_or_no_helper_is_reported_only_when_it_is_granted_by_name() {
    // The usual role helper that access policies call. It hands back no rows.
    let helper = "create function public.has_role(_user uuid, _role text) returns boolean \
        language sql stable security definer as $$ select exists \
        (select 1 from user_roles where user_id = _user and role = _role) $$;\n";
    assert!(reads(helper).is_empty());
    let granted = format!("{helper}grant execute on function public.has_role(uuid, text) to anon;");
    assert_eq!(reads(&granted).len(), 1);
}

// ── 3. What counts as a check on the caller ─────────────────────────────────────────────────

#[test]
fn a_check_on_current_user_or_session_user_is_no_protection() {
    for name in ["current_user", "session_user", "CURRENT_USER"] {
        let guard = format!("if {name} <> 'admin' then raise exception 'no'; end if;");
        let write = WRITE.replace("begin", &format!("begin {guard}"));
        assert_eq!(writes(&write).len(), 1, "{name}");
        let read = format!(
            "create function public.invoices_of(p_org uuid) returns setof invoices \
             language plpgsql security definer as $$ begin {guard} return query \
             select * from invoices where org_id = p_org; end; $$;"
        );
        assert_eq!(reads(&read).len(), 1, "{name}");
    }
}

#[test]
fn a_check_on_the_signed_in_caller_still_counts() {
    for check in [
        "auth.uid() is null",
        "auth.jwt() ->> 'org' <> 'x'",
        "auth.role() <> 'service_role'",
        "current_setting('request.jwt.claims', true) is null",
        "not is_admin()",
    ] {
        let guard = format!("begin if {check} then raise exception 'no'; end if;");
        assert!(
            writes(&WRITE.replace("begin", &guard)).is_empty(),
            "{check}"
        );
    }
}

// ── 4. Quoted values ────────────────────────────────────────────────────────────────────────

#[test]
fn values_quoted_the_way_the_manual_shows_are_silent() {
    for body in [
        "execute 'update t set ' || quote_ident(c) || ' = ' || quote_literal(p) || ' where k = 1';",
        "execute 'select ' || quote_nullable(p);",
        "execute 'select count(*) from ' || quote_ident(c) into n;",
        "execute 'select * from t where a = ' || QUOTE_LITERAL(p) || ' and b = $1' using c;",
        "execute 'select ' || pg_catalog.quote_literal(p);",
        "execute 'select ' || (quote_literal(p))::text;",
        "execute 'select * from ' || format('%I', c);",
        "execute format('select * from t where a = %s', quote_literal(p));",
        "for r in execute 'select * from ' || quote_ident(c) loop null; end loop;",
        "v := 'select * from t where true'; v := v || ' and a = ' || quote_literal(p); execute v;",
        "v := ' where a = ' || quote_literal(p); execute 'select * from t' || v;",
        "v := format(' where a = %L', p); execute format('select * from %I', c) || v;",
    ] {
        let vs = dynamic(&plpgsql(
            "p text, c text",
            "declare v text; n int; r record;",
            body,
        ));
        assert!(vs.is_empty(), "{body}: {vs:#?}");
    }
}

#[test]
fn one_unquoted_value_in_the_statement_still_counts() {
    for body in [
        "execute 'select ' || quote_ident(c) || ' from t where a = ' || p;",
        "execute 'select ' || quote_literal(p) || c into n;",
        "execute 'select ' || quote_literal(p) || upper(c);",
        // A look-alike and a quoted value with something unquoted beside it.
        "execute 'select ' || my_quote_literal(p);",
        "execute 'select ' || quote_literal(p || c) || c;",
        "execute 'select ' || (quote_literal(p) || c);",
        "execute format('select * from %I', c) || p;",
        "execute format('select * from t where a = %s and b = %s', quote_literal(p), c);",
        // One branch sets the variable without quoting.
        "if true then v := ' and a = ' || p; else v := ''; end if; execute 'select 1' || v;",
        "v := p; execute 'select ' || v;",
        "select body into v from jobs; execute 'select ' || v;",
    ] {
        let vs = dynamic(&plpgsql("p text, c text", "declare v text; n int;", body));
        assert_eq!(vs.len(), 1, "{body}: {vs:#?}");
        assert!(
            !vs[0].message.contains("any SQL its caller sends"),
            "{body}"
        );
    }
}
