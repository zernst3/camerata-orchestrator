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
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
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

#[test]
fn a_comment_that_names_an_api_role_is_no_evidence_of_a_data_api() {
    for (comment, reported) in [
        ("-- anon never sees this\n", 0),
        ("revoke all on t from anon;", 1),
    ] {
        let sql = format!("{comment}{WRITE}");
        let vs = check(
            &PrivilegedFunctionNoAuthzChecker,
            &[("db/schema.sql", &sql)],
        );
        assert_eq!(vs.len(), reported, "{comment}: {vs:#?}");
    }
}

// ── 2. Who can call it ──────────────────────────────────────────────────────────────────────

#[test]
fn a_privileged_function_with_no_grant_is_reported_by_both_rules() {
    assert_eq!(both("", ""), (1, 1));
    let vs = writes(WRITE);
    assert_eq!(vs[0].severity, SEVERITY_HIGH);
    assert!(
        vs[0]
            .message
            .contains("No plain REVOKE in this SQL takes it away"),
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
        !message.contains("No plain REVOKE in this SQL takes it away"),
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
    let files = [
        ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
        (MIGRATION, granted.as_str()),
    ];
    assert!(check(&PrivilegedFunctionNoAuthzChecker, &files).is_empty());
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
fn a_grant_by_name_counts_while_no_file_shows_which_schemas_the_api_exposes() {
    let in_api = |sql: &str| sql.replace("public.", "api.");
    let grant = |function: &str| format!("grant execute on function api.{function} to anon;");
    let run = plpgsql("q text", "", "execute q;");
    let dynamic = &DynamicSqlExecInjectionChecker as &dyn ArchChecker;
    let cases = [
        (dynamic, in_api(&run), grant("run_sql(text)")),
        (
            &PrivilegedFunctionNoAuthzChecker,
            in_api(WRITE),
            grant("wipe(uuid)"),
        ),
        (
            &CrossTenantDefinerReadChecker,
            in_api(READ),
            grant("invoices_of(uuid)"),
        ),
    ];
    for (checker, function, grant) in cases {
        let granted = format!("{function}{grant}");
        let config = |schemas: &str| format!("[api]\nschemas = [{schemas}]\n");
        // No configuration, and one that does not name the schemas: nobody can tell.
        for silent in [None, Some("[api]\nport = 54321\n"), Some("not [[ toml")] {
            let mut files = vec![(MIGRATION, granted.as_str())];
            files.extend(silent.map(|text| ("supabase/config.toml", text)));
            let vs = check(checker, &files);
            assert_eq!(vs.len(), 1, "{silent:?}: {vs:#?}");
            let message = &vs[0].message;
            assert!(message.contains("grants EXECUTE"), "{message}");
            assert!(
                message.contains("do not show which schemas the API exposes"),
                "{message}"
            );
        }
        // The configuration names the schema: open for certain.
        let open = config("\"public\", \"api\"");
        let files = [
            ("supabase/config.toml", open.as_str()),
            (MIGRATION, granted.as_str()),
        ];
        let vs = check(checker, &files);
        assert_eq!(vs.len(), 1, "{vs:#?}");
        assert!(
            !vs[0].message.contains("do not show which schemas"),
            "{}",
            vs[0].message
        );
    }
    // The clean twins: the configuration leaves the schema out, or nothing but the default is left.
    let granted = format!("{}{}", in_api(WRITE), grant("wipe(uuid)"));
    let files = [
        (
            "supabase/config.toml",
            "[api]\nschemas = [\"public\", \"graphql_public\"]\n",
        ),
        (MIGRATION, granted.as_str()),
    ];
    assert!(check(&PrivilegedFunctionNoAuthzChecker, &files).is_empty());
    assert!(writes(&in_api(WRITE)).is_empty());
}

#[test]
fn caller_sql_granted_to_anon_in_a_schema_no_file_places_stays_critical() {
    let run = plpgsql("q text", "", "execute q;").replace("public.", "api.");
    let granted = format!("{run}grant execute on function api.run_sql(text) to anon;");
    let vs = dynamic(&granted);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
    assert_eq!(dynamic(&run)[0].severity, SEVERITY_HIGH);
}

#[test]
fn a_plain_postgres_project_follows_the_same_list_of_schemas() {
    // Neither file name nor text says Supabase, only the configuration beside them does.
    let granted = format!("{WRITE}grant execute on function public.wipe(uuid) to public;")
        .replace("public.wipe", "internal.wipe");
    let alone = [("db/schema.sql", granted.as_str())];
    assert_eq!(check(&PrivilegedFunctionNoAuthzChecker, &alone).len(), 1);
    let placed = [
        ("db/schema.sql", granted.as_str()),
        ("supabase/config.toml", "[api]\nschemas = [\"public\"]\n"),
    ];
    assert!(check(&PrivilegedFunctionNoAuthzChecker, &placed).is_empty());
}

#[test]
fn two_projects_in_one_repository_do_not_share_their_rights() {
    let grant = format!("{WRITE}grant execute on function public.wipe(uuid) to anon;\n");
    let revoke = format!(
        "{WRITE}revoke execute on function public.wipe(uuid) from public, anon, authenticated;\n"
    );
    let defaults = format!(
        "alter default privileges revoke execute on functions from public;\n\
         alter default privileges in schema public revoke execute on functions \
         from anon, authenticated;\n{WRITE}"
    );
    let a = "apps/a/supabase/migrations/0001_fn.sql";
    let b = "apps/b/supabase/migrations/0001_fn.sql";
    for (in_a, in_b, reported, case) in [
        (
            grant.as_str(),
            revoke.as_str(),
            vec![a],
            "b revokes, a stays open",
        ),
        (
            defaults.as_str(),
            WRITE,
            vec![b],
            "a revokes the defaults, b does not",
        ),
        (WRITE, WRITE, vec![a, b], "both open"),
        (revoke.as_str(), defaults.as_str(), vec![], "both closed"),
    ] {
        let vs = check(&PrivilegedFunctionNoAuthzChecker, &[(a, in_a), (b, in_b)]);
        let files: Vec<&str> = vs.iter().map(|v| v.file.as_str()).collect();
        assert_eq!(files, reported, "{case}");
    }
}

#[test]
fn each_project_follows_its_own_list_of_exposed_schemas() {
    let open = WRITE.replace("public.wipe", "api.wipe");
    let files = [
        (
            "apps/a/supabase/config.toml",
            "[api]\nschemas = [\"api\"]\n",
        ),
        ("apps/a/supabase/migrations/0001_fn.sql", open.as_str()),
        (
            "apps/b/supabase/config.toml",
            "[api]\nschemas = [\"public\"]\n",
        ),
        ("apps/b/supabase/migrations/0001_fn.sql", open.as_str()),
    ];
    let vs = check(&PrivilegedFunctionNoAuthzChecker, &files);
    let files: Vec<&str> = vs.iter().map(|v| v.file.as_str()).collect();
    assert_eq!(files, ["apps/a/supabase/migrations/0001_fn.sql"]);
}

#[test]
fn sql_outside_the_supabase_folder_still_counts_for_the_project_it_belongs_to() {
    let revoke = "revoke execute on function public.wipe(uuid) from public, anon, authenticated;";
    // One project: every file is about its database, wherever it stands.
    for (function, rights) in [
        (MIGRATION, "db/rights.sql"),
        ("apps/a/supabase/migrations/1.sql", "db/rights.sql"),
        (
            "packages/supabase/supabase/migrations/1.sql",
            "packages/supabase/sql/rights.sql",
        ),
    ] {
        let vs = check(
            &PrivilegedFunctionNoAuthzChecker,
            &[(function, WRITE), (rights, revoke)],
        );
        assert!(vs.is_empty(), "{function}: {vs:#?}");
    }
    // Two projects: a file in the folder of one of them is about that one.
    let vs = check(
        &PrivilegedFunctionNoAuthzChecker,
        &[
            ("apps/a/supabase/migrations/1.sql", WRITE),
            ("apps/a/db/rights.sql", revoke),
            ("apps/b/supabase/migrations/1.sql", WRITE),
        ],
    );
    let files: Vec<&str> = vs.iter().map(|v| v.file.as_str()).collect();
    assert_eq!(files, ["apps/b/supabase/migrations/1.sql"]);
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

/// The texts of the PostgreSQL manual: `$tag$...$tag$` and `E'...'` are fixed text like `'...'`.
const FIXED_TEXTS: &[&str] = &[
    "execute $q$select * from $q$ || quote_ident(c);",
    "execute $$select * from $$ || quote_ident(c) || $$ where a = $$ || quote_literal(p);",
    "execute E'select *\\n from ' || quote_ident(c);",
    "execute E'select \\'a\\' || b from ' || quote_ident(c);",
    "execute e'it\\'s ' || quote_literal(p) || E'\\'';",
    "execute $q$update a set b = b || 'x'$q$;",
    "execute $q$select a || b from t$q$ into n;",
    "execute $q$select a from t where b = 'it''s' || c$q$ || format(' limit %L', p);",
    "execute format($q$select a, b from t where c = %L and d = 'x' || e$q$, p);",
    "execute format($q$select a, b from t where c = %s$q$, quote_literal(p));",
    "execute $q$select format('%s', a) from t$q$;",
    "execute 'select format(''%s'', a) from t';",
    "execute $q$insert into t select a from u$q$ || format(' where b = %L', p);",
    "execute 'select ' 'a from ' || quote_ident(c);",
    "execute U&'select \\0061 from ' || quote_ident(c);",
    "v := $q$select * from $q$ || quote_ident(c); execute v;",
    "v := $q$select a; select b || c$q$; execute v;",
    "v := E'a\\';' || quote_literal(p); execute v;",
    "for r in execute $q$select a from t loop$q$ || quote_ident(c) loop null; end loop;",
    "raise notice $m$execute 'x' || p;$m$;",
];

#[test]
fn a_dollar_quoted_text_and_an_escape_string_are_fixed_text() {
    for body in FIXED_TEXTS {
        let tag = "$body$";
        let sql = plpgsql("p text, c text", "declare v text; n int; r record;", body);
        let vs = dynamic(
            &sql.replacen("$$ declare", &format!("{tag} declare"), 1)
                .replace("end; $$;", &format!("end; {tag};")),
        );
        assert!(vs.is_empty(), "{body}: {vs:#?}");
    }
}

#[test]
fn an_unquoted_value_beside_a_dollar_quoted_text_or_an_escape_string_counts() {
    for body in [
        "execute $q$select * from $q$ || c;",
        "execute $q$select a -- why\n from $q$ || c;",
        "execute $q$select a -- why $q$ || c;",
        "execute $q$insert into t select a from $q$ || c;",
        "execute $q$it's $q$ || c || $q$ it's$q$;",
        "execute E'select \\'a\\' from ' || c;",
        "execute E'select a -- \\' ' || c;",
        "execute 'a\\' || c;",
        "execute c || E'\\'';",
        "execute format($q$select a, b from t where c = %s$q$, p);",
        "execute format($q$select ')' from t where c = %s$q$, p);",
        "execute $q$select $q$ || quote_ident(c) || p;",
        "v := $q$select ; $q$ || c; execute v;",
        "raise notice $m$it's$m$; execute 'select ' || c;",
        "raise notice E'it\\'s'; execute 'select ' || c;",
        // A text only looks whole: it starts and ends with a quote.
        "execute 'select ' || (case when true then c else 'x' end);",
    ] {
        let sql = plpgsql("p text, c text", "declare v text;", body)
            .replacen("$$ declare", "$body$ declare", 1)
            .replace("end; $$;", "end; $body$;");
        let vs = dynamic(&sql);
        assert_eq!(vs.len(), 1, "{body}: {vs:#?}");
    }
}

#[test]
fn a_comment_is_told_from_code_beside_a_dollar_quoted_text() {
    // The apostrophe is text, so the comment after it is a comment and no check on the caller.
    for text in [
        "raise notice $m$it's done$m$;",
        "raise notice E'it\\'s done';",
    ] {
        let body = format!("begin {text} -- auth.uid() is checked elsewhere\n");
        let write = WRITE
            .replace("begin", &body)
            .replacen("$$ begin", "$body$ begin", 1)
            .replace("$$;", "$body$;");
        assert_eq!(writes(&write).len(), 1, "{text}");
        let read = format!(
            "create function public.invoices_of(p_org uuid) returns setof invoices \
             language plpgsql security definer as $body$ {body} return query \
             select * from invoices where org_id = p_org; end; $body$;"
        );
        assert_eq!(reads(&read).len(), 1, "{text}");
    }
    // The twin: the check stands in the code.
    let guard = "begin raise notice $m$it's$m$; if auth.uid() is null then return; end if;";
    let write = WRITE
        .replace("begin", guard)
        .replacen("$$ begin", "$body$ begin", 1)
        .replace("$$;", "$body$;");
    assert!(writes(&write).is_empty());
}

// ── 5. Types whose text can't carry SQL ─────────────────────────────────────────────────────

/// One group of types to a line: whole numbers, other numbers, yes or no, ids, dates and times,
/// and the names of database objects, which PostgreSQL quotes where they need it.
const TYPES_WITHOUT_SQL: &[&[&str]] = &[
    &[
        "integer",
        "int",
        "bigint",
        "smallint",
        "int4",
        "INT8",
        "pg_catalog.int4",
        "\"int4\"",
    ],
    &[
        "numeric",
        "numeric(10,2)",
        "decimal",
        "real",
        "double precision",
        "float8",
    ],
    &["boolean", "bool"],
    &["uuid", "\"uuid\""],
    &[
        "date",
        "time",
        "timestamp",
        "timestamptz",
        "timestamp with time zone",
        "timestamp(3) without time zone",
        "interval",
    ],
    &[
        "regclass",
        "regtype",
        "regproc",
        "regprocedure",
        "regrole",
        "regnamespace",
        "oid",
    ],
];

const TYPES_WITH_SQL: &[&str] = &[
    "text",
    "varchar(20)",
    "character varying",
    "name",
    "json",
    "jsonb",
    "citext",
    "order_status",
    "public.int4",
    "integer[]",
    "orders.id%type",
];

#[test]
fn a_parameter_whose_type_cannot_carry_sql_is_silent() {
    for group in TYPES_WITHOUT_SQL {
        for ty in *group {
            for body in [
                "execute 'select * from t where a = ' || p;",
                "execute 'select * from t where a = ' || p::text || ' limit 1';",
                "execute format('select * from t where a = %s', p);",
                "v := 'select * from t where a = ' || p; execute v;",
                "execute 'select * from t where a = ' || $1;",
            ] {
                for params in [format!("p {ty}"), format!("p {ty} default null")] {
                    let vs = dynamic(&plpgsql(&params, "declare v text;", body));
                    assert!(vs.is_empty(), "({params}) {body}: {vs:#?}");
                }
            }
            let vs = dynamic(&plpgsql(ty, "", "execute 'select ' || $1;"));
            assert!(vs.is_empty(), "({ty}) without a name: {vs:#?}");
        }
    }
}

#[test]
fn a_parameter_of_any_other_type_is_still_reported() {
    for ty in TYPES_WITH_SQL {
        for body in [
            "execute 'select * from t where a = ' || p;",
            "execute format('select * from t where a = %s', p);",
        ] {
            let vs = dynamic(&plpgsql(&format!("p {ty}"), "", body));
            assert_eq!(vs.len(), 1, "(p {ty}) {body}: {vs:#?}");
            assert_eq!(vs[0].severity, SEVERITY_CRITICAL);
        }
    }
}

#[test]
fn a_harmless_type_that_is_cast_to_text_and_changed_is_reported() {
    for group in TYPES_WITHOUT_SQL {
        let ty = group[0];
        for body in [
            "execute 'select * from ' || replace(p::text, '\"', '');",
            "execute 'select * from ' || trim(both '\"' from p::text);",
            "execute format('select * from %s', lower(p::text));",
            "v := replace(p::text, '\"', ''); execute 'select * from ' || v;",
        ] {
            let vs = dynamic(&plpgsql(&format!("p {ty}"), "declare v text;", body));
            assert_eq!(vs.len(), 1, "(p {ty}) {body}: {vs:#?}");
        }
    }
}

#[test]
fn a_harmless_parameter_hides_neither_its_neighbor_nor_a_variable_of_its_name() {
    for (declare, body) in [
        ("", "execute 'select ' || p || q;"),
        ("", "execute format('select %s, %s', p, q);"),
        // The inner `p` is another variable, and it holds text.
        ("declare p text := q;", "execute 'select ' || p;"),
        ("", "execute q;"),
        ("declare r record;", "execute 'select ' || r.p;"),
    ] {
        let vs = dynamic(&plpgsql("p integer, q text", declare, body));
        assert_eq!(vs.len(), 1, "{declare} {body}: {vs:#?}");
    }
}

#[test]
fn a_local_variable_follows_its_type_too() {
    for (declare, reported) in [
        ("declare v integer;", 0),
        ("declare v constant bigint not null := 5;", 0),
        ("declare w text; v regclass := w;", 0),
        ("declare v text;", 1),
        ("declare v t.id%type;", 1),
        ("declare v integer; begin null; end; declare v text;", 1),
    ] {
        let body = "select a into v from t; execute 'select ' || v;";
        let vs = dynamic(&plpgsql("q text", declare, body));
        assert_eq!(vs.len(), reported, "{declare}: {vs:#?}");
    }
}

#[test]
fn a_cast_to_a_harmless_type_is_as_good_as_a_harmless_parameter() {
    for (body, reported) in [
        ("execute 'select * from ' || q::regclass;", 0),
        ("execute 'select * from t limit ' || ($1)::integer;", 0),
        ("execute 'select * from ' || (q || c)::regclass;", 0),
        (
            "execute format('select * from %s', to_regclass(q)::regclass);",
            0,
        ),
        ("execute 'select * from t limit ' || coalesce(p, 10);", 0),
        (
            "execute 'select ' || coalesce(quote_literal(q), 'null');",
            0,
        ),
        ("execute 'select ' || coalesce(q, 'null');", 1),
        ("execute 'select ' || q::text;", 1),
        ("execute 'select ' || q::regclass || c;", 1),
        // The cast is about `c` alone.
        ("execute 'select ' || (q -> c::int);", 1),
        (
            "execute 'select * from ' || replace(q::regclass::text, '\"', '');",
            1,
        ),
    ] {
        let vs = dynamic(&plpgsql("q text, c text, p integer", "", body));
        assert_eq!(vs.len(), reported, "{body}: {vs:#?}");
    }
}

/// #1638: the settings file in force is read whatever its format, for the function rules too.
#[test]
fn the_exposed_schemas_come_from_the_settings_file_in_force_in_every_format() {
    let open = WRITE.replace("public.wipe", "api.wipe");
    let granted = format!("{open}grant execute on function api.wipe(uuid) to authenticated;");
    let count = |files: &[(&str, &str)]| check(&PrivilegedFunctionNoAuthzChecker, files).len();
    let exposes_api = r#"{ "api": { "schemas": ["public", "api"], } } // served"#;
    let exposes_public = r#"{ "api": { "schemas": ["public"] } }"#;
    for folder in ["supabase", "apps/a/supabase"] {
        let migration = format!("{folder}/migrations/0001_fn.sql");
        let toml = format!("{folder}/config.toml");
        for name in ["config.jsonc", "config.json"] {
            let json = format!("{folder}/{name}");
            assert_eq!(
                count(&[(&json, exposes_api), (&migration, &open)]),
                1,
                "{json}"
            );
            // The schema is left out, so nobody can reach the function, granted or not. The JSON
            // file wins over a TOML file that still names it.
            let old = "[api]\nschemas = [\"api\"]\n";
            assert_eq!(
                count(&[
                    (&json, exposes_public),
                    (&toml, old),
                    (&migration, &granted)
                ]),
                0,
                "{json}"
            );
        }
    }
    // Settings that cannot be read tell nothing: the grant is reported with its doubt.
    let broken = [
        ("supabase/config.jsonc", "{ broken"),
        (MIGRATION, granted.as_str()),
    ];
    let vs = check(&PrivilegedFunctionNoAuthzChecker, &broken);
    assert_eq!(vs.len(), 1, "{vs:#?}");
    assert!(vs[0]
        .message
        .contains("do not show which schemas the API exposes"));
}
