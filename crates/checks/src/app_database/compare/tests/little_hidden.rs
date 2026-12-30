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

#[test]
fn a_block_that_fills_a_variable_makes_no_table() {
    let block = "do $$ declare ids int[]; begin
        select array_agg(o.id) into ids from orders o join refunds r on r.id = o.id; end $$;";
    assert_eq!(
        differences(&missing_after(block)),
        ["table refunds (never made)"]
    );
    let outside = "select id into refunds from orders;";
    assert!(differences(&missing_after(outside)).is_empty());
}

#[test]
fn a_function_that_runs_hides_what_it_makes_and_no_name_it_only_reads() {
    let make = "create function setup() returns void language plpgsql as $$ begin
        create table refunds (id int); perform colour from orders; end $$; select setup();";
    let code = "supabase.from('refunds').select('id'); supabase.from('orders').select('colour');
      supabase.from('customers').select('colour');";
    let customers = "create table customers (id int);";
    let found = compared(&[ORDERS, customers, make], code);
    assert_eq!(
        differences(&found),
        ["column customers.colour (never made)"]
    );
    // The function reads it, so the files are behind the database there.
    assert!(reason(&found, "orders").contains("no file makes colour"));
    assert!(reason(&found, "refunds").contains("runs a function"));
}

#[test]
fn an_old_copy_of_the_migrations_brings_no_column_back() {
    let files = |last: &str, copy: &str| {
        vec![
            (
                "supabase/migrations/1_a.sql".to_string(),
                ORDERS.to_string(),
            ),
            ("supabase/migrations/2_b.sql".to_string(), last.to_string()),
            ("supabase/old/1_a.sql".to_string(), copy.to_string()),
            (
                "src/a.ts".to_string(),
                format!("{CLIENT}supabase.from('orders').select('id, note');"),
            ),
        ]
    };
    let of = |files: Vec<(String, String)>| {
        compare(&BTreeMap::from([(
            "shop".to_string(),
            read(&files, &readers()),
        )]))
    };
    let renamed = "alter table orders rename column note to text;";
    let gone = ["column orders.note (renamed to text)"];
    assert_eq!(differences(&of(files(renamed, ORDERS))), gone);
    // A script that puts it back may have run last.
    let back = of(files(renamed, "alter table orders add column note text;"));
    assert!(differences(&back).is_empty());
    assert!(reason(&back, "orders.note").contains("may be gone"));
    let nothing_taken = of(files("select 1;", ORDERS));
    assert!(nothing_taken.not_compared.is_empty());
    let other_copy = of(files(renamed, "create table notes (id int);"));
    assert_eq!(differences(&other_copy), gone);
}
