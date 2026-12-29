//! Models that the migrations of the repository don't make in full, and copies of a model.

use super::*;

const PG: &str = "import { Pool } from 'pg';\nconst pool = new Pool();\n";
const DRIZZLE: &str = "import { pgTable, text } from 'drizzle-orm/pg-core';\n";

fn compared_files(files: &[(&str, &str)]) -> Comparison {
    let files = files.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    let repo = read(&files.collect::<Vec<_>>(), &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

fn open(found: &Comparison) -> Vec<(Option<&str>, usize)> {
    let all = found.not_compared.iter();
    all.map(|n| (n.name.as_deref(), n.more)).collect()
}

fn model() -> String {
    let tables = ["orders", "notes", "teams", "users"];
    let tables =
        tables.map(|t| format!("export const {t} = pgTable('{t}', {{ id: text('id') }});\n"));
    format!("{DRIZZLE}{}", tables.concat())
}

/// Most of the tables were made before the first migration here.
#[test]
fn a_model_without_its_first_migrations_is_one_open_point() {
    let asks = |column: &str| {
        format!("{PG}pool.query('select o.{column} from orders o');\npool.query('select n.id from notes n');")
    };
    let compared = |code: &str| {
        compared_files(&[
            ("drizzle/0007_a.sql", "create table users (id text);"),
            ("src/schema.ts", &model()),
            ("src/a.ts", code),
        ])
    };
    let found = compared(&asks("id"));
    assert!(differences(&found).is_empty());
    assert_eq!(open(&found), [(None, 2)]);
    // A column that the model does not have either is a point of its own.
    let found = compared(&asks("colour"));
    assert_eq!(reason(&found, "orders.colour"), reasons::NOT_IN_MODEL);
    assert_eq!(found.not_compared.len(), 2);
}

/// A tool wrote a second schema beside the first one, with other names.
#[test]
fn a_copy_of_a_schema_that_nothing_loads_claims_nothing() {
    let sql = "create table orders (id text); create table notes (id text); create table teams (id text); create table users (id text);";
    let copy = model().replace(
        "text('id')",
        "text('id'), madeAt: text('made_at').notNull()",
    );
    let files = |user: &'static str, copy: &str| {
        compared_files(&[
            ("drizzle/0000_a.sql", sql),
            ("src/schema.ts", &model()),
            ("src/written-schema.ts", copy),
            ("src/a.ts", user),
        ])
    };
    let found = files("import './schema';", &copy);
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
    let all: Vec<_> = found.not_covered.values().flatten().collect();
    assert!(all
        .iter()
        .any(|n| n.what.contains("copies of a Drizzle schema")));
    // One that a file loads is a model like any other.
    let found = files("import * as s from './written-schema';", &copy);
    assert_eq!(differences(&found).len(), 4);
    // So is one with tables of its own.
    let own = format!("{DRIZZLE}export const a = pgTable('coupons', {{ id: text('id') }});");
    assert_eq!(
        differences(&files("", &own)),
        ["table coupons (never made)"]
    );
}

#[test]
fn a_schema_in_comments_is_none() {
    let old = model().replace("export", "// export");
    let found = compared_files(&[
        ("drizzle/0000_a.sql", "create table orders (id text);"),
        ("src/old.ts", &old),
        (
            "src/a.ts",
            &format!("{PG}pool.query('select n.id from notes n');"),
        ),
    ]);
    assert_eq!(differences(&found), ["table notes (never made)"]);
}

const PRISMA: &str = "datasource db {
  provider = \"postgresql\"
}
model users {
  id String @id
  email String @unique
}
model orders {
  id String @id
  userId String
  user users @relation(fields: [userId], references: [id])
}
";
const MADE: &str = "CREATE TABLE \"users\" (\"id\" TEXT NOT NULL, \"email\" TEXT NOT NULL, CONSTRAINT \"users_pkey\" PRIMARY KEY (\"id\"));
CREATE TABLE \"orders\" (\"id\" TEXT NOT NULL, \"userId\" TEXT NOT NULL, CONSTRAINT \"orders_pkey\" PRIMARY KEY (\"id\"));";
const EMAIL: &str = "CREATE UNIQUE INDEX \"users_email_key\" ON \"users\"(\"email\");";
const KEY: &str = "ALTER TABLE \"orders\" ADD CONSTRAINT \"orders_userId_fkey\" FOREIGN KEY (\"userId\") REFERENCES \"users\"(\"id\");";
const NO_KEY: &str = "ALTER TABLE \"orders\" DROP CONSTRAINT \"orders_userId_fkey\";";

fn with_prisma(steps: &[&str], script: &str) -> Comparison {
    compared_files(&[
        (
            "prisma/migrations/20240102030405_a/migration.sql",
            &steps.join("\n"),
        ),
        ("prisma/schema.prisma", PRISMA),
        ("src/script.ts", script),
    ])
}

/// Prisma has no other way to join two tables than a relation.
#[test]
fn a_key_that_a_migration_removes_may_stay_in_the_model_on_purpose() {
    let found = with_prisma(&[MADE, EMAIL, KEY, NO_KEY], "");
    assert!(differences(&found).is_empty());
    assert_eq!(reason(&found, "orders.userId"), reasons::KEY_REMOVED);
    // One that was never made is a difference, and one that came back is none.
    let found = with_prisma(&[MADE, EMAIL], "");
    assert_eq!(
        differences(&found),
        ["column orders.userId (only the model leads to users)"]
    );
    let found = with_prisma(&[MADE, EMAIL, KEY, NO_KEY, KEY], "");
    assert!(differences(&found).is_empty() && found.not_compared.is_empty());
}

#[test]
fn an_index_that_a_script_makes_is_left_open() {
    let list = "const all = [{ name: \"users_email_key\", unique: true }];\n";
    let makes = "db.query(`create unique index concurrently ${name} on ${table}`);";
    let found = with_prisma(&[MADE, KEY], &format!("{list}{makes}"));
    assert!(differences(&found).is_empty());
    assert!(reason(&found, "users.email").contains("a script makes indexes"));
    // A file that only knows the name, to tell an error by it, makes nothing.
    let found = with_prisma(&[MADE, KEY], list);
    assert_eq!(
        differences(&found),
        ["column users.email (only the model says unique)"]
    );
}
