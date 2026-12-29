//! What the files don't show hides only what depends on it, and no other name.

use super::*;

const ORDERS: &str = "create table orders (id int primary key, note text);";

/// The query for a table that no file makes, after `migration`.
fn missing_after(migration: &str) -> Comparison {
    compared(
        &[ORDERS, migration],
        "supabase.from('refunds').select('id');",
    )
}

#[test]
fn an_extension_with_a_known_list_hides_no_table() {
    for name in ["vector", "http", "citext", "pgjwt", "pg_stat_statements"] {
        let found = missing_after(&format!("create extension if not exists {name};"));
        assert_eq!(
            differences(&found),
            ["table refunds (never made)"],
            "{name}"
        );
    }
    let unknown = missing_after("create extension my_own;");
    assert!(differences(&unknown).is_empty());
    assert!(reason(&unknown, "refunds").contains("extension my_own"));
}

#[test]
fn what_such_an_extension_makes_is_still_known() {
    let code = "supabase.rpc('http_get', { uri: u }); supabase.from('pg_stat_statements').select('calls');";
    let extensions = "create extension http; create extension pg_stat_statements;";
    let found = compared(&[ORDERS, extensions], code);
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
}

#[test]
fn a_block_that_builds_one_function_hides_that_one() {
    let block = "do $$ declare columns text := 'a'; begin
        execute format($f$ create or replace function next_no(kind text) returns setof orders
          language sql as $b$ select %s from orders $b$ $f$, columns); end $$;";
    let found = missing_after(block);
    assert_eq!(differences(&found), ["table refunds (never made)"]);
    let call = compared(&[ORDERS, block], "supabase.rpc('next_no', { other: 1 });");
    assert!(differences(&call).is_empty(), "{:?}", differences(&call));
    let any = "do $$ declare name text := 'refunds'; begin
        execute format('create table %I (id int)', name); end $$;";
    assert!(differences(&missing_after(any)).is_empty());
}
