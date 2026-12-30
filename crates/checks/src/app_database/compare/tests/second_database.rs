//! SQL for another database than the one of the migrations.

use super::*;

const SHOP: &str =
    "create table users (id serial primary key, name text not null, at timestamptz);";

fn with(files: &[(&str, &str)]) -> Comparison {
    let mut all = vec![("db/migrations/1_a.sql", SHOP)];
    all.extend(files);
    let own = all.iter().map(|(p, t)| (p.to_string(), t.to_string()));
    let repo = read(&own.collect::<Vec<_>>(), &readers());
    compare(&BTreeMap::from([("shop".to_string(), repo)]))
}

const DB: (&str, &str) = (
    "src/db.ts",
    "import { Pool } from 'pg';
     export const pool = new Pool({ connectionString: process.env.DATABASE_URL });",
);
const NICK: &str = "column users.nick (never made)";

fn code(text: &str) -> [(&str, &str); 2] {
    [DB, ("src/a.ts", text)]
}

#[test]
fn a_second_address_is_another_database() {
    let crm = "import { Pool } from 'pg';
      const crm = new Pool({ connectionString: process.env.CRM_DATABASE_URL });
      export const a = () => crm.query('select nick from users');
      export const b = () => crm.query('insert into users (id) values (1)');
      export const c = () => crm.query('select id from leads');";
    let found = with(&code(crm));
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
    for name in ["users.nick", "users.name"] {
        assert_eq!(reason(&found, name), reasons::ANOTHER_ADDRESS);
    }
    assert_eq!(reason(&found, "leads"), reasons::ANOTHER_STORE);
    let own = "import { pool } from './db'; pool.query('select nick from users');
      import { Pool } from 'pg'; const crm = new Pool({ connectionString: process.env.CRM_URL });";
    assert_eq!(differences(&with(&code(own))), [NICK]);
}

#[test]
fn an_address_through_a_file_of_settings_counts() {
    let settings = (
        "src/settings.ts",
        "export const settings = { crm: process.env.CRM_DATABASE_URL, db: process.env.DATABASE_URL };",
    );
    let use_it = "import { Pool } from 'pg'; import { settings } from './settings';
      const crm = new Pool({ connectionString: settings.crm });
      crm.query('select nick from users');";
    let found = with(&[DB, settings, ("src/a.ts", use_it)]);
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
    let own = use_it.replace("settings.crm", "settings.db");
    let found = with(&[DB, settings, ("src/a.ts", &own)]);
    assert_eq!(differences(&found), [NICK]);
}

#[test]
fn two_names_for_one_database_are_one() {
    for name in [
        "DIRECT_URL",
        "TEST_DATABASE_URL",
        "POSTGRES_URL_NON_POOLING",
    ] {
        let text = format!(
            "import postgres from 'postgres'; const sql = postgres(process.env.{name}!);
             sql`select nick from users`;"
        );
        assert_eq!(differences(&with(&code(&text))), [NICK], "{name}");
    }
    // One address alone is the one of the files, whatever its name is.
    let only = "import { Pool } from 'pg';
      const crm = new Pool({ connectionString: process.env.SHOP_DATABASE_URL });
      crm.query('select nick from users');";
    assert_eq!(differences(&with(&[("src/a.ts", only)])), [NICK]);
}

#[test]
fn the_tool_for_the_migrations_names_the_address_of_the_files() {
    let two = "import { Pool } from 'pg';
      const crm = new Pool({ connectionString: process.env.CRM_DATABASE_URL });
      const shop = new Pool({ connectionString: process.env.SHOP_DATABASE_URL });";
    let open = format!("{two} shop.query('select nick from users');");
    assert!(differences(&with(&[("src/a.ts", &open)])).is_empty());
    let config = (
        "drizzle.config.ts",
        "export default { dbCredentials: { url: process.env.SHOP_DATABASE_URL } };",
    );
    assert_eq!(differences(&with(&[config, ("src/a.ts", &open)])), [NICK]);
    let other = format!("{two} crm.query('select nick from users');");
    assert!(differences(&with(&[config, ("src/a.ts", &other)])).is_empty());
}

#[test]
fn a_package_for_another_kind_of_database_is_said_as_not_covered() {
    for text in [
        "import mysql from 'mysql2/promise'; const db = mysql.createPool(process.env.LEGACY_URL);
         db.query('select nick from users');",
        "import Database from 'better-sqlite3'; const db = new Database('cache.db');
         db.prepare('select nick from users').all();",
    ] {
        let found = with(&code(text));
        assert!(differences(&found).is_empty(), "{:?}", differences(&found));
        let mut said = found.not_covered.values().flatten();
        let is_said = said.any(|one| one.what.contains("another kind"));
        assert!(is_said, "{:?}", found.not_covered);
    }
}

#[test]
fn a_client_that_is_handed_in_is_the_only_one_there_is() {
    let handed = "export const a = (db) => db.query('select nick from users');";
    assert_eq!(differences(&with(&code(handed))), [NICK]);
    // With a second address, or no client at all, nothing shows which one it is.
    let crm = (
        "src/crm.ts",
        "import { Pool } from 'pg';
         export const crm = new Pool({ connectionString: process.env.CRM_DATABASE_URL });",
    );
    for files in [
        vec![DB, crm, ("src/a.ts", handed)],
        vec![("src/a.ts", handed)],
    ] {
        let found = with(&files);
        assert!(differences(&found).is_empty(), "{:?}", differences(&found));
        assert_eq!(reason(&found, "users.nick"), reasons::ANOTHER_ADDRESS);
    }
}

#[test]
fn only_what_is_called_like_a_client_counts_as_sql_that_no_text_shows() {
    let covered = |text: &str| {
        let found = with(&code(text));
        let places = found.not_covered.values().flatten();
        places.map(|one| one.places).sum::<usize>()
    };
    let other =
        "export const a = (tool, api, input) => { tool.execute(input); api.user.query(input); };";
    assert_eq!(covered(other), 0);
    assert_eq!(
        covered("export const a = (db, text) => db.query(text.sql);"),
        1
    );
}
