//! SQL that ran once, on the tables of its time, and what a tool for migrations keeps for itself.

use super::*;

const SHOP: &str = "create table orders (id int, colour text);";
const LATER: &str = "alter table orders drop column colour;";
const PG: &str = "import { Pool } from 'pg';\nconst pool = new Pool();\n";
const ASKS: &str = "pool.query('update orders set colour = null');";

fn not_covered(found: &Comparison) -> Vec<(&str, usize)> {
    let all = found.not_covered.values().flatten();
    all.map(|n| (n.what.as_str(), n.places)).collect()
}

/// A data migration beside the SQL ones, in the same folder or in one of its own.
#[test]
fn a_query_of_an_old_migration_is_not_held_against_the_tables_of_today() {
    let code = format!("{PG}{ASKS}");
    for path in [
        "supabase/migrations/0002_fill.ts",
        "db/migration/20240102030405_fill/migration.ts",
    ] {
        let found = compared_with(&[SHOP, LATER], "", &[(path, &code)]);
        assert!(differences(&found).is_empty(), "{path}");
        assert_eq!(
            not_covered(&found),
            [(reasons::IN_A_MIGRATION, 1)],
            "{path}"
        );
    }
}

#[test]
fn the_same_query_in_the_app_is_a_difference() {
    let code = format!("{PG}{ASKS}");
    // A page about migrations is no migration.
    for path in ["src/fill.ts", "src/app/migrations/page.ts"] {
        let found = compared_with(&[SHOP, LATER], "", &[(path, &code)]);
        assert_eq!(
            differences(&found),
            ["column orders.colour (removed)"],
            "{path}"
        );
    }
}

/// What a migration in code changes counts like the SQL beside it.
#[test]
fn a_migration_in_a_folder_of_its_own_changes_the_tables() {
    let step = |n: u8, sql: &str| {
        (
            format!("db/migrations/2024010{n}030405_a/migration.sql"),
            sql.to_string(),
        )
    };
    let code = "export const up = (tx) => tx.$executeRaw`alter table orders add column size int`;";
    let mut files = vec![step(1, SHOP)];
    files.push((
        "src/a.ts".into(),
        format!("{PG}pool.query('select o.size from orders o');"),
    ));
    let compared = |files: &[(String, String)]| {
        let repo = read(files, &readers());
        compare(&BTreeMap::from([("shop".to_string(), repo)]))
    };
    assert_eq!(
        differences(&compared(&files)),
        ["column orders.size (never made)"]
    );
    files.push((
        "db/migrations/20240102030405_b/migration.ts".into(),
        code.into(),
    ));
    assert!(differences(&compared(&files)).is_empty());
}

#[test]
fn the_list_of_a_tool_is_no_table_of_the_app() {
    let code = format!("{PG}pool.query('select migration_name from _prisma_migrations');");
    let found = compared_with(&[SHOP], "", &[("src/a.ts", &code)]);
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
    assert_eq!(
        not_covered(&found),
        [(
            "queries on the table where a tool keeps the list of the migrations",
            1
        )]
    );
}

#[test]
fn a_table_that_the_code_looks_for_first_need_not_be_there() {
    let asks = "pool.query('insert into scores (id) values (1)');";
    let looks = "pool.query(`select to_regclass('public.scores') is not null as there`);";
    let found = compared_with(&[SHOP], "", &[("src/a.ts", &format!("{PG}{looks}{asks}"))]);
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
    assert_eq!(not_covered(&found), [(reasons::LOOKED_FOR, 1)]);
    // Without a look, or with one at another table, it is a difference.
    let other = looks.replace("scores", "rates");
    for before in ["", &other] {
        let found = compared_with(&[SHOP], "", &[("src/a.ts", &format!("{PG}{before}{asks}"))]);
        assert_eq!(differences(&found), ["table scores (never made)"]);
    }
}

/// Prisma runs a file whole. A comment that speaks of a rollback starts no half there.
#[test]
fn a_comment_about_a_rollback_hides_nothing_of_a_prisma_migration() {
    let made = "create table orders (id int, colour text);
-- ROLLBACK SAFETY: the old values stay in the backup.
alter table orders drop column colour;";
    let asked = |path: &str| {
        let files = [
            (path.to_string(), made.to_string()),
            (
                "src/a.ts".to_string(),
                format!("{PG}pool.query('select o.colour from orders o');"),
            ),
        ];
        compare(&BTreeMap::from([(
            "shop".to_string(),
            read(&files, &readers()),
        )]))
    };
    let found = asked("packages/db/migration/20240102030405_a/migration.sql");
    assert_eq!(differences(&found), ["column orders.colour (removed)"]);
    // Another tool may take a file apart at such a comment.
    let found = asked("packages/db/migrations/0001_a.sql");
    assert!(differences(&found).is_empty() && !found.not_compared.is_empty());
}

/// Tables of another kind of store are told by the files that make them.
#[test]
fn a_query_to_another_kind_of_store_is_said_as_not_covered() {
    let store = (
        "clickhouse/001.sql",
        "create table metrics.runs (id String) engine = MergeTree;",
    );
    let ask = "export const a = (db) => db.query('select r.id from metrics.runs r');";
    let found = compared_with(&[SHOP], "", &[store, ("src/a.ts", ask)]);
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
    assert_eq!(not_covered(&found)[0].1, 1);
    let found = compared_with(&[SHOP], "", &[("src/a.ts", ask)]);
    assert_eq!(found.not_compared.len(), 1);
}

#[test]
fn a_schema_that_no_file_knows_is_one_open_point() {
    let ask = "export const a = (db) => [db.query('select r.id from metrics.runs r'), db.query('select r.id from metrics.steps r')];";
    let found = compared_with(&[SHOP], "", &[("src/a.ts", ask)]);
    let open: Vec<_> = found
        .not_compared
        .iter()
        .map(|n| (n.name.as_deref(), n.more))
        .collect();
    assert_eq!(open, [(Some("metrics.runs"), 1)]);
}

#[test]
fn a_copy_of_the_schema_brings_no_table_back_that_a_migration_dropped() {
    let copy = "create table coupons (id int); alter table coupons enable row level security;";
    let files = [
        ("supabase/migrations/0001_a.sql", copy),
        (
            "supabase/migrations/0002_b.sql",
            "drop table coupons; create table orders (id int);",
        ),
        ("schema.sql", copy),
        (
            "src/a.ts",
            &format!("{CLIENT}supabase.from('coupons').select('id');"),
        ),
    ]
    .map(|(path, text)| (path.to_string(), text.to_string()));
    let repo = read(&files, &readers());
    let found = compare(&BTreeMap::from([("shop".to_string(), repo)]));
    assert_eq!(
        differences(&found),
        ["table coupons (removed)"],
        "{:?}",
        found.not_compared
    );
}
