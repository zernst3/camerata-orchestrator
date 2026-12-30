//! Repositories with SQL files of more than one database.

use super::*;

/// One folder of migrations at the root and other files beside it.
fn found(more: &[(&str, &str)], code: &str) -> Comparison {
    let made = "create table orders (id int, note text);";
    let dropped = "alter table orders drop column note;";
    compared_with(&[made, dropped], code, more)
}

/// Another database still has the column. Nothing says which one the query asks, so that is no
/// certain fault and no silence.
#[test]
fn a_name_that_one_database_lost_and_another_has() {
    let other = [(
        "packages/box/migrations/0001_first.sql",
        "create table orders (id int, note text);",
    )];
    let found = found(&other, "supabase.from('orders').select('id, note');");
    assert_eq!(found.not_compared.len() + found.differences.len(), 1);
    assert!(found.differences.is_empty(), "{:?}", differences(&found));
}

#[test]
fn a_loose_file_belongs_to_the_folder_beside_it() {
    let loose = [("supabase/seed.sql", "insert into orders (id) values (1);")];
    let found = found(&loose, "supabase.from('orders').select('id, note');");
    assert_eq!(differences(&found), ["column orders.note (removed)"]);
}

#[test]
fn a_name_that_both_have_is_there() {
    let other = [(
        "packages/box/migrations/0001_first.sql",
        "create table orders (id int, note text);",
    )];
    let found = found(&other, "supabase.from('orders').select('id');");
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
}
