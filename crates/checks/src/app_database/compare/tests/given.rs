//! What a platform, an extension or a migration in another language makes.

use super::*;

const USERS: &str = "create table if not exists auth.users (id uuid primary key);";

fn asked(files: &[(&str, &str)], code: &str) -> Comparison {
    let own = |(p, t): &(&str, &str)| (p.to_string(), t.to_string());
    let mut files: Vec<(String, String)> = files.iter().map(own).collect();
    files.push(("src/a.ts".to_string(), code.to_string()));
    let repo = read(&files, &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

fn query(text: &str) -> String {
    format!("import {{ Pool }} from 'pg'; const pool = new Pool(); await pool.query(`{text}`);")
}

#[test]
fn a_table_of_the_platform_is_not_what_a_stand_in_for_tests_says() {
    let files = [
        ("db/migrations/1_a.sql", LINES),
        ("scripts/before-tests.sql", USERS),
    ];
    let known = asked(&files, &query("select id, banned_until from auth.users"));
    assert_eq!(differences(&known), Vec::<String>::new());
    assert!(known.not_compared.is_empty(), "{:?}", known.not_compared);
    let other = asked(&files, &query("select id, colour from auth.users"));
    assert_eq!(differences(&other), Vec::<String>::new());
    assert!(reason(&other, "auth.users.colour").contains("platform"));
    let beside = asked(&files, &query("select id from auth.factors"));
    assert!(reason(&beside, "auth.factors").contains("schema auth"));
}

#[test]
fn a_table_that_a_migration_makes_is_the_one_of_the_app() {
    let files = [
        ("db/migrations/1_a.sql", LINES),
        ("db/migrations/2_b.sql", USERS),
    ];
    let found = asked(&files, &query("select id, banned_until from auth.users"));
    assert_eq!(
        differences(&found),
        ["column auth.users.banned_until (never made)"]
    );
}

const LINES: &str = "create table lines (id int primary key, note text);";

/// A migration in TypeScript between two in SQL.
fn with_a_script(script: &str, text: &str) -> Comparison {
    let files = [
        ("db/migrations/1_a.sql", LINES),
        ("db/migrations/2_b.concurrent.ts", script),
        (
            "db/migrations/3_c.sql",
            "alter table lines add column third int;",
        ),
    ];
    asked(&files, &query(text))
}

#[test]
fn a_migration_in_code_between_sql_files_is_read() {
    let script = "export const up = (pgm) => {
        pgm.noTransaction();
        pgm.sql(`alter table lines add column second int`);
      };
      export const down = (pgm) => { pgm.sql(`alter table lines drop column note`); };";
    let right = with_a_script(script, "select id, note, second, third from lines");
    assert_eq!(differences(&right), Vec::<String>::new());
    assert!(right.not_compared.is_empty(), "{:?}", right.not_compared);
    let wrong = with_a_script(script, "select fourth from lines");
    assert_eq!(differences(&wrong), ["column lines.fourth (never made)"]);
    let gone = "export const up = (pgm) => pgm.sql('alter table lines drop column note');";
    let gone = with_a_script(gone, "select note from lines");
    assert_eq!(differences(&gone), ["column lines.note (removed)"]);
}

#[test]
fn a_migration_in_code_that_shows_no_sql_leaves_its_names_open() {
    for script in [
        "export const up = (pgm) => pgm.addColumns('lines', { colour: { type: 'text' } });",
        "export const up = (pgm) => pgm.sql(`alter table lines add column ${kind} colour`);",
        "export const up = (pgm) => { if (x) pgm.sql(`alter table lines add column colour int`); };",
    ] {
        let found = with_a_script(script, "select colour, size from lines");
        assert_eq!(differences(&found), ["column lines.size (never made)"], "{script}");
    }
}

#[test]
fn a_migration_about_a_revert_is_no_half_that_takes_back() {
    let of = |more: &[(&str, &str)]| {
        let mut files = vec![("db/migrations/0001_a.sql", LINES)];
        files.extend(more);
        differences(&asked(&files, &query("select colour from lines")))
    };
    let add = "alter table lines add column colour int;";
    assert_eq!(
        of(&[("db/migrations/0002_lines_revert.sql", add)]),
        Vec::<String>::new()
    );
    let never = ["column lines.colour (never made)"];
    let pair = [
        ("db/migrations/0002_lines.sql", "select 1;"),
        ("db/migrations/0002_lines_revert.sql", add),
    ];
    assert_eq!(of(&pair), never);
    assert_eq!(of(&[("db/migrations/0002_lines.down.sql", add)]), never);
}

#[test]
fn an_extension_in_a_schema_of_its_own_hides_that_one() {
    let of = |extension: &str| {
        let code = "import { createClient } from '@supabase/supabase-js';
            const db = createClient(url, key); db.rpc('count_all');";
        asked(
            &[
                ("db/migrations/1_a.sql", LINES),
                ("db/migrations/2_b.sql", extension),
            ],
            code,
        )
    };
    let own = of("create extension if not exists \"plan_maker\" with schema \"tools\";");
    assert_eq!(differences(&own), ["function count_all (never made)"]);
    let open = of("create extension if not exists \"plan_maker\";");
    assert!(reason(&open, "count_all").contains("plan_maker"));
}

#[test]
fn sql_on_a_table_that_the_code_makes_is_in_the_coverage_line() {
    let files = [("db/migrations/1_a.sql", LINES)];
    let code = "import { Pool } from 'pg'; const pool = new Pool();
        await pool.query(`create table if not exists work (id int)`);
        await pool.query(`select id from work`); await pool.query(`select id from works`);
        export const run = (text) => pool.query(text);
        await pool.query(`select id from ${table}`);";
    let found = asked(&files, code);
    assert_eq!(differences(&found), ["table works (never made)"]);
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
    let said = found.not_covered["shop"].iter();
    let said: Vec<_> = said.map(|n| (n.what.as_str(), n.places)).collect();
    assert_eq!(
        said,
        [
            ("SQL queries that are put together while the app runs", 2),
            ("queries on tables that the code itself makes", 1),
        ]
    );
}

#[test]
fn one_open_question_is_said_once_with_its_places() {
    let files = [("db/migrations/1_a.sql", LINES)];
    let code = "client.query(`select id from other`);
        client.query(`select no from other`);
        client.query(`select id from more`);";
    let found = asked(&files, code);
    let said = found.not_compared.iter();
    let said: Vec<_> = said
        .map(|n| (n.name.clone().unwrap_or_default(), n.more))
        .collect();
    assert_eq!(said, [("other".to_string(), 1), ("more".to_string(), 0)]);
}

#[test]
fn a_piece_that_names_rows_of_another_file_is_in_the_coverage_line() {
    let schema = ("db/migrations/1_a.sql", LINES);
    let whole = ("src/b.ts", "import { sql } from './sql';\nexport const a = (x) => sql`with picked as (select 1) ${x}`;");
    let code = |table: &str| {
        format!("import {{ sql }} from './sql';\nexport const last = () => sql`select id from {table}`;")
    };
    let (picked, other) = (code("picked"), code("chosen"));
    let found = asked(&[schema, whole], &picked);
    assert!(found.not_compared.is_empty(), "{:?}", found.not_compared);
    assert_eq!(found.not_covered["shop"].len(), 1);
    let found = asked(&[schema, whole], &other);
    assert_eq!(found.not_compared.len(), 1);
}

#[test]
fn a_rule_for_an_empty_table_counts_on_a_new_database() {
    let block = |table: &str| {
        format!(
            "create table notes (id int primary key, text text);
             do $$ begin if not exists (select 1 from {table} limit 1) then
               alter table notes alter column text set not null; end if; end $$;"
        )
    };
    let code = "client.from('notes').insert({ id: 1 });";
    let of = |table: &str| {
        let found = compared(&[&block(table)], &code.replace("client", "supabase"));
        (differences(&found), found.not_compared.len())
    };
    assert_eq!(
        of("notes"),
        (vec!["left out notes.text (needed)".to_string()], 0)
    );
    let (none, open) = of("others");
    assert!(none.is_empty() && open == 1, "{none:?} {open}");
}
