//! SQL that the code writes, against what the migrations make.

use super::*;

const SHOP: &str = "create table orders (id int, note text);";
const PG: &str = "import { Pool } from 'pg';\nconst pool = new Pool();\n";

fn asked(sql: &str) -> Comparison {
    let code = format!("{PG}pool.query(`{sql}`);");
    compared_with(&[SHOP], "", &[("src/q.ts", &code)])
}

#[test]
fn a_column_that_no_file_makes_is_a_difference() {
    let found = asked("select o.colour from orders o where o.id = $1");
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    assert_eq!(found.differences[0].place.path, "src/q.ts");
    let found = asked("insert into orders (colour) values ($1)");
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    assert!(differences(&asked("select o.id from orders o")).is_empty());
}

#[test]
fn a_table_that_no_file_makes_counts_when_the_query_goes_to_the_database() {
    let sql = "select c.id from coupons c";
    assert_eq!(differences(&asked(sql)), ["table coupons (never made)"]);
    let code = format!("export const a = (db) => db.query('{sql}');");
    let found = compared_with(&[SHOP], "", &[("src/q.ts", &code)]);
    assert!(differences(&found).is_empty());
    assert_eq!(reason(&found, "coupons"), reasons::ANOTHER_STORE);
}

#[test]
fn a_table_of_another_schema_may_be_the_one() {
    let made = "create schema shop; create table shop.coupons (id int);";
    let code = format!("{PG}pool.query('select c.id from coupons c');");
    let found = compared_with(&[SHOP, made], "", &[("src/q.ts", &code)]);
    assert!(differences(&found).is_empty());
    assert!(reason(&found, "coupons").contains("in another schema"));
}
