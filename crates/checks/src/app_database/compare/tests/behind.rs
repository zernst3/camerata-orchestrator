//! Tables that somebody changed by hand, so that the files are behind the database.

use super::*;

const SHOP: &str = "create table orders (id serial primary key, total int, customer_id int);
    create table customers (id serial primary key, name text);";
/// Two tables that the app uses and no file makes.
const BY_HAND: &str = "supabase.from('a').select('id'); supabase.from('b').select('id');";
const BEHIND: &str = "the schema files are behind the database for this table";

fn asked(more: &str, code: &str) -> Comparison {
    compared(&[SHOP, more], code)
}

fn points(found: &Comparison) -> Vec<(&str, usize)> {
    let all = found.not_compared.iter();
    let all = all.filter(|one| one.reason.starts_with(BEHIND));
    all.map(|one| (one.name.as_deref().unwrap_or_default(), one.more))
        .collect()
}

#[test]
fn a_column_that_the_sql_files_name_themselves_is_there() {
    for more in [
        "create index by_colour on orders (colour);",
        "create function paint() returns void language sql as $$ update orders set colour = 'red'; $$;",
    ] {
        let code = "supabase.from('orders').select('colour');
          supabase.from('orders').select('id, colour'); supabase.from('orders').select('size');
          supabase.from('customers').select('colour');";
        let found = asked(more, code);
        assert_eq!(differences(&found), ["column customers.colour (never made)"], "{more}");
        assert_eq!(points(&found), [("orders", 1)], "{more}");
    }
    // Only in a comment, and as a name that the statement gives itself.
    for more in [
        "create index by_total on orders (total); -- colour",
        "create view v as select total as colour from orders;",
    ] {
        let found = asked(more, "supabase.from('orders').select('colour');");
        assert_eq!(
            differences(&found),
            ["column orders.colour (never made)"],
            "{more}"
        );
    }
}

#[test]
fn beside_tables_made_by_hand_more_than_one_sign_makes_a_column_open() {
    let two_names = "supabase.from('orders').select('colour, size');";
    let two_places = "supabase.from('orders').select('colour');
      supabase.from('orders').select('id, colour');";
    for (code, more) in [(two_names, 0), (two_places, 1)] {
        let found = asked("", &format!("{BY_HAND}{code}"));
        assert!(differences(&found).is_empty(), "{:?}", differences(&found));
        assert_eq!(points(&found), [("orders", more)]);
        // Where the files do describe the database, each one is certain.
        assert!(!differences(&asked("", code)).is_empty());
    }
    let one = asked(
        "",
        &format!("{BY_HAND}supabase.from('orders').select('colour');"),
    );
    assert_eq!(differences(&one), ["column orders.colour (never made)"]);
}

#[test]
fn a_mistake_on_such_a_table_is_still_certain() {
    let code = "supabase.from('orders').select('colour, size');
      supabase.from('orders').select('customer_id');
      supabase.from('orders').select('custmer_id');";
    let found = asked("", &format!("{BY_HAND}{code}"));
    assert_eq!(
        differences(&found),
        ["column orders.custmer_id (never made)"]
    );
    let gone = "supabase.from('orders').select('colour, size, total');";
    let found = asked(
        "alter table orders drop column total;",
        &format!("{BY_HAND}{gone}"),
    );
    assert_eq!(differences(&found), ["column orders.total (removed)"]);
}
