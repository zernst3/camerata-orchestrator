//! Files and clients for another kind of database, or for a second one of the same kind.

use super::*;

const ORDERS: &str =
    "create table orders (id uuid primary key default gen_random_uuid(), total int);";
const OLD: &str =
    "CREATE TABLE `orders` (`id` int NOT NULL AUTO_INCREMENT, `old_code` varchar(20) NOT NULL,
  `legacy` text, PRIMARY KEY (`id`)) ENGINE=InnoDB;
CREATE TABLE `prices` (`id` int NOT NULL) ENGINE=InnoDB;";

/// An old dump beside the migrations has columns of its own for a table of the same name.
#[test]
fn a_dump_of_another_kind_of_database() {
    let with = |code: &str| compared_with(&[ORDERS], code, &[("old/dump.sql", OLD)]);
    let added = with("supabase.from('orders').insert({ total: 1 });");
    assert_eq!((added.differences.len(), added.not_compared.len()), (0, 0));
    let read = with("supabase.from('orders').select('legacy');");
    assert_eq!(differences(&read), ["column orders.legacy (never made)"]);
    let table = with("supabase.from('prices').select('id');");
    assert_eq!((table.differences.len(), table.not_compared.len()), (0, 1));
}

const TYPED: &str = "import { Pool, PoolClient } from 'pg';
const pool = new Pool({ connectionString: process.env.DATABASE_URL });
export const fetchAll = (c: PoolClient, text: string) => c.query(text);
fetchAll(await pool.connect(), 'select zz from orders');";

#[test]
fn a_function_that_gets_the_client_first_and_the_text_second() {
    let found = compared_with(&[ORDERS], "", &[("src/a.ts", TYPED)]);
    assert_eq!(differences(&found), ["column orders.zz (never made)"]);
    let other = TYPED
        .replace("PoolClient, ", "")
        .replace("PoolClient }", "}");
    let other = other.replace(
        "import { Pool",
        "import { PoolClient } from './mine'; import { Pool",
    );
    let found = compared_with(&[ORDERS], "", &[("src/a.ts", &other)]);
    assert!(found.differences.len() <= 1);
}

/// `cache.db` beside the database of the settings.
#[test]
fn a_second_file_of_sqlite() {
    let made = "create table orders (id text primary key);";
    let code = "import Database from 'better-sqlite3';
const main = new Database(process.env.DATABASE_URL); main.prepare('select id from orders').all();
const db = new Database('cache.db'); db.prepare('select k from cache_items').all();";
    let found = compared_with(&[made], "", &[("src/a.ts", code)]);
    assert_eq!(differences(&found), Vec::<String>::new());
    let own = code.replace("select id", "select zz");
    let found = compared_with(&[made], "", &[("src/a.ts", &own)]);
    assert_eq!(differences(&found), ["column orders.zz (never made)"]);
}

/// The files of a small store on the device have a folder of their own.
#[test]
fn a_table_that_only_the_other_store_has() {
    let lite = "CREATE TABLE `tags` (`id` text PRIMARY KEY NOT NULL, `key` text NOT NULL);
CREATE TABLE `n` (`id` integer PRIMARY KEY AUTOINCREMENT);";
    let store = [("local/migrations/0001_a.sql", lite)];
    let code = "supabase.from('tags').insert({ id });";
    let found = compared_with(&[ORDERS], code, &store);
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(found.not_compared[0]
        .reason
        .contains("another kind of database"));
    // Without other files they are the ones of the app.
    let found = compared_with(&[], code, &store);
    assert_eq!(differences(&found), ["left out tags.key (needed)"]);
}

/// What the migrations are written for is worked out once, and not for each file beside them.
#[test]
fn many_files_beside_many_migrations() {
    let made: Vec<String> = (0..300)
        .map(|n| {
            format!(
                "create table t{n} (id uuid default gen_random_uuid());\n{}",
                "-- a\n".repeat(400)
            )
        })
        .collect();
    let made: Vec<&str> = made.iter().map(String::as_str).collect();
    let names: Vec<String> = (0..400).map(|n| format!("docs/{n}.sql")).collect();
    let old = "CREATE TABLE `a` (`id` int AUTO_INCREMENT);";
    let beside: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), old)).collect();
    let begin = std::time::Instant::now();
    let found = compared_with(&made, "supabase.from('t1').select('id');", &beside);
    assert_eq!(found.compared, 1);
    assert!(begin.elapsed().as_secs() < 20, "{:?}", begin.elapsed());
}
