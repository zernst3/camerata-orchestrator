//! What the statements leave behind when they are replayed in order: which one counts last, what a
//! block does, and that a row names its own table's statement and no other one.

use super::rls_checker::{SupabaseRlsChecker, RULE_RLS_ENABLED, RULE_RLS_NO_POLICY};
use crate::arch_checker::{ArchChecker, ArchViolation, RepoView, ViolationGrade};

const MIGRATION: &str = "supabase/migrations/1_a.sql";
const NOTES: &str = "create table public.notes (id uuid primary key);\n";
const ON: &str = "alter table public.notes enable row level security;\n";
const POLICY: &str = "create policy p on public.notes for select using (auth.uid() = id);\n";
const COMPOSE: (&str, &str) = (
    "docker-compose.yml",
    "services:\n  api:\n    image: postgrest/postgrest:v12\n",
);

fn rows(files: &[(&str, &str)], rule: &str, object: &str) -> Vec<ArchViolation> {
    let files: Vec<(String, String)> = files
        .iter()
        .map(|(path, text)| ((*path).to_string(), (*text).to_string()))
        .collect();
    let mut found = SupabaseRlsChecker.check(&RepoView {
        spec: "acme/app",
        files: &files,
        highlight_budget: crate::extract::highlight_budget::HighlightBudget::unhurried(),
    });
    found.retain(|v| v.rule_id == rule && v.object.as_deref() == Some(object));
    assert!(found.len() < 2, "one row for a table: {found:#?}");
    found
}

fn word(rows: &[ArchViolation]) -> &'static str {
    match rows {
        [] => "quiet",
        [v] if v.grade == ViolationGrade::Defect => "fault",
        [v] if v.message.contains("calls this correct because") => "held",
        _ => "question",
    }
}

/// The answer about Row Level Security of `public.notes` for one migration.
fn notes(sql: &str) -> &'static str {
    word(&rows(&[(MIGRATION, sql)], RULE_RLS_ENABLED, "public.notes"))
}

fn message(files: &[(&str, &str)], object: &str) -> String {
    let rows = rows(files, RULE_RLS_ENABLED, object);
    rows.first().expect("a row about the table").message.clone()
}

/// A loop over names that are written down switches off exactly those.
#[test]
fn a_block_that_switches_named_tables_off_is_a_question_for_those_only() {
    let off = |names: &str, table: &str| {
        format!(
            "{NOTES}{ON}{POLICY}do $$ declare t text; begin foreach t in array array[{names}] loop \
             execute format('alter table {table} disable row level security', t); end loop; end $$;"
        )
    };
    for (names, table, expected) in [
        ("'notes'", "public.%I", "question"),
        ("'tags', 'notes'", "public.%I", "question"),
        ("'public.notes'", "%s", "question"),
        ("'tags'", "public.%I", "quiet"),
        ("'app.notes'", "%s", "quiet"),
        ("'notes'", "app.%I", "quiet"),
        ("'notes'", "my_app.%I", "quiet"),
    ] {
        assert_eq!(notes(&off(names, table)), expected, "{names} {table}");
    }
}

#[test]
fn a_text_that_only_speaks_of_the_switch_switches_nothing_off() {
    let block =
        |body: &str| format!("{NOTES}{ON}{POLICY}do $$ declare q text; begin {body} end $$;");
    let text = "alter table public.notes disable row level security";
    for body in [
        format!("raise notice '{text}';"),
        format!("perform log('{text}');"),
        "execute 'alter table public.notes enable row level security';".to_string(),
        "execute 'alter table public.tags disable row level security';".to_string(),
    ] {
        assert_eq!(notes(&block(&body)), "quiet", "{body}");
    }
    assert_ne!(notes(&block(&format!("execute '{text}';"))), "quiet");
}

/// The last statement that surely ran decides, in whatever form it is written.
#[test]
fn what_is_switched_on_again_is_on() {
    let maybe_off = "do $$ begin if current_user = 'ci' then alter table public.notes disable row \
                     level security; end if; end $$;\n";
    let block_on = format!("do $$ begin {ON} end $$;\n");
    let loop_on = "do $$ declare r record; begin for r in select tablename from pg_tables where \
                   schemaname = 'public' loop execute format('alter table public.%I enable row \
                   level security', r.tablename); end loop; end $$;\n";
    let start = format!("{NOTES}{ON}{POLICY}");
    assert_eq!(notes(&format!("{start}{maybe_off}")), "question");
    assert_eq!(notes(&format!("{start}{maybe_off}{ON}")), "quiet");
    assert_eq!(notes(&format!("{start}{maybe_off}{block_on}")), "quiet");
    assert_eq!(notes(&format!("{start}{maybe_off}{loop_on}")), "quiet");
    // A plain statement after a block is the one that counts, so nobody has to look at the block.
    assert_eq!(notes(&format!("{NOTES}{POLICY}{block_on}")), "held");
    assert_eq!(notes(&format!("{NOTES}{POLICY}{block_on}{ON}")), "quiet");
}

/// The same for a policy: written by a block it is one for the reviewer, written plainly it is one.
#[test]
fn a_policy_that_is_written_again_plainly_is_a_plain_one() {
    let no_policy = |sql: &str| {
        word(&rows(
            &[(MIGRATION, sql)],
            RULE_RLS_NO_POLICY,
            "public.notes",
        ))
    };
    let block = format!("do $$ begin {POLICY} end $$;\n");
    assert_eq!(no_policy(&format!("{NOTES}{ON}")), "question");
    assert_eq!(no_policy(&format!("{NOTES}{ON}{block}")), "held");
    assert_eq!(no_policy(&format!("{NOTES}{ON}{block}{POLICY}")), "quiet");
    assert_eq!(no_policy(&format!("{NOTES}{ON}{POLICY}{block}")), "quiet");
    // Another one that a block wrote stays the block's.
    let other = POLICY.replace(" p ", " q ");
    let dropped = format!("{NOTES}{ON}{block}{other}drop policy q on public.notes;");
    assert_eq!(no_policy(&dropped), "held");
}

#[test]
fn a_statement_that_is_undone_or_means_another_schema_does_not_count() {
    assert_eq!(notes(&format!("{NOTES}begin; {ON} commit;")), "quiet");
    assert_eq!(notes(&format!("{NOTES}begin; {ON} rollback;")), "fault");
    let on = "alter table notes enable row level security;";
    assert_eq!(notes(&format!("{NOTES}{on}")), "quiet");
    for elsewhere in [
        "set search_path = app;",
        "select set_config('search_path', 'app', false);",
    ] {
        assert_eq!(
            notes(&format!("{NOTES}{elsewhere}{on}")),
            "fault",
            "{elsewhere}"
        );
        assert_eq!(
            notes(&format!("{NOTES}{elsewhere}{ON}")),
            "quiet",
            "{elsewhere}"
        );
    }
    let back = "select set_config('search_path', 'public', false);";
    assert_eq!(notes(&format!("{NOTES}{back}{on}")), "quiet");
}

#[test]
fn a_table_that_goes_with_its_schema_is_gone_and_one_with_a_new_name_is_not() {
    let config = (
        "supabase/config.toml",
        "[api]\nschemas = [\"public\", \"app\"]\n",
    );
    let made =
        "create schema app; create table app.notes (id int); grant all on app.notes to anon;";
    let app = |sql: &str| {
        word(&rows(
            &[(MIGRATION, sql), config],
            RULE_RLS_ENABLED,
            "app.notes",
        ))
    };
    assert_eq!(app(made), "fault");
    assert_eq!(app(&format!("{made} drop schema app cascade;")), "quiet");
    assert_eq!(
        app(&format!("{made} drop schema if exists old, app cascade;")),
        "quiet"
    );
    assert_eq!(app(&format!("{made} drop schema old cascade;")), "fault");
    // No file makes the table, so nobody can see whether it is on.
    let renamed = "alter table public.old rename to notes;";
    assert_eq!(notes(renamed), "question");
    assert_eq!(notes(&format!("{renamed}{ON}{POLICY}")), "quiet");
}

/// Two tables whose statements share a line or a file: each row speaks of its own.
#[test]
fn a_row_does_not_name_the_statement_of_another_table() {
    let line = "create table public.tags (id int); alter table public.tags disable row level \
                security; create table public.notes (id int);";
    let files = [(MIGRATION, line)];
    let notes = message(&files, "public.notes");
    assert!(notes.contains("has no Row Level Security"), "{notes}");
    assert!(!notes.contains("explicitly disabled"), "{notes}");
    let tags = message(&files, "public.tags");
    assert!(tags.contains("explicitly disabled"), "{tags}");

    // Outside a Supabase project a block may switch both on again: the row stands at the statement
    // that switched this one off.
    let sql = "create table public.tags (id int);\ncreate table public.notes (id int);\n\
               create table app.notes (id int);\n\
               alter table public.notes disable row level security;\n\
               alter table public.tags disable row level security;\n\
               alter table app.notes disable row level security;\n\
               do $$ begin alter table public.notes enable row level security; end $$;";
    let files = [("db/migrations/1.sql", sql), COMPOSE];
    let row = &rows(&files, RULE_RLS_ENABLED, "public.notes")[0];
    assert_eq!((word(std::slice::from_ref(row)), row.line), ("held", 4));
}

/// A function that has the words for the switch in its text is no event trigger.
#[test]
fn only_an_event_trigger_is_named_as_one() {
    let named = "The block or event trigger at";
    let with = |made: &str| message(&[(MIGRATION, &format!("{made}\n{NOTES}"))], "public.notes");
    let body =
        "language plpgsql as $$ begin execute 'alter table x enable row level security'; end $$;";
    let trigger = with(&format!("create function f() returns event_trigger {body}"));
    assert!(trigger.contains(named), "{trigger}");
    for made in [
        format!("create function f() returns void {body}"),
        "create function f() returns event_trigger language plpgsql as $$ begin null; end $$;"
            .to_string(),
    ] {
        let message = with(&made);
        assert!(!message.contains(named), "{message}");
    }
}

/// A file beside the migrations may have switched it on. A migration that switches it off after
/// that leaves no such doubt.
#[test]
fn a_later_disable_settles_what_was_in_doubt() {
    let off = "alter table public.notes disable row level security;";
    let answer = |last: &str| {
        let files = [
            ("db/0_init.sql", NOTES),
            ("db/a_on.sql", ON),
            (last, off),
            COMPOSE,
        ];
        word(&rows(&files, RULE_RLS_ENABLED, "public.notes"))
    };
    assert_eq!(answer("db/migrations/1_off.sql"), "fault");
}

/// In a plain project a role of its own leaves open who may change a table that visitors only read.
#[test]
fn a_role_in_a_plain_project_keeps_the_fault() {
    let read_only = format!(
        "{NOTES}alter table public.notes disable row level security;\n\
         revoke insert, update, delete on public.notes from anon, authenticated;\n"
    );
    let answer = |more: &str| {
        let sql = format!("{read_only}{more}");
        let files = [("db/migrations/1.sql", sql.as_str()), COMPOSE];
        word(&rows(&files, RULE_RLS_ENABLED, "public.notes"))
    };
    assert_eq!(answer(""), "question");
    assert_eq!(answer("create role web;"), "fault");
}

/// Two rules on one table: the row of the graver one stays, and it is one row.
#[test]
fn a_table_has_one_row_when_both_ways_to_judge_it_speak() {
    // Off in the project, and off again in a file outside of it.
    let off = "alter table public.notes disable row level security;";
    let sql = format!("{NOTES}grant all on public.notes to anon;{off}");
    for more in ["db/migrations/1.sql", "scripts/fix.sql"] {
        let files = [(MIGRATION, sql.as_str()), (more, sql.as_str())];
        assert_eq!(
            rows(&files, RULE_RLS_ENABLED, "public.notes").len(),
            1,
            "{more}"
        );
    }
}

/// A table that no file makes: what the files say about its rights counts from there on.
#[test]
fn a_table_that_no_file_makes_starts_with_the_rights_of_its_schema() {
    let config = (
        "supabase/config.toml",
        "[api]\nschemas = [\"public\", \"app\"]\n",
    );
    let app = |sql: &str| {
        let sql =
            format!("alter default privileges in schema app grant all on tables to anon;{sql}");
        rows(&[(MIGRATION, &sql), config], RULE_RLS_ENABLED, "app.notes")
    };
    for sql in [
        "alter table app.notes disable row level security;",
        "alter table app.old rename to notes; alter table app.notes disable row level security;",
        "create policy p on app.notes for select using (true); \
         alter table app.notes disable row level security;",
    ] {
        let rows = app(sql);
        assert_eq!(word(&rows), "fault", "{sql}");
        assert!(
            rows[0]
                .message
                .contains("The API roles can reach the table"),
            "{}",
            rows[0].message
        );
    }
    let policy = app("create policy p on app.notes for select using (true); \
                      alter table app.notes disable row level security;");
    assert!(
        policy[0].message.contains("explicitly disabled at"),
        "{}",
        policy[0].message
    );
}
