//! What counts as a sign that the files are behind the database, and what does not.

use super::*;

const FILES: &str = "create table shops (id int primary key, owner int);
create table bill (id int);
create table orders (id int primary key, made_on date not null, note text,
  constraint positive check (id > 0), shop_id int references shops (id));
create policy see on orders for select to authenticated
  using (exists (select 1 from shops where shops.id = orders.shop_id and shops.owner = 1));
create view named as select o.id, s.owner from orders o join shops s on s.id = o.shop_id;";

/// Types, names of rules, other tables and their columns stand in the same statements.
#[test]
fn a_word_of_a_statement_is_no_column() {
    for name in [
        "date", "text", "key", "check", "policy", "positive", "see", "bill", "owner",
    ] {
        let code = format!("supabase.from('orders').select('id, {name}');");
        let expected = format!("column orders.{name} (never made)");
        assert_eq!(differences(&compared(&[FILES], &code)), [expected]);
    }
}

/// These run only where the column is.
#[test]
fn a_name_in_the_place_of_a_column_is_a_sign() {
    for more in [
        "create index by_colour on orders using btree (colour);",
        "update orders set colour = 'red' where id = 1;",
        "insert into orders (id, colour) values (1, 'red');",
        "comment on column orders.colour is 'the colour';",
        "create policy own on orders using (colour = 'red');",
    ] {
        let found = compared(&[FILES, more], "supabase.from('orders').select('colour');");
        assert_eq!(differences(&found), Vec::<String>::new(), "{more}");
        assert!(reason(&found, "orders").contains("no file makes colour"));
    }
}

/// The first statement is no sign that the column is there now.
#[test]
fn a_column_of_a_table_that_was_made_anew() {
    let anew = "drop table orders; create table orders (id int, body text);";
    let found = compared(&[FILES, anew], "supabase.from('orders').select('note');");
    assert_eq!((found.differences.len(), found.not_compared.len()), (1, 0));
}
