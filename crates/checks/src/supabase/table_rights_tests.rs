//! Who a row of `SUPABASE-RLS-ENABLED-1` says can reach the table. Each case is what PostgreSQL
//! does with the statements. A mistake here keeps the row and its severity and tells the client
//! the wrong thing about it, so the tests read the sentence.

use super::rls_checker::{SupabaseRlsChecker, RULE_RLS_ENABLED};
use crate::arch_checker::{ArchChecker, RepoView};

const BOTH_SERVED: &str = "[api]\nschemas = [\"public\", \"app\"]\n";

/// The answer in the row about `object` for one migration and more files.
fn reach_with(sql: &str, more: &[(&str, &str)], object: &str) -> &'static str {
    let mut files = vec![
        ("supabase/migrations/1_a.sql", sql),
        ("supabase/config.toml", BOTH_SERVED),
    ];
    files.extend(more);
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    let found = SupabaseRlsChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    let row = found
        .iter()
        .find(|v| v.rule_id == RULE_RLS_ENABLED && v.object.as_deref() == Some(object));
    let message = &row.expect("a row about the table").message;
    let says = [
        ("The API roles can reach the table", "open"),
        ("The API roles can only read it", "read only"),
        ("rights of `anon` and `authenticated` on it away", "closed"),
        ("no migration here gives them any", "no file says"),
        ("give rights to another role", "another role"),
        ("give rights in a file beside", "another role"),
    ];
    let mut hits = says.iter().filter(|(text, _)| message.contains(text));
    let answer = hits
        .next()
        .unwrap_or_else(|| panic!("nothing about the rights: {message}"));
    answer.1
}

/// [`reach_with`] for `public.notes`, which `sql` makes at `{t}`.
fn notes(sql: &str) -> &'static str {
    let sql = sql.replace("{t}", "create table public.notes (id uuid primary key);");
    reach_with(&sql, &[], "public.notes")
}

/// The same for `app.notes`, a table in a schema of the project's own that the API serves too.
fn app_notes(sql: &str) -> &'static str {
    let sql = sql.replace("{t}", "create table app.notes (id uuid primary key);");
    reach_with(&format!("create schema app; {sql}"), &[], "app.notes")
}

fn all(answers: fn(&str) -> &'static str, cases: &[(&str, &'static str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter(|(sql, expected)| answers(sql) != *expected)
        .map(|(sql, expected)| format!("{sql}\n    {} and not {expected}", answers(sql)))
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

const CLOSED: &str = "revoke all on public.notes from anon, authenticated;";

#[test]
fn a_right_is_gone_once_it_is_taken_and_back_once_it_is_given() {
    let after = |more: &str| format!("{{t}} {CLOSED} {more}");
    all(
        notes,
        &[
            // The owner is nobody from outside.
            (
                &format!("{{t}} {CLOSED} grant select on public.notes to postgres;"),
                "closed",
            ),
            ("{t}", "open"),
            (&after(""), "closed"),
            (&after("grant select on public.notes to anon;"), "read only"),
            (
                &after("grant update (title) on public.notes to anon;"),
                "open",
            ),
            (
                &after("grant all privileges on public.notes to anon;"),
                "open",
            ),
            (
                &after("grant all on table public.a, public.notes to anon;"),
                "open",
            ),
            (&after("grant insert on public.notes to public;"), "open"),
            // Every table lets them read: nobody decided it for this one.
            (
                &after("grant select on all tables in schema public to anon;"),
                "open",
            ),
            (
                &after("grant all on all tables in schema public to anon;"),
                "open",
            ),
            (
                &after("grant all on all tables in schema app to anon;"),
                "closed",
            ),
            (&after("grant all on public.other to anon;"), "closed"),
            (&after("grant usage on schema public to anon;"), "closed"),
            (
                &after("grant all on sequence public.notes to anon;"),
                "closed",
            ),
            (
                &after("grant all on public.notes to service_role;"),
                "closed",
            ),
            ("{t} revoke all on public.notes from anon;", "open"),
            (
                "{t} revoke all privileges on public.notes from anon, authenticated;",
                "closed",
            ),
            (
                "{t} revoke all on all tables in schema public from anon, authenticated;",
                "closed",
            ),
            (
                "{t} revoke all on all tables in schema app from anon, authenticated;",
                "open",
            ),
            (
                "{t} revoke insert, update, delete on public.notes from anon, authenticated;",
                "read only",
            ),
            (
                "{t} revoke insert, update on public.notes from anon, authenticated;",
                "open",
            ),
            (
                "{t} revoke select on public.notes from anon, authenticated;",
                "open",
            ),
            // Taken from a column, the right on the table stays. The option to pass it on is not it.
            (
                "{t} revoke all (id) on public.notes from anon, authenticated;",
                "open",
            ),
            (
                "{t} revoke grant option for all on public.notes from anon, authenticated;",
                "open",
            ),
        ],
    );
}

/// A block does what the same statements do beside it, when it surely runs them.
#[test]
fn a_block_gives_and_takes_as_plain_statements_do() {
    let block = |body: &str| format!("{{t}} do $$ begin {body} end $$;");
    let closed = |body: &str| format!("{{t}} {CLOSED} do $$ begin {body} end $$;");
    let on_a_condition = format!("if current_user = 'ci' then {CLOSED} end if;");
    all(
        notes,
        &[
            (&block(CLOSED), "closed"),
            (&block(&on_a_condition), "open"),
            (
                &block("raise notice 'revoke all on public.notes from anon, authenticated';"),
                "open",
            ),
            (
                &closed("grant select on public.notes to anon;"),
                "read only",
            ),
            (&closed("grant all on public.notes to anon;"), "open"),
            (&format!("{{t}} begin; {CLOSED} commit;"), "closed"),
            (&format!("{{t}} begin; {CLOSED} rollback;"), "open"),
        ],
    );
}

#[test]
fn a_table_starts_with_the_rights_that_the_defaults_give() {
    const FROM: &str = "from anon, authenticated; {t}";
    let revoke = |how: &str| format!("alter default privileges {how} revoke all on tables {FROM}");
    all(
        notes,
        &[
            (&revoke("in schema public"), "closed"),
            (&revoke("for role postgres in schema public"), "closed"),
            (&revoke("for user postgres in schema public"), "closed"),
            (&revoke("for role current_user in schema public"), "closed"),
            // The defaults of another role, of another schema and of another kind of object.
            (&revoke("for role supabase_admin in schema public"), "open"),
            (&revoke("in schema app"), "open"),
            ("alter default privileges in schema public revoke all on functions from anon, authenticated; {t}", "open"),
            // Without a schema it takes nothing back that was given for one.
            (&revoke(""), "open"),
            // Only for tables that are made later.
            ("{t} alter default privileges in schema public revoke all on tables from anon, authenticated;", "open"),
            ("alter default privileges in schema public revoke insert, update, delete on tables from anon, authenticated; {t}", "open"),
            (
                "alter default privileges in schema public revoke all on tables from anon, authenticated; \
                 alter default privileges in schema public grant all on tables to anon; {t}",
                "open",
            ),
            (
                "alter default privileges in schema public revoke all on tables from anon, authenticated; \
                 {t} grant select on public.notes to anon;",
                "read only",
            ),
        ],
    );
    all(
        app_notes,
        &[
            ("{t}", "no file says"),
            ("{t} grant all on app.notes to anon;", "open"),
            ("{t} grant select on app.notes to anon;", "read only"),
            ("{t} grant all on app.notes to service_role;", "no file says"),
            ("alter default privileges in schema app grant all on tables to authenticated; {t}", "open"),
            ("alter default privileges grant all on tables to authenticated; {t}", "open"),
            ("alter default privileges in schema other grant all on tables to authenticated; {t}", "no file says"),
            ("alter default privileges in schema app grant all on tables to service_role; {t}", "closed"),
            ("alter default privileges grant all on tables to service_role; {t}", "closed"),
        ],
    );
}

/// A file that sorts first may name a table that a later one makes.
#[test]
fn what_was_said_before_the_table_was_made_counts() {
    all(
        notes,
        &[
            ("alter default privileges in schema public revoke all on tables from anon, authenticated; \
              grant all on public.notes to anon; {t}", "open"),
            // It was about another table of that name: this one is new and has every right.
            ("revoke all on public.notes from anon, authenticated; {t}", "open"),
            ("revoke all on public.notes from anon, authenticated; \
              create table if not exists public.notes (id uuid primary key);", "closed"),
        ],
    );
}

#[test]
fn a_right_reaches_people_through_the_roles_they_have() {
    let given = |more: &str| {
        format!("create role web; {{t}} {CLOSED} grant all on public.notes to web; {more}")
    };
    all(
        notes,
        &[
            (&given(""), "another role"),
            (&given("grant web to anon;"), "open"),
            (&given("grant web to service_role;"), "another role"),
            (
                &given("grant web to anon; revoke web from anon;"),
                "another role",
            ),
            (
                &given("grant web to anon; revoke web from authenticated;"),
                "open",
            ),
            (&given("alter group web add user anon;"), "open"),
            (&given("alter group web add user postgres;"), "another role"),
            (
                &given("create role mid; grant web to mid; grant mid to anon;"),
                "open",
            ),
            (&given("create role mid; grant web to mid;"), "another role"),
            (
                &given("create role late in role web; grant late to anon;"),
                "open",
            ),
            (&given("create role late in role web;"), "another role"),
        ],
    );
    let made = |how: &str| {
        format!("{{t}} {CLOSED} create role web {how}; grant all on public.notes to web;")
    };
    all(
        notes,
        &[
            (&made("nologin role anon"), "open"),
            (&made("admin anon"), "open"),
            (&made("user anon"), "open"),
            (&made("nologin role postgres"), "another role"),
        ],
    );
}

/// A revoke says that nobody outside reaches the table. It does not when the files give roles to
/// others in a way that is not followed.
#[test]
fn a_statement_about_roles_leaves_the_question_open() {
    let after = |more: &str| format!("{{t}} {CLOSED} {more}");
    let open_question = [
        "create role web;",
        "create user web;",
        "create group web;",
        "alter role web login;",
        "alter user web with password 'x';",
        "grant web to anon;",
        "reassign owned by postgres to web;",
        "set role web;",
        "set local role web;",
        "set session authorization web;",
        "create schema app authorization web;",
        "alter table public.other owner to web;",
        "do $$ begin create role web; end $$;",
        "do $$ begin execute 'grant web to anon'; end $$;",
        "do $$ begin alter table public.other owner to web; end $$;",
    ];
    for more in open_question {
        all(notes, &[(&after(more), "another role")]);
    }
    let settled = [
        "alter role authenticator set statement_timeout = '8s';",
        "alter role authenticator in database postgres set statement_timeout = '8s';",
        "alter role authenticator reset statement_timeout;",
        "alter table public.other owner to postgres;",
        "alter table public.other owner to \"postgres\";",
        "create schema app;",
        "set search_path = public;",
        "grant select on public.other to service_role;",
        "do $$ begin perform 1; end $$;",
        "do $$ begin grant select on public.other to service_role; end $$;",
        "-- create role web;",
    ];
    for more in settled {
        all(notes, &[(&after(more), "closed")]);
    }
}

/// A file that no migration tool is known to run may give the right after all.
#[test]
fn a_grant_beside_the_migrations_leaves_the_question_open() {
    let sql = format!("create table public.notes (id uuid primary key); {CLOSED}");
    let beside = |text: &str| reach_with(&sql, &[("db/rights.sql", text)], "public.notes");
    for text in [
        "grant select on public.notes to anon;",
        "grant all on all tables in schema public to authenticated;",
        "grant all on public.notes to service_role, anon;",
        "alter default privileges in schema public grant all on tables to anon;",
        "do $$ begin execute 'grant select on public.notes to ' || 'anon'; end $$;",
        "create role web;",
    ] {
        assert_eq!(beside(text), "another role", "{text}");
    }
    for text in [
        "grant select on public.notes to service_role;",
        "grant select on public.notes to postgres, service_role;",
        "grant execute on function public.f() to anon;",
        "grant execute on all functions in schema public to anon;",
        "grant usage on sequence public.s to anon;",
        "alter default privileges in schema public grant execute on functions to anon;",
        "comment on table public.notes is 'we grant select to anon';",
        "select 1;",
    ] {
        assert_eq!(beside(text), "closed", "{text}");
    }
}
