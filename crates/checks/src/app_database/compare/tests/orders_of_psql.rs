//! Lines of `psql` between the statements, and statements of other databases.

use super::*;

const ORDERS: &str = "create table orders (id int);";
const LINES: &str = "supabase.from('lines').select('id, zz');";

/// Newer versions of `pg_dump` write the first of these at the top of every dump.
#[test]
fn the_statement_below_an_order_counts() {
    for order in [
        "\\restrict abc",
        "\\echo 'step 2'",
        "\\set ON_ERROR_STOP on",
    ] {
        let dump = format!("{order}\n\ncreate table lines (id int);\n");
        let found = compared(&[ORDERS, &dump], LINES);
        assert_eq!(
            differences(&found),
            ["column lines.zz (never made)"],
            "{order}"
        );
        let dump = format!("{order}\nalter table orders add column note text;");
        let found = compared(&[ORDERS, &dump], "supabase.from('orders').select('note');");
        assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
    }
}

/// It ran or it did not.
#[test]
fn a_statement_under_a_condition_of_psql_is_open() {
    let dump = "\\if :fresh\ndrop table orders;\n\\endif\n";
    let found = compared(&[ORDERS, dump], "supabase.from('orders').select('id');");
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 1));
}

#[test]
fn what_an_order_brings_from_elsewhere_is_open() {
    let bills = "supabase.from('bills').select('id');";
    for order in [
        "\\i more/bills.sql\n",
        "select format('create table %I (id int)', 'bills') \\gexec\n",
        "rename table orders to bills;",
        "exec sp_rename 'orders', 'bills';",
    ] {
        let found = compared(&[ORDERS, order], bills);
        assert_eq!(
            (found.differences.len(), found.not_compared.len()),
            (0, 1),
            "{order}"
        );
    }
    // A role is no table.
    let role = "select 'create role reader' where not exists (select 1 from pg_roles) \\gexec\n";
    let found = compared(&[ORDERS, role], bills);
    assert_eq!(differences(&found), ["table bills (never made)"]);
}

/// The words of the comments above it say nothing about what the answer makes.
#[test]
fn a_comment_above_a_query_whose_answer_is_run() {
    let roles = "-- Roles, schemas and tables\n\nSELECT 'CREATE ROLE a' \\gexec\nselect 1;\n";
    let found = compared_with(
        &["create table orders (id int);"],
        "supabase.from('orders').select('zz');",
        &[("deploy/roles.sql", roles)],
    );
    assert_eq!(differences(&found), ["column orders.zz (never made)"]);
}
