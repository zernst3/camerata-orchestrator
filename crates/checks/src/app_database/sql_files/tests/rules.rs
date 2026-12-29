//! The rules on columns at the end of the history: unique, required, and in the forms of MySQL and
//! SQLite.

use super::*;

const ORDERS: &str = "create table orders (id int primary key, no int not null, note text);";

/// `no!` for a column that is unique, `no?` for one that is not required.
fn rules(steps: &[&str]) -> Vec<String> {
    let mut all = vec![ORDERS];
    all.extend(steps);
    of(&migrated(&all))
}

fn of(schema: &Schema) -> Vec<String> {
    let said = |c: &camerata_api_types::app_database::Column| {
        let unique = if c.unique { "!" } else { "" };
        let required = match (c.required, c.may_be_required) {
            (true, _) => "",
            (false, true) => "??",
            (false, false) => "?",
        };
        format!("{}{unique}{required}", c.name)
    };
    table(schema, "orders").columns.iter().map(said).collect()
}

#[test]
fn an_index_or_a_rule_makes_a_column_unique() {
    assert_eq!(rules(&[]), ["id!", "no", "note?"]);
    for makes in [
        "create unique index orders_no on orders (no);",
        "create unique index concurrently if not exists on public.orders using btree (no desc);",
        "create unique index a on orders (no) where note is null;",
        "create unique index a on orders (abs(no));",
        "alter table orders add constraint a unique (no);",
        "alter table orders add unique index a (no);",
    ] {
        assert_eq!(rules(&[makes]), ["id!", "no!", "note?"], "{makes}");
    }
    for others in [
        "create index orders_no on orders (no);",
        "create unique index a on orders (no, note);",
        "create unique index a on tags (no);",
        "alter table orders add index a (no);",
    ] {
        assert_eq!(rules(&[others]), ["id!", "no", "note?"], "{others}");
    }
}

#[test]
fn what_drops_the_index_or_the_rule_takes_it_away() {
    let make = "create unique index a on orders (no);";
    for drop in [
        "drop index a;",
        "drop index concurrently if exists public.a cascade;",
        "alter index a rename to b; drop index b;",
        "alter table orders drop index a;",
    ] {
        assert_eq!(rules(&[make, drop]), ["id!", "no", "note?"], "{drop}");
    }
    let unnamed = "alter table orders add unique (no);";
    let drop = "alter table orders drop constraint orders_no_key;";
    assert_eq!(rules(&[unnamed, drop]), ["id!", "no", "note?"]);
    let other = "drop index c;";
    assert_eq!(rules(&[make, other]), ["id!", "no!", "note?"]);
}

#[test]
fn a_rule_goes_along_with_new_names() {
    let make = "create unique index a on orders (no);";
    let column = "alter table orders rename column no to number;";
    assert_eq!(rules(&[make, column]), ["id!", "note?", "number!"]);
    // SQLite makes a changed table again under another name.
    let again = "create table `__new_orders` (`id` integer primary key not null, `no` integer);
        insert into `__new_orders` select id, no from orders; drop table `orders`;
        alter table `__new_orders` rename to `orders`; create unique index `a` on `orders` (`no`);";
    assert_eq!(rules(&[make, again]), ["id!", "no!?"]);
}

#[test]
fn a_table_of_mysql_with_its_indexes() {
    let schema = migrated(&["create table `orders` (
        `id` int not null auto_increment, `key` varchar(20) not null, `no` int null,
        unique index `orders_no_key`(`no`), index `by_key`(`key`), key (`key`), primary key (`id`)
        ) default character set utf8mb4;
        alter table `orders` modify `no` int not null;
        alter table `orders` change `key` `code` varchar(20) null;"]);
    assert_eq!(of(&schema), ["id!", "no!", "code?"]);
}

#[test]
fn what_may_not_have_run_makes_a_column_that_may_be_required() {
    let block = "do $$ begin alter table orders alter column note set not null; end $$;";
    assert_eq!(rules(&[block]), ["id!", "no", "note??"]);
    let set = "alter table orders alter column note set not null;";
    assert_eq!(rules(&[set]), ["id!", "no", "note"]);
    let drop = "alter table orders alter column no drop not null;";
    assert_eq!(rules(&[drop]), ["id!", "no?", "note?"]);
}
