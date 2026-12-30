//! What an extension of the database makes, and what it can't make.

use super::*;

const ORDERS: &str = "create table orders (id int);";

fn table_lines(extension: &str) -> (Vec<String>, usize) {
    let sql = format!("create extension if not exists {extension};\n{ORDERS}");
    let found = compared(&[&sql], "supabase.from('bills').select('id');");
    (differences(&found), found.not_compared.len())
}

/// These make functions and no table, so a table that no file makes is missing.
#[test]
fn an_extension_of_functions_hides_no_table() {
    for extension in ["pgcrypto", "\"uuid-ossp\"", "pg_trgm", "vector"] {
        let (lines, open) = table_lines(extension);
        assert_eq!(lines, ["table bills (never made)"], "{extension}");
        assert_eq!(open, 0, "{extension}");
    }
}

/// An unknown one may make anything.
#[test]
fn an_unknown_extension_keeps_it_open() {
    let (lines, open) = table_lines("made_up_things");
    assert_eq!((lines.len(), open), (0, 1));
}

/// One in a schema of its own fills only that schema.
#[test]
fn an_extension_in_a_schema_hides_only_that_schema() {
    let (lines, open) = table_lines("made_up_things with schema extensions");
    assert_eq!((lines.len(), open), (1, 0));
}

/// It makes a view beside a table with a secret column, and nothing beside the others.
#[test]
fn a_view_of_decrypted_rows() {
    let sql = "create extension if not exists pgsodium;
create table keys (id int, token text);
security label for pgsodium on column keys.token is 'ENCRYPT WITH KEY ID 1';
create table orders (id int);";
    let asks = |table: &str| {
        let code = format!("supabase.from('{table}').select('id');");
        let found = compared(&[sql], &code);
        (found.differences.len(), found.not_compared.len())
    };
    assert_eq!(asks("decrypted_keys"), (0, 1));
    assert_eq!(asks("bills"), (1, 0));
}
