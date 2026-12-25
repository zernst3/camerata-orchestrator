//! Every statement that the design lists, in the ways people write it.

use super::*;

#[test]
fn a_table_with_its_columns_and_rules() {
    let schema = migrated(&["
-- the orders of a shop
create table if not exists public.orders (
  id uuid primary key default gen_random_uuid(),
  number bigint generated always as identity,
  customer_id uuid not null references public.customers (id) on delete set default,
  total numeric(10, 2) not null default 0 check (total >= 0),
  \"Due On\" date,
  note text unique,
  constraint one_number unique (number),
  foreign key (note) references notes,
  check (total < 1000000)
);
"]);
    assert_eq!(
        columns(&schema, "orders"),
        ["id", "number", "customer_id", "total", "Due On", "note"]
    );
    let orders = table(&schema, "orders");
    assert!(orders.made);
    assert_eq!(orders.not_whole, None);
    let flags: Vec<(bool, bool, bool)> = orders
        .columns
        .iter()
        .map(|c| (c.required, c.default, c.unique))
        .collect();
    assert_eq!(
        flags,
        [
            (true, true, true),
            (false, true, true),
            (true, false, false),
            (true, true, false),
            (false, false, false),
            (false, false, true),
        ]
    );
    let keys: Vec<(Option<&str>, String)> = orders
        .foreign_keys
        .iter()
        .map(|k| (k.name.as_deref(), k.to.to_string()))
        .collect();
    assert_eq!(
        keys,
        [
            (Some("orders_customer_id_fkey"), "customers".to_string()),
            (Some("orders_note_fkey"), "notes".to_string()),
        ]
    );
}

#[test]
fn a_column_says_its_own_line() {
    let schema = migrated(&[
        "create table a (id int);\n\ncreate table orders (\n  id int, -- the note\n  note text\n);",
    ]);
    let orders = table(&schema, "orders");
    let lines: Vec<usize> = orders.columns.iter().map(|c| c.place.line).collect();
    assert_eq!((orders.place.line, orders.place.end_line), (3, 6));
    assert_eq!(lines, [4, 5]);
}

#[test]
fn columns_come_go_and_change_their_name() {
    let schema = migrated(&[
        "create table orders (id int, total int, shipped_at date, old_note text);",
        "alter table orders add column if not exists note text, add due_on date not null;
         alter table only public.orders drop column old_note;
         alter table orders rename column shipped_at to sent_at;
         alter table orders rename total to amount;
         alter table orders alter column due_on set default now(), alter note set not null;",
    ]);
    assert_eq!(
        columns(&schema, "orders"),
        ["id", "note", "due_on", "sent_at", "amount"]
    );
    let gone: Vec<(Option<&str>, Option<&str>, usize)> = schema
        .removed
        .iter()
        .map(|r| (r.column.as_deref(), r.renamed_to.as_deref(), r.place.line))
        .collect();
    assert_eq!(
        gone,
        [
            (Some("old_note"), None, 2),
            (Some("shipped_at"), Some("sent_at"), 3),
            (Some("total"), Some("amount"), 4),
        ]
    );
    let of = |name: &str| {
        let mut all = table(&schema, "orders").columns.iter();
        all.find(|c| c.name == name)
            .expect("the column is there")
            .clone()
    };
    assert!(of("due_on").default && of("note").required);
    assert!(hidden(&schema).is_empty());
}

#[test]
fn a_column_that_comes_back_is_not_removed() {
    let schema = migrated(&[
        "create table orders (id int, note text);",
        "alter table orders drop column note;",
        "alter table orders add column note jsonb;",
    ]);
    assert_eq!(columns(&schema, "orders"), ["id", "note"]);
    assert!(schema.removed.is_empty());
}

#[test]
fn tables_and_views_get_another_name_or_schema_and_go() {
    let schema = migrated(&[
        "create table orders (id int); create table lines (id int); create table old (id int);
         create view open_orders as select id from orders;
         create materialized view totals as select 1 as total;",
        "alter table orders rename to sales; alter table lines set schema shop;
         drop table if exists old cascade; alter view open_orders rename to open_sales;
         drop materialized view totals;",
    ]);
    assert_eq!(tables_of(&schema), ["sales", "shop.lines"]);
    let views: Vec<String> = schema.views.iter().map(|v| v.name.to_string()).collect();
    assert_eq!(views, ["open_sales"]);
    let gone: Vec<(String, Option<&str>)> = schema
        .removed
        .iter()
        .map(|r| (r.of.to_string(), r.renamed_to.as_deref()))
        .collect();
    assert_eq!(
        gone,
        [
            ("orders".to_string(), Some("sales")),
            ("lines".to_string(), Some("shop.lines")),
            ("old".to_string(), None),
            ("open_orders".to_string(), Some("open_sales")),
            ("totals".to_string(), None),
        ]
    );
}

#[test]
fn a_schema_goes_with_what_is_in_it() {
    let schema = migrated(&[
        "create schema shop; create table shop.orders (id int); create table notes (id int);",
        "drop schema shop cascade;",
    ]);
    assert_eq!(tables_of(&schema), ["notes"]);
}

#[test]
fn functions_with_every_kind_of_argument() {
    let schema = migrated(&["
create or replace function close_order(order_id uuid, note text default null) returns void
  language sql as $$ select 1 $$;
create function total(in a int, out sum int, variadic more int[]) language sql as $$ select 1 $$;
create function raw(jsonb) returns void language sql as $$ select 1 $$;
create function two(int, text) returns void language sql as $$ select 1 $$;
create function at(moment timestamp with time zone, timestamp without time zone, double precision = 1)
  returns void language sql as $$ select 1 $$;
create procedure tidy() language sql as $$ select 1 $$;
"]);
    assert_eq!(
        functions(&schema),
        [
            "close_order(order_id, note?)",
            "total(a, more?)",
            "raw(-) any",
            "two(-, -)",
            "at(moment, -, -?)",
            "tidy()",
        ]
    );
}

#[test]
fn an_overload_stands_beside_and_the_same_types_replace() {
    let make = |arguments: &str| {
        format!("create or replace function pay({arguments}) returns void language sql as $$ select 1 $$;")
    };
    let schema = migrated(&[
        &make("order_id uuid"),
        &make("order_id uuid, amount int"),
        "drop function pay(uuid);",
        &make("order_id uuid, amount integer default 3"),
    ]);
    assert_eq!(functions(&schema), ["pay(order_id, amount?)"]);
    let schema = migrated(&[&make("a int"), "drop function if exists pay;"]);
    assert!(functions(&schema).is_empty());
    assert_eq!(schema.removed.len(), 1);
}

#[test]
fn a_name_without_a_schema_stands_in_the_one_of_the_path() {
    let schema = migrated(&[
        "set search_path to shop, public; create table orders (id int);",
        "create table notes (id int);",
        "select pg_catalog.set_config('search_path', '', false); create table public.tags (id int);",
    ]);
    assert_eq!(tables_of(&schema), ["notes", "tags", "shop.orders"]);
}

#[test]
fn statements_about_rows_rights_and_rules_hide_nothing() {
    let schema = migrated(&["
create table orders (id int);
insert into orders values (1); grant select on orders to anon;
alter table orders enable row level security;
create policy p on orders for select using (true);
create index on orders (id); create unique index one on orders (id);
create trigger t before update on orders for each row execute function touch();
create type state as enum ('open'); alter type state add value 'closed';
comment on table orders is 'x'; alter publication supabase_realtime add table orders;
alter table orders add constraint c check (id > 0), drop constraint d, owner to postgres;
alter default privileges in schema public grant select on tables to anon;
create temp table work (id int); set statement_timeout = 0; notify pgrst, 'reload schema';
"]);
    assert!(hidden(&schema).is_empty(), "{:?}", schema.not_read);
    assert_eq!(tables_of(&schema), ["orders"]);
}

#[test]
fn a_table_of_a_query_or_with_parents_is_not_whole() {
    let schema = migrated(&["
create table a as select 1 as x;
create table b (id int, like a including all);
create table c (id int) inherits (b);
create table d partition of b for values in (1);
"]);
    for name in ["a", "b", "c", "d"] {
        assert!(table(&schema, name).not_whole.is_some(), "{name}");
    }
}

#[test]
fn one_overload_gets_another_name_and_the_others_stay() {
    let make = "create function pay(id uuid) returns void language sql as $$ select 1 $$;
        create function pay(no text) returns void language sql as $$ select 1 $$;";
    let after = |change: &str| migrated(&[make, change]);
    let schema = after("alter function pay(text) rename to pay_by_no;");
    assert_eq!(functions(&schema), ["pay(id)", "pay_by_no(no)"]);
    assert!(schema.removed.is_empty(), "one is still there");
    let schema = after("alter function pay(p_no text) set schema shop;");
    assert_eq!(functions(&schema), ["pay(id)", "shop.pay(no)"]);
    let schema =
        after("alter function pay(text) rename to a; alter routine pay(uuid) rename to b;");
    assert_eq!(functions(&schema), ["a(no)", "b(id)"]);
    assert_eq!(schema.removed.len(), 1);
    // Types that fit none of them leave open which one it is.
    let schema = after("alter function pay(shop.number) rename to a;");
    assert_eq!(functions(&schema), ["pay(id)", "pay(no)", "a(id)", "a(no)"]);
    assert!(schema.removed.is_empty());
    let schema = migrated(&["alter function made_by_hand(int) rename to pay;"]);
    assert_eq!(
        hidden(&schema),
        [&Hides::Functions(vec!["pay".to_string()])]
    );
    assert!(schema.tables.is_empty());
}

#[test]
fn exclude_is_a_rule_and_a_name() {
    let schema = migrated(&[
        "create table rooms (id int, exclude boolean, exclude using gist (id with =),
           constraint one exclude (id with =));",
        "create table filters (id int);
         alter table filters add exclude boolean not null, add exclude using gist (id with =);",
    ]);
    assert_eq!(columns(&schema, "rooms"), ["id", "exclude"]);
    assert_eq!(columns(&schema, "filters"), ["id", "exclude"]);
    assert!(table(&schema, "rooms").not_whole.is_none());
}

#[test]
fn a_foreign_key_gets_another_name_and_goes() {
    let make =
        "create table a (id int primary key); create table b (id int, a_id int references a (id));";
    let names = |change: &str| -> Vec<String> {
        let schema = migrated(&[make, change]);
        let keys = table(&schema, "b").foreign_keys.iter();
        keys.filter_map(|k| k.name.clone()).collect()
    };
    assert_eq!(
        names("alter table b rename constraint b_a_id_fkey to mine;"),
        ["mine"]
    );
    assert!(names("alter table b drop constraint if exists b_a_id_fkey;").is_empty());
    let both = "do $$ begin alter table b rename constraint b_a_id_fkey to mine; end $$;";
    assert_eq!(names(both), ["b_a_id_fkey", "mine"]);
}
