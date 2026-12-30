//! The two table rules against their own text: what `SUPABASE-RLS-ENABLED-1` and
//! `SUPABASE-RLS-NO-POLICY-1` call correct is held for a reviewer with the reason, what they call
//! "not determined" goes to one too, and hostile look-alikes of each still fire. Only a table that
//! is gone and one whose own plain statement switches Row Level Security on are quiet.

use super::rls_checker::{SupabaseRlsChecker, RULE_RLS_ENABLED, RULE_RLS_NO_POLICY};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

const MIGRATION: &str = "supabase/migrations/20240101000000_init.sql";
const LATER: &str = "supabase/migrations/20240201000000_later.sql";
const NOTES: &str = "create table public.notes (id uuid primary key);\n";

fn check(files: &[(&str, &str)]) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    SupabaseRlsChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    })
}

/// What is said about `object` under `rule`: `quiet`, `held` (a reviewer sees why the text calls it
/// correct), `review` or the severity of the defect.
fn said(files: &[(&str, &str)], rule: &str, object: &str) -> String {
    let found = check(files);
    let mut hits = found
        .iter()
        .filter(|v| v.rule_id == rule && v.object.as_deref() == Some(object));
    let answer = hits.next().map_or("quiet".to_string(), |v| match v.grade {
        ViolationGrade::Defect => v.severity.to_string(),
        ViolationGrade::Review
            if v.message
                .contains("The rule text calls this correct because") =>
        {
            "held".to_string()
        }
        ViolationGrade::Review => "review".to_string(),
        ViolationGrade::NotAssessed => "not assessed".to_string(),
    });
    assert!(hits.next().is_none(), "one finding for a table: {found:#?}");
    answer
}

/// `SUPABASE-RLS-ENABLED-1` on `public.notes`, for one migration.
fn notes(sql: &str) -> String {
    said(&[(MIGRATION, sql)], RULE_RLS_ENABLED, "public.notes")
}

fn no_policy(sql: &str) -> String {
    said(&[(MIGRATION, sql)], RULE_RLS_NO_POLICY, "public.notes")
}

#[test]
fn the_planted_table_without_row_level_security_is_critical() {
    assert_eq!(notes(NOTES), "critical");
}

// ── Switched on in another form ─────────────────────────────────────────────────────────────

#[test]
fn every_way_to_write_the_enable_statement_counts() {
    for enable in [
        "alter table if exists public.notes enable row level security;",
        "alter table if exists only public.notes enable row level security;",
        "alter table public.notes add column body text, enable row level security;",
        "alter table public.notes enable row level security, force row level security;",
        "alter table public.notes add check (length(id::text) in (1, 2)), enable row level security;",
    ] {
        assert_eq!(notes(&format!("{NOTES}{enable}")), "quiet", "{enable}");
    }
}

#[test]
fn text_that_only_looks_like_an_enable_statement_does_not_count() {
    for other in [
        "alter table public.notes force row level security;",
        "alter table public.notes alter column a set default 'x, enable row level security';",
        "-- alter table public.notes enable row level security;",
        "comment on table public.notes is 'alter table public.notes enable row level security';",
        "alter table public.notes add column a text, disable row level security;",
        "alter table public.notes_old add column a text, enable row level security;",
    ] {
        assert_eq!(notes(&format!("{NOTES}{other}")), "critical", "{other}");
    }
}

#[test]
fn a_table_that_is_dropped_or_moved_out_of_the_api_is_quiet() {
    for sql in [
        "create table public.a (id int); drop table public.a, public.notes;",
        "create schema old; alter table public.notes set schema old;",
    ] {
        assert_eq!(notes(&format!("{NOTES}{sql}")), "quiet", "{sql}");
    }
    let moved = format!("{NOTES}alter table public.notes set schema old;");
    let files = [(MIGRATION, moved.as_str())];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "old.notes"), "held");
    // Moved into the schema that the API serves, it is reachable again for whoever has rights.
    let back = "create table old.notes (id int); alter table old.notes set schema public;";
    assert_eq!(notes(back), "review");
    let granted = format!("{back} grant all on public.notes to anon;");
    assert_eq!(notes(&granted), "critical");
    // Another table's drop, or a drop before the table is made again.
    for sql in [
        "drop table public.a, public.b;",
        "drop table public.a, public.notes; create table public.notes (id int);",
        "alter table public.a set schema old;",
    ] {
        assert_eq!(notes(&format!("{NOTES}{sql}")), "critical", "{sql}");
    }
}

// ── DO blocks and loops ─────────────────────────────────────────────────────────────────────

#[test]
fn a_do_block_that_switches_it_on_counts() {
    for block in [
        "do $$ begin alter table public.notes enable row level security; end $$;",
        "do $$ begin execute 'alter table public.notes enable row level security'; end $$;",
        "do $$ declare t text; begin foreach t in array array['notes', 'tags'] loop \
         execute format('alter table public.%I enable row level security', t); end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename in ('notes', 'tags') loop \
         execute format('alter table public.%I enable row level security;', r.tablename); \
         end loop; end; $$;",
    ] {
        assert_eq!(notes(&format!("{NOTES}{block}")), "held", "{block}");
    }
    // A condition is not read, whatever it asks for.
    for asks in [
        "exists (select 1 from pg_tables where tablename = 'notes')",
        "to_regclass('public.notes') is not null",
    ] {
        let block = format!("do $$ begin if {asks} then alter table public.notes enable row level security; end if; end $$;");
        assert_eq!(notes(&format!("{NOTES}{block}")), "critical", "{block}");
    }
    // A plain statement before the block settles it.
    let on = "alter table public.notes enable row level security;";
    let again = "do $$ begin alter table public.notes enable row level security; end $$;";
    assert_eq!(notes(&format!("{NOTES}{on}{again}")), "quiet");
}

#[test]
fn a_loop_in_another_form_protects_no_table_and_is_named() {
    for block in [
        "do $$ declare r record; begin for r in select table_name from information_schema.tables \
         where table_schema = 'public' and table_type = 'BASE TABLE' loop \
         execute 'alter table public.' || quote_ident(r.table_name) || ' enable row level security'; \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename in ('notes', 'tags') loop \
         execute format('alter table %I enable row level security', r.tablename); end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename not like 'x%' loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename not in ('tags') loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename like 'n_te%' loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
    ] {
        let sql = format!("{NOTES}{block}");
        assert_eq!(notes(&sql), "critical", "{block}");
        let message = &check(&[(MIGRATION, &sql)])[0].message;
        assert!(message.contains("The block or event trigger at"), "{message}");
    }
}

#[test]
fn a_block_that_may_switch_it_off_is_for_a_reviewer() {
    let on = "alter table public.notes enable row level security;\n";
    let policy = "create policy p on public.notes for select using (true);\n";
    let off = |header: &str| {
        format!(
            "{NOTES}{on}{policy}do $$ declare r record; t text; begin for {header} loop execute \
             format('alter table public.%I disable row level security', r.tablename); end loop; \
             end $$;"
        )
    };
    for sql in [
        off("r in select tablename from pg_tables where schemaname = 'public'"),
        off("r in select tablename from pg_tables where tablename like 'n%'"),
        format!(
            "{NOTES}{on}{policy}do $$ begin if current_setting('app.env') = 'dev' then \
             alter table public.notes disable row level security; end if; end $$;"
        ),
    ] {
        assert_eq!(notes(&sql), "review", "{sql}");
        assert_eq!(notes(&format!("{sql}{on}")), "quiet", "{sql}");
    }
    for sql in [
        off("r in select tablename from pg_tables where schemaname = 'app'"),
        off("r in select tablename from pg_tables where tablename in ('tags')"),
    ] {
        assert_eq!(notes(&sql), "quiet", "{sql}");
    }
    // Only a block switched it on.
    let by_block = format!("{NOTES}do $$ begin {on} end $$;\n");
    let maybe = "do $$ begin if current_user = 'ci' then alter table public.notes disable row \
        level security; end if; end $$;";
    assert_eq!(notes(&format!("{by_block}{maybe}")), "critical");
}

#[test]
fn a_do_block_that_does_not_protect_the_table_still_fires() {
    for block in [
        // A filter that leaves this table out.
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename like 'x%' loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename not like 'n%' loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename not in ('notes') loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;",
        // A condition, another table, another schema, a table made only later, a comment, a message.
        "do $$ begin if current_setting('app.env') = 'prod' then \
         alter table public.notes enable row level security; end if; end $$;",
        "do $$ begin alter table public.tags enable row level security; end $$;",
        "do $$ declare t text; begin foreach t in array array['tags'] loop \
         execute format('alter table public.%I enable row level security', t); end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'private' loop \
         execute format('alter table private.%I enable row level security', r.tablename); \
         end loop; end $$;",
        "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' and tablename in ('tags') loop \
         execute format('alter table %I enable row level security', r.tablename); end loop; end $$;",
        "do $$ begin -- alter table public.notes enable row level security;\n null; end $$;",
        "do $$ begin raise notice 'alter table public.notes enable row level security'; end $$;",
        // Switched on and off again, inside the block or after it.
        "do $$ begin alter table public.notes enable row level security; \
         alter table public.notes disable row level security; end $$;",
        "do $$ begin alter table public.notes enable row level security; end $$; \
         alter table public.notes disable row level security;",
    ] {
        assert_eq!(notes(&format!("{NOTES}{block}")), "critical", "{block}");
    }
    let too_early = "do $$ declare r record; begin for r in select tablename from pg_tables \
         where schemaname = 'public' loop \
         execute format('alter table public.%I enable row level security', r.tablename); \
         end loop; end $$;\n";
    assert_eq!(notes(&format!("{too_early}{NOTES}")), "critical");
}

// ── An event trigger for new tables ─────────────────────────────────────────────────────────

const AUTO: &str = "create or replace function rls_auto_enable() returns event_trigger \
    language plpgsql security definer set search_path = pg_catalog as $$ \
    declare cmd record; begin for cmd in select * from pg_event_trigger_ddl_commands() \
    where command_tag in ('CREATE TABLE', 'CREATE TABLE AS') loop \
    if cmd.schema_name is not null and cmd.schema_name in ('public') \
    and cmd.schema_name not in ('pg_catalog') then \
    execute format('alter table if exists %s enable row level security', cmd.object_identity); \
    end if; end loop; end; $$;\n";
const TRIGGER: &str = "create event trigger ensure_rls on ddl_command_end \
    when tag in ('CREATE TABLE', 'CREATE TABLE AS') execute function rls_auto_enable();\n";

#[test]
fn an_event_trigger_is_named_and_protects_no_table_for_sure() {
    let sql = format!("{AUTO}{TRIGGER}{NOTES}");
    assert_eq!(notes(&sql), "critical");
    let message = &check(&[(MIGRATION, &sql)])[0].message;
    let place = format!("The block or event trigger at {MIGRATION}:1 may protect tables");
    assert!(message.contains(&place), "{message}");
}

#[test]
fn an_event_trigger_that_does_not_reach_the_table_changes_nothing() {
    let other_schema = AUTO.replace("('public')", "('app')");
    let says_nothing = AUTO.replace("enable row level security", "owner to postgres");
    for (sql, case) in [
        (format!("{NOTES}{AUTO}{TRIGGER}"), "made before the trigger"),
        (format!("{AUTO}{NOTES}"), "the function alone"),
        (
            format!("{AUTO}{TRIGGER}drop event trigger ensure_rls;\n{NOTES}"),
            "dropped again",
        ),
        (
            format!("{AUTO}{TRIGGER}alter event trigger ensure_rls disable;\n{NOTES}"),
            "switched off",
        ),
        (
            format!("{other_schema}{TRIGGER}{NOTES}"),
            "for another schema",
        ),
        (
            format!("{says_nothing}{TRIGGER}{NOTES}"),
            "does something else",
        ),
        (
            format!(
                "{AUTO}{}{NOTES}",
                TRIGGER.replace("'CREATE TABLE', 'CREATE TABLE AS'", "'CREATE VIEW'")
            ),
            "for views",
        ),
        (
            format!("{AUTO}{TRIGGER}{NOTES}alter table public.notes disable row level security;"),
            "switched off by hand",
        ),
    ] {
        assert_eq!(notes(&sql), "critical", "{case}");
    }
}

// ── The ORM's schema ────────────────────────────────────────────────────────────────────────

#[test]
fn a_schema_in_code_switches_nothing_on() {
    // A migration that was made from it holds the statement. Without one nothing shows that the
    // database has it.
    let on = "export const notes = pgTable('notes', { id: uuid('id') }).enableRLS();";
    for path in ["src/db/schema.ts", "drizzle/schema.ts"] {
        let files = [(MIGRATION, NOTES), (path, on)];
        assert_eq!(
            said(&files, RULE_RLS_ENABLED, "public.notes"),
            "critical",
            "{path}"
        );
    }
}

// ── Files that never run in production ──────────────────────────────────────────────────────

const ON: &str = "alter table public.notes enable row level security;\n\
    create policy own on public.notes for select using (auth.uid() = id);\n";
const OFF: &str = "alter table public.notes disable row level security;\n";

#[test]
fn a_disable_that_only_undoes_tests_or_runs_locally_is_held() {
    let on = format!("{NOTES}{ON}");
    for path in [
        "supabase/migrations/20240201000000_x.down.sql",
        "supabase/rollbacks/20240101000000_init.sql",
        "supabase/tests/notes_test.sql",
        "supabase/seed.sql",
        "supabase/seeds/notes.sql",
    ] {
        let files = [(MIGRATION, on.as_str()), (path, OFF)];
        assert_eq!(
            said(&files, RULE_RLS_ENABLED, "public.notes"),
            "held",
            "{path}"
        );
    }
    let both_halves = format!("-- migrate:up\n{on}-- migrate:down\n{OFF}");
    assert_eq!(notes(&both_halves), "held");
}

#[test]
fn a_name_does_not_hide_a_migration_that_runs() {
    let on = format!("{NOTES}{ON}");
    for path in [
        "supabase/migrations/20240201000000_rollback_rls.sql",
        "supabase/migrations/20240201000000_seed.sql",
        "supabase/migrations/20240201000000_local_test.sql",
        "supabase/migrations/20240201000000_slow_down.sql",
    ] {
        let files = [(MIGRATION, on.as_str()), (path, OFF)];
        assert_eq!(
            said(&files, RULE_RLS_ENABLED, "public.notes"),
            "critical",
            "{path}"
        );
    }
    // The mark of an undo half without the mark of the first half is a plain comment.
    assert_eq!(notes(&format!("{on}-- migrate:down\n{OFF}")), "critical");
}

#[test]
fn migrations_numbered_without_zeros_run_in_the_order_of_their_numbers() {
    let on = format!("grant select on notes to anon;\n{ON}");
    let files = |off: &'static str, back_on: &'static str| {
        said(
            &[
                ("db/migrations/1_init.sql", NOTES),
                (off, OFF),
                (back_on, on.as_str()),
            ],
            RULE_RLS_ENABLED,
            "public.notes",
        )
    };
    assert_eq!(
        files("db/migrations/2_off.sql", "db/migrations/10_on.sql"),
        "held"
    );
    assert_eq!(
        files("db/migrations/10_off.sql", "db/migrations/2_on.sql"),
        "critical"
    );
}

#[test]
fn an_enable_statement_outside_the_migrations_protects_no_table() {
    let files = [(MIGRATION, NOTES), ("db/policies.sql", ON)];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "critical");
    let files = [(MIGRATION, NOTES), ("supabase/tests/notes.sql", ON)];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "critical");
    let other = ON.replace("notes", "tags");
    let files = [(MIGRATION, NOTES), ("db/policies.sql", other.as_str())];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "critical");
}

// ── Who has rights on the table ─────────────────────────────────────────────────────────────

#[test]
fn a_table_whose_rights_are_taken_away_is_still_asserted() {
    for (before, after) in [
        ("", "revoke all on public.notes from anon, authenticated;"),
        ("", "revoke all privileges on table notes from anon; revoke all on notes from authenticated;"),
        ("", "revoke all on all tables in schema public from public, anon, authenticated;"),
        ("", "revoke select, insert, update, delete on public.notes from anon, authenticated;"),
        ("alter default privileges in schema public revoke all on tables from anon, authenticated;\n", ""),
        ("alter default privileges for role postgres in schema public revoke all on tables from anon, authenticated;\n", ""),
        ("", "revoke all on public.notes from anon, authenticated; grant all on public.notes to service_role;"),
        ("", "revoke usage on schema public from public, anon, authenticated;"),
    ] {
        assert_eq!(notes(&format!("{before}{NOTES}{after}")), "critical", "{before}{after}");
    }
    // The message says what the statement does and does not claim that everyone gets in.
    let sql = format!("{NOTES}revoke all on public.notes from anon, authenticated;");
    let message = &check(&[(MIGRATION, &sql)])[0].message;
    assert!(message.contains("takes the rights"), "{message}");
    assert!(
        !message.contains("can read or change every row"),
        "{message}"
    );
}

#[test]
fn rights_that_are_left_keep_the_table_reachable() {
    for (before, after) in [
        ("", "revoke all on public.notes from anon;"),
        ("", "revoke all on public.notes from public;"),
        ("", "revoke all on public.tags from anon, authenticated;"),
        ("", "revoke all on public.notes from anon, authenticated; grant select, insert on public.notes to authenticated;"),
        ("", "revoke all on public.notes from anon, authenticated; grant all on all tables in schema public to anon;"),
        ("", "revoke all on public.notes from anon, authenticated; grant select, update on public.notes to public;"),
        ("", "revoke all on all tables in schema app from anon, authenticated;"),
        ("revoke all on all tables in schema public from anon, authenticated;\n", ""),
        ("", "alter default privileges in schema public revoke all on tables from anon, authenticated;"),
        ("alter default privileges for role other in schema public revoke all on tables from anon, authenticated;\n", ""),
        ("alter default privileges in schema public revoke all on sequences from anon, authenticated;\n", ""),
        ("", "revoke grant option for all on public.notes from anon, authenticated;"),
        ("", "-- revoke all on public.notes from anon, authenticated;"),
        ("", "revoke usage on schema public from anon, authenticated;"),
    ] {
        assert_eq!(notes(&format!("{before}{NOTES}{after}")), "critical", "{before}{after}");
    }
}

#[test]
fn a_table_that_outsiders_can_only_read_is_for_a_reviewer() {
    let read_only =
        "revoke insert, update, delete, truncate on public.notes from anon, authenticated;";
    assert_eq!(notes(&format!("{NOTES}{read_only}")), "review");
    let given = "revoke all on public.notes from anon, authenticated; grant select on public.notes to anon;";
    assert_eq!(notes(&format!("{NOTES}{given}")), "review");
    let one_left = "revoke insert, update on public.notes from anon, authenticated;";
    assert_eq!(notes(&format!("{NOTES}{one_left}")), "critical");
}

#[test]
fn the_declarative_schema_does_not_give_back_a_right() {
    // Only read, which is a question. With its first rights the table is a fault.
    let closed = format!(
        "{NOTES}revoke all on public.notes from anon, authenticated; \
         grant select on public.notes to anon;"
    );
    let schema = "supabase/schemas/notes.sql";
    let files = [(MIGRATION, closed.as_str()), (schema, NOTES)];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "review");
    let dropped = format!("{closed} drop table public.notes;");
    let files = [(MIGRATION, dropped.as_str()), (schema, NOTES)];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "critical");
}

// ── What the API serves ─────────────────────────────────────────────────────────────────────

fn with_settings(settings: &str, sql: &str, object: &str) -> String {
    let files = [("supabase/config.toml", settings), (MIGRATION, sql)];
    said(&files, RULE_RLS_ENABLED, object)
}

#[test]
fn a_schema_that_the_api_does_not_serve_is_held() {
    let table = "create table internal.log (id int);\n";
    let policies = format!("{table}create policy p on internal.log using (true);");
    let off = format!("{table}alter table internal.log disable row level security;");
    for sql in [table, &policies, &off] {
        let settings = "[api]\nschemas = [\"public\"]\n";
        assert_eq!(
            with_settings(settings, sql, "internal.log"),
            "held",
            "{sql}"
        );
    }
    // The clean schema does not vouch for the one that is served.
    let both = format!("{table}{NOTES}");
    let settings = "[api]\nschemas = [\"public\"]\n";
    assert_eq!(with_settings(settings, &both, "public.notes"), "critical");
    let served = "[api]\nschemas = [\"public\", \"internal\"]\n";
    let granted = format!("{table}grant select, insert on internal.log to anon;");
    assert_eq!(with_settings(served, &granted, "internal.log"), "critical");
    // Served, but nothing shows a right on it: outside `public` nobody gets one by default.
    assert_eq!(with_settings(served, table, "internal.log"), "review");
}

#[test]
fn a_project_whose_api_is_switched_off_is_held() {
    assert_eq!(
        with_settings("[api]\nenabled = false\n", NOTES, "public.notes"),
        "held"
    );
    for settings in [
        "[api]\nenabled = true\n",
        "[api]\n# enabled = false\n",
        "[storage]\nenabled = false\n",
    ] {
        assert_eq!(
            with_settings(settings, NOTES, "public.notes"),
            "critical",
            "{settings}"
        );
    }
    let files = [
        ("supabase/config.json", "{\"api\": {\"enabled\": false}}"),
        (MIGRATION, NOTES),
    ];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "held");
}

#[test]
fn a_schema_that_no_settings_file_places_is_for_a_reviewer_when_something_points_outside() {
    let table = "create table app.notes (id int);\n";
    let app = |more: &str| {
        let sql = format!("{table}{more}");
        said(&[(MIGRATION, &sql)], RULE_RLS_ENABLED, "app.notes")
    };
    assert_eq!(
        app(""),
        "held",
        "only `public` is served unless the settings say otherwise"
    );
    assert_eq!(
        app("grant select, update on app.notes to authenticated;"),
        "review"
    );
    assert_eq!(app("create policy p on app.notes using (true);"), "review");
    assert_eq!(
        app("alter table app.notes disable row level security;"),
        "review"
    );
}

// ── Tables that this repository does not create ─────────────────────────────────────────────

#[test]
fn a_policy_on_a_table_made_elsewhere_is_not_a_fault() {
    let policy = "create policy p on storage.objects for select using (bucket_id = 'a');";
    assert_eq!(
        said(&[(MIGRATION, policy)], RULE_RLS_ENABLED, "storage.objects"),
        "info",
        "a row of information, and no question for a reviewer"
    );
    let policy = "create policy p on public.notes for select using (true);";
    assert_eq!(
        notes(policy),
        "review",
        "made in the dashboard, it is on from the start"
    );
    // Switched off by a migration, or created here: a fault.
    assert_eq!(notes(&format!("{policy}{OFF}")), "critical");
    assert_eq!(notes(&format!("{NOTES}{policy}")), "critical");
    let storage = "alter table storage.objects disable row level security;";
    assert_eq!(
        said(&[(MIGRATION, storage)], RULE_RLS_ENABLED, "storage.objects"),
        "critical"
    );
}

#[test]
fn a_plain_postgresql_project_needs_an_api_on_top_for_a_fault() {
    let sql = format!("{NOTES}{ON}{OFF}").replace("auth.uid() = id", "true");
    let plain = [("db/migrations/1.sql", sql.as_str())];
    assert_eq!(said(&plain, RULE_RLS_ENABLED, "public.notes"), "review");
    for (path, text) in [
        ("db/roles.sql", "grant usage on schema public to anon;"),
        (
            "docker-compose.yml",
            "services:\n  api:\n    image: postgrest/postgrest:v12\n",
        ),
        (
            "docker-compose.yaml",
            "services:\n  api:\n    image: hasura/graphql-engine:v2\n",
        ),
    ] {
        let files = [("db/migrations/1.sql", sql.as_str()), (path, text)];
        assert_eq!(
            said(&files, RULE_RLS_ENABLED, "public.notes"),
            "critical",
            "{path}"
        );
    }
    // Visitors may only read, but a role of the project's own may change the rows: the API may work
    // as that one, so it stays a fault.
    let read_only = format!(
        "{sql}revoke all on public.notes from anon, authenticated;\n\
         grant select on public.notes to anon;\n"
    );
    let own_role = format!("{read_only}grant insert, update on public.notes to app_writer;\n");
    for (sql, expected) in [(&read_only, "review"), (&own_role, "critical")] {
        let files = [
            ("db/migrations/1.sql", sql.as_str()),
            (
                "docker-compose.yml",
                "services:\n  api:\n    image: postgrest/postgrest:v12\n",
            ),
        ];
        let answer = said(&files, RULE_RLS_ENABLED, "public.notes");
        assert_eq!(answer, expected, "{sql}");
    }
    // Never switched on is no fault there at all.
    assert_eq!(
        said(
            &[("db/migrations/1.sql", NOTES)],
            RULE_RLS_ENABLED,
            "public.notes"
        ),
        "quiet"
    );
}

// ── SUPABASE-RLS-NO-POLICY-1 ────────────────────────────────────────────────────────────────

const LOCKED: &str = "create table public.notes (id uuid primary key);\n\
    alter table public.notes enable row level security;\n";

#[test]
fn a_table_without_a_policy_is_a_question_and_no_fault() {
    let files = [(MIGRATION, LOCKED)];
    assert_eq!(said(&files, RULE_RLS_NO_POLICY, "public.notes"), "review");
    let found = check(&files);
    let message = &found[0].message;
    assert!(message.contains("only the server uses it"), "{message}");
    assert!(!message.contains("master"), "{message}");
    assert!(!message.contains("feature is broken"), "{message}");
}

#[test]
fn rights_given_by_name_and_no_policy_are_the_fault() {
    for grant in [
        "grant select on public.notes to authenticated;",
        "grant select, insert on table public.notes to anon, authenticated;",
        "grant update (id) on public.notes to authenticated;",
        "grant all on public.notes to authenticated;",
    ] {
        assert_eq!(no_policy(&format!("{LOCKED}{grant}")), "medium", "{grant}");
    }
    // A policy that was dropped again leaves the table without one.
    let dropped = "grant select on public.notes to anon; create policy p on public.notes \
        for select using (true); drop policy p on public.notes;";
    assert_eq!(no_policy(&format!("{LOCKED}{dropped}")), "medium");
}

#[test]
fn rights_that_say_nothing_about_the_app_are_no_evidence() {
    for more in [
        // Every dump of a Supabase project holds these for every table.
        "GRANT ALL ON TABLE \"public\".\"notes\" TO \"anon\"; \
         GRANT ALL ON TABLE \"public\".\"notes\" TO \"service_role\";",
        "grant select on table \"public\".\"notes\" to \"anon\"; \
         grant select on table \"public\".\"notes\" to \"service_role\";",
        "grant all on all tables in schema public to anon, authenticated;",
        "grant select on public.tags to authenticated;",
        "grant select on public.notes to service_role;",
        "grant select on public.notes to anon; revoke select on public.notes from anon;",
    ] {
        assert_eq!(no_policy(&format!("{LOCKED}{more}")), "review", "{more}");
    }
}

#[test]
fn a_table_nobody_outside_reaches_needs_no_policy() {
    let closed = format!("{LOCKED}revoke all on public.notes from anon, authenticated;");
    assert_eq!(no_policy(&closed), "review");
    let refused = format!("{LOCKED}create policy none on public.notes for all using (false);");
    assert_eq!(no_policy(&refused), "quiet");
    let internal = LOCKED.replace("public.notes", "internal.notes");
    assert_eq!(
        said(
            &[(MIGRATION, &internal)],
            RULE_RLS_NO_POLICY,
            "internal.notes"
        ),
        "held"
    );
    let storage = "alter table storage.objects enable row level security;";
    assert_eq!(
        said(
            &[(MIGRATION, storage)],
            RULE_RLS_NO_POLICY,
            "storage.objects"
        ),
        "held"
    );
}

#[test]
fn a_policy_written_in_a_do_block_is_a_policy() {
    for block in [
        "do $$ begin create policy p on public.notes for select using (true); end $$;",
        "do $$ begin execute 'create policy p on public.notes for select using (true)'; end $$;",
    ] {
        let granted = format!("{LOCKED}grant select on public.notes to anon;{block}");
        assert_eq!(no_policy(&granted), "held", "{block}");
        let dropped = "do $$ begin if current_user = 'x' then drop policy p on public.notes; \
            end if; end $$;";
        assert_eq!(
            no_policy(&format!("{granted}{dropped}")),
            "medium",
            "{block}"
        );
    }
    // Under a condition, for another table, in a loop, or only in a message, it is none.
    for block in [
        "do $$ begin if not exists (select 1 from pg_policies where policyname = 'p') then \
         create policy p on public.notes for select using (true); end if; end $$;",
        "do $$ declare t text; begin foreach t in array array['notes'] loop \
         execute format('create policy p on public.%I for select using (true)', t); \
         end loop; end $$;",
        "do $$ begin create policy p on public.tags for select using (true); end $$;",
        "do $$ begin raise notice 'create policy p on public.notes using (true)'; end $$;",
        "do $$ declare t text; begin foreach t in array array['tags'] loop \
         execute format('create policy p on public.%I for select using (true)', t); \
         end loop; end $$;",
    ] {
        let granted = format!("{LOCKED}grant select on public.notes to anon;{block}");
        assert_eq!(no_policy(&granted), "medium", "{block}");
    }
}

#[test]
fn a_later_file_is_read_with_the_first() {
    let files = [(MIGRATION, NOTES), (LATER, ON)];
    assert_eq!(said(&files, RULE_RLS_ENABLED, "public.notes"), "quiet");
    assert_eq!(said(&files, RULE_RLS_NO_POLICY, "public.notes"), "quiet");
}

#[test]
fn in_a_plain_project_a_reason_elsewhere_is_held_too() {
    let grant = "grant select, insert on public.notes to anon;";
    let base = format!("{NOTES}{ON}{grant}{OFF}");
    let plain = |more: &str| {
        let sql = format!("{base}{more}");
        said(
            &[("db/migrations/1.sql", &sql)],
            RULE_RLS_ENABLED,
            "public.notes",
        )
    };
    assert_eq!(plain(""), "critical");
    let revoked = "revoke all on public.notes from anon, authenticated;";
    assert_eq!(plain(revoked), "critical");
    let again = "do $$ begin alter table public.notes enable row level security; end $$;";
    assert_eq!(plain(again), "held");
    let maybe = "do $$ begin if current_setting('app.env') = 'prod' then \
        alter table public.notes enable row level security; end if; end $$;";
    assert_eq!(plain(maybe), "critical");
}

// ── The place, the severity and the one row of a table ──────────────────────────────────────

/// The row of `SUPABASE-RLS-ENABLED-1` for `object`: held or review, severity, file and line.
fn row(files: &[(&str, &str)], object: &str) -> (bool, &'static str, String, usize) {
    let rows: Vec<ArchViolation> = check(files)
        .into_iter()
        .filter(|v| v.rule_id == RULE_RLS_ENABLED && v.object.as_deref() == Some(object))
        .collect();
    assert_eq!(rows.len(), 1, "{rows:#?}");
    let v = &rows[0];
    let asks = v.grade == ViolationGrade::Review;
    (asks, v.severity, v.file.clone(), v.line)
}

#[test]
fn a_policy_on_a_table_that_no_file_creates_is_held_at_the_policy_and_not_critical() {
    let sql = "-- access\n\ncreate policy p on vault_x.items for select using (true);\n";
    let at = (true, "medium", MIGRATION.to_string(), 3);
    assert_eq!(row(&[(MIGRATION, sql)], "vault_x.items"), at);
    let in_public = sql.replace("vault_x", "public");
    assert_eq!(row(&[(MIGRATION, &in_public)], "public.items"), at);
    let served = "[api]\nschemas = [\"public\", \"vault_x\"]\n";
    let files = [("supabase/config.toml", served), (MIGRATION, sql)];
    assert_eq!(row(&files, "vault_x.items"), at);
    // Switched off here: that can be seen, whoever made the table.
    let off = "alter table public.items disable row level security;\n";
    let files = [(MIGRATION, in_public.as_str()), (LATER, off)];
    assert_eq!(
        row(&files, "public.items"),
        (false, "critical", LATER.to_string(), 1)
    );
}

#[test]
fn a_disable_in_a_schema_that_the_api_does_not_serve_is_held_and_stays_critical() {
    let settings = "[api]\nschemas = [\"public\"]\n";
    let sql = "create table internal.log (id int);\n\
               alter table internal.log enable row level security;\n\
               alter table internal.log disable row level security;\n";
    let files = [("supabase/config.toml", settings), (MIGRATION, sql)];
    assert_eq!(
        row(&files, "internal.log"),
        (true, "critical", MIGRATION.to_string(), 3)
    );
}

#[test]
fn the_most_severe_row_of_a_table_is_the_one_that_stays() {
    let settings = "[api]\nschemas = [\"public\"]\n";
    let table = "create table internal.log (id int);\n";
    let down = "supabase/migrations/20240201000000_x.down.sql";
    let off = "alter table internal.log disable row level security;\n";
    // The migrations give a note, the undo file a disable.
    let files = [
        ("supabase/config.toml", settings),
        (MIGRATION, table),
        (down, off),
    ];
    assert_eq!(
        row(&files, "internal.log"),
        (true, "critical", down.to_string(), 1)
    );
    // A row of the other rule for the table hides no disable in a file beside the project.
    let on = format!("{NOTES}alter table public.notes enable row level security;\n");
    let script = "tools/open.sql";
    let off = "alter table public.notes disable row level security;\n";
    let files = [(MIGRATION, on.as_str()), (script, off)];
    assert_eq!(said(&files, RULE_RLS_NO_POLICY, "public.notes"), "review");
    assert_eq!(
        row(&files, "public.notes"),
        (true, "critical", script.to_string(), 1)
    );
}
