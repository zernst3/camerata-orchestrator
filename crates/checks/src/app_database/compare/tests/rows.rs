//! Each row of the table in section 5 of the design.

use super::*;

const SHOP: &str = "create table customers (id int, name text);
create table orders (id int, note text, sent_at date, customer_id int references customers (id));
create function close_order(order_id int, note text default null) returns void language sql as $$ select 1 $$;";

#[test]
fn code_that_fits_is_silent() {
    let found = compared(
        &[SHOP],
        "supabase.from('orders').select('id, note, customers(name)').eq('sent_at', x);
         supabase.from('orders').insert({ note });
         supabase.rpc('close_order', { order_id: 1 });
         supabase.rpc('close_order', { order_id: 1, note });",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert_eq!(found.not_compared, []);
    assert_eq!((found.queries, found.compared), (4, 4));
    assert_eq!((found.tables.used, found.tables.made_by_none.len()), (2, 0));
}

#[test]
fn a_column_that_was_renamed_dropped_or_never_there() {
    let found = compared(
        &[
            SHOP,
            "alter table orders rename column sent_at to shipped_at;\nalter table orders drop column note;",
        ],
        "supabase.from('orders').select('id, sent_at, note, colour');",
    );
    assert_eq!(
        differences(&found),
        [
            "column orders.colour (never made)",
            "column orders.note (removed)",
            "column orders.sent_at (renamed to shipped_at)",
        ]
    );
    let at = found.differences[2].schema.as_ref().expect("it says where");
    assert_eq!(
        (at.place.path.as_str(), at.place.line),
        ("supabase/migrations/0002_step.sql", 1)
    );
    assert!(!found.differences[2].not_in_types);
}

#[test]
fn a_column_that_is_written_and_one_of_a_related_table() {
    let found = compared(
        &[SHOP],
        "supabase.from('orders').update({ stage: 1 }).eq('id', 1);
         supabase.from('orders').select('id, buyer:customer_id(name, tier)');",
    );
    assert_eq!(
        differences(&found),
        [
            "column orders.stage (never made)",
            "column customers.tier (never made)"
        ]
    );
}

#[test]
fn a_name_in_another_spelling_says_the_right_one() {
    let found = compared(
        &[SHOP],
        "supabase.from('orders').select('sentAt'); supabase.rpc('closeOrder', {});",
    );
    let spelled: Vec<Option<&str>> = found
        .differences
        .iter()
        .map(|d| d.other_spelling.as_deref())
        .collect();
    assert_eq!(spelled, [Some("sent_at"), Some("close_order")]);
}

/// The function does not get what it needs because the name is spelled in another way: that is one
/// fault. An argument that is left out is never its own other spelling.
#[test]
fn an_argument_in_another_spelling_is_one_difference() {
    let found = compared(
        &[SHOP],
        "supabase.rpc('close_order', { orderId: 1 }); supabase.rpc('close_order', { note });",
    );
    let all = ["close_order.orderId", "close_order.order_id"];
    let named = found.differences.iter().map(|d| match &d.name {
        Some(name) => format!("{}.{name}", d.of),
        None => d.of.to_string(),
    });
    assert_eq!(named.collect::<Vec<_>>(), all);
    let spelled = found
        .differences
        .iter()
        .map(|d| d.other_spelling.as_deref());
    assert_eq!(spelled.collect::<Vec<_>>(), [Some("order_id"), None]);
}

#[test]
fn one_table_that_no_file_makes_and_one_that_was_dropped() {
    let found = compared(
        &[SHOP, "drop table orders;"],
        "supabase.from('orders').select('id'); supabase.from('invoices').select('id');
         supabase.from('customers').select('id');",
    );
    assert_eq!(
        differences(&found),
        ["table orders (removed)", "table invoices (never made)"]
    );
    assert!(found.described);
    assert_eq!(found.tables.made_by_none, [Name::public("invoices")]);
}

#[test]
fn several_tables_that_no_file_makes_silence_themselves_and_no_other_table() {
    let code = "supabase.from('a').select('id'); supabase.from('b').select('id, note');
        supabase.rpc('unknown_one'); supabase.from('orders').select('id, b(id)');
        supabase.from('orders').select('colour');";
    let found = compared(&[SHOP], code);
    assert!(!found.described && !found.second_measure.described);
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    for name in ["a", "b", "unknown_one"] {
        assert_eq!(reason(&found, name), reasons::NOT_DESCRIBED, "{name}");
    }
    assert_eq!(found.compared, 1);
}

#[test]
fn the_second_measure_also_asks_for_a_quarter() {
    let tables = (0..7).map(|n| format!("create table t{n} (id int);"));
    let tables: Vec<String> = tables.collect();
    let asks = (0..7).map(|n| format!("supabase.from('t{n}').select('id');"));
    let asks: String = asks.collect();
    let code = format!("{asks} supabase.from('a').select('id'); supabase.from('b').select('id');");
    let found = compared(&[&tables.concat()], &code);
    assert_eq!((found.tables.used, found.tables.made_by_none.len()), (9, 2));
    assert!(!found.described && found.differences.is_empty());
    assert!(found.second_measure.described);
    assert_eq!(found.second_measure.differences.len(), 2);
    let fewer = code.replace("supabase.from('t6').select('id');", "");
    let found = compared(&[&tables.concat()], &fewer);
    assert_eq!((found.tables.used, found.tables.made_by_none.len()), (8, 2));
    assert!(
        !found.second_measure.described,
        "two of eight are a quarter"
    );
}

#[test]
fn a_function_that_is_missing_or_called_with_other_arguments() {
    let found = compared(
        &[SHOP],
        "supabase.rpc('reopen_order', { order_id: 1 });
         supabase.rpc('close_order', { id: 1 });
         supabase.rpc('close_order', { order_id: 1, why });
         supabase.rpc('close_order', args);",
    );
    assert_eq!(
        differences(&found),
        [
            "function reopen_order (never made)",
            "argument close_order.id (never made)",
            "left out close_order.order_id (needed)",
            "argument close_order.why (never made)",
        ]
    );
    assert_eq!(found.compared, 3);
}

#[test]
fn one_overload_that_fits_is_enough() {
    let more =
        "create function close_order(order_no text) returns void language sql as $$ select 1 $$;
        create function take(jsonb) returns void language sql as $$ select 1 $$;
        create function two(int, text) returns void language sql as $$ select 1 $$;";
    let found = compared(
        &[SHOP, more],
        "supabase.rpc('close_order', { order_no: 'a' }); supabase.rpc('take', { a: 1 });
         supabase.rpc('two', { a: 1 });",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(reason(&found, "two").contains("no name"));
}

#[test]
fn a_function_of_an_extension_or_of_the_platform_is_correct_code() {
    let found = compared(
        &[
            SHOP,
            "create extension pg_trgm; create extension if not exists my_own;",
        ],
        "supabase.rpc('similarity', { a, b }); supabase.rpc('gen_random_uuid');
         supabase.rpc('my_own_thing', {}); supabase.schema('graphql_public').rpc('graphql', {});",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(reason(&found, "similarity").contains("pg_trgm"));
    assert!(reason(&found, "gen_random_uuid").contains("extension"));
    assert!(reason(&found, "graphql_public.graphql").contains("graphql_public"));
}

#[test]
fn a_table_that_a_seed_file_makes_is_correct_code() {
    let seed = "create table if not exists countries (code text, title text);
        insert into countries values ('aq', 'Antarctica');";
    let found = compared_with(
        &[SHOP],
        "supabase.from('countries').select('code, title');",
        &[("supabase/seed.sql", seed)],
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert_eq!(found.compared, 1);
}

#[test]
fn what_may_be_there_is_not_called_missing() {
    let block = "do $$ declare t text; begin for t in select 1 loop
        execute format('alter table %I add column tenant_id uuid', t); end loop; end $$;";
    let found = compared(
        &[SHOP, block],
        "supabase.from('orders').select('tenant_id');",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(reason(&found, "orders.tenant_id").contains("0002_step.sql line 1"));
}

#[test]
fn a_view_with_an_unknown_column_and_a_function_are_not_compared() {
    let more = "create view open_orders as select id, 1 + 1 from orders;
        create function label(open_orders) returns text language sql as $$ select 'a' $$;";
    let found = compared(
        &[SHOP, more],
        "supabase.from('open_orders').select('anything'); supabase.from('orders').select('label');",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(reason(&found, "open_orders.anything").contains("view"));
    assert!(reason(&found, "orders.label").contains("function"));
}

#[test]
fn a_schema_that_no_file_fills_and_a_name_of_another_one() {
    let found = compared(
        &[
            SHOP,
            "create schema shop; create table shop.stock (id int);",
        ],
        "supabase.schema('auth').from('keys').select('id'); supabase.from('stock').select('id');",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(reason(&found, "auth.keys").contains("schema auth"));
    assert!(reason(&found, "stock").contains("shop.stock"));
}

const TYPES: &str = "export type Database = { public: { Tables: { orders: { Row: {
    id: number; note: string; live_only: string } }; live: { Row: { id: number } } };
    Functions: { live_one: { Args: { a: number } } } } };";

#[test]
fn a_name_that_only_the_types_have_is_a_note_and_one_that_nothing_has_a_difference() {
    let found = compared_with(
        &[SHOP],
        "supabase.from('orders').select('id, live_only, colour');
         supabase.from('live').select('id'); supabase.rpc('live_one', { a: 1 });",
        &[("src/database.types.ts", TYPES)],
    );
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    assert!(found.differences[0].not_in_types);
    let notes: Vec<String> = found
        .in_types_only
        .iter()
        .map(|n| format!("{} {}", n.of, n.name.as_deref().unwrap_or("-")))
        .collect();
    assert_eq!(notes, ["orders live_only", "live -", "live_one -"]);
}

#[test]
fn a_repository_without_schema_files_is_not_compared() {
    let app = read(
        &[(
            "src/a.ts".to_string(),
            format!("{CLIENT}supabase.from('orders').select('colour');"),
        )],
        &readers(),
    );
    let server = read(&[("a.sql".to_string(), SHOP.to_string())], &readers());
    let found = compare(&BTreeMap::from([
        ("app".to_string(), app),
        ("server".to_string(), server),
    ]));
    assert_eq!(differences(&found), Vec::<String>::new());
    assert_eq!((found.queries, found.compared), (1, 0));
    assert_eq!(found.not_compared[0].reason, reasons::NO_SCHEMA);
}

#[test]
fn a_model_in_code_may_make_a_name() {
    let models = "export const orders = pgTable('orders', { colourCode: text() });";
    let found = compared_with(
        &[SHOP],
        "supabase.from('orders').select('colour_code');",
        &[("src/schema.ts", models)],
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    assert!(reason(&found, "orders.colour_code").contains("Drizzle"));
}

#[test]
fn a_part_of_a_schema_that_hides_nothing_changes_nothing() {
    let mut repo = read(
        &[
            ("a.sql".to_string(), SHOP.to_string()),
            (
                "src/a.ts".to_string(),
                format!("{CLIENT}supabase.from('orders').select('colour');"),
            ),
        ],
        &readers(),
    );
    let place = repo.queries[0].place.clone();
    repo.schemas[0].not_read.push(NotRead {
        more: 0,
        place,
        reason: "a line".to_string(),
        hides: Hides::Nothing,
    });
    let found = compare(&BTreeMap::from([("shop".to_string(), repo)]));
    assert_eq!(found.differences.len(), 1);
}

#[test]
fn what_the_files_take_away_is_a_difference_whatever_the_measure_says() {
    let code = "supabase.from('a').select('id'); supabase.from('b').select('id');
        supabase.from('orders').select('sent_at, note');";
    let found = compared(
        &[
            SHOP,
            "alter table orders rename sent_at to shipped_at; alter table orders drop note;",
        ],
        code,
    );
    assert!(!found.described);
    assert_eq!(
        differences(&found),
        [
            "column orders.note (removed)",
            "column orders.sent_at (renamed to shipped_at)"
        ]
    );
    assert_eq!(reason(&found, "a"), reasons::NOT_DESCRIBED);
    assert_eq!((found.queries, found.compared), (3, 1));
}

#[test]
fn a_name_that_may_be_gone_is_not_compared_in_full() {
    let block = "do $$ begin alter table orders drop column note; drop table customers;
        drop function close_order(int, text); end $$;";
    let found = compared(
        &[SHOP, block],
        "supabase.from('orders').select('id, note'); supabase.from('customers').select('name');
         supabase.rpc('close_order', { order_id: 1 }); supabase.from('orders').select('id');",
    );
    assert_eq!(differences(&found), Vec::<String>::new());
    for name in ["orders.note", "customers", "close_order"] {
        let why = reason(&found, name);
        assert!(
            why.contains("may be gone") && why.contains("0002_step.sql line 1"),
            "{why}"
        );
    }
    assert_eq!((found.queries, found.compared), (4, 1));
}

#[test]
fn a_related_table_that_the_files_took_away_or_never_made_is_missing() {
    let found = compared(
        &[SHOP, "drop table customers;"],
        "supabase.from('orders').select('id, customers(name)');
         supabase.from('orders').select('id, buyer(name)');",
    );
    assert_eq!(
        differences(&found),
        ["table customers (removed)", "table buyer (never made)"]
    );
    // It may be a key where something about keys is not read, and where a column has the name.
    for more in [
        "do $$ begin execute 'alter table orders add constraint buyer ' || rest; end $$;",
        "alter table orders add column buyer int;",
    ] {
        let found = compared(
            &[SHOP, more],
            "supabase.from('orders').select('id, buyer(name)');",
        );
        assert!(differences(&found).is_empty(), "{more}: {found:?}");
        assert_eq!(found.not_compared.len(), 1, "{more}: {found:?}");
    }
    // Two keys with one name, and a name that a table and a key have.
    let twice = "create table people (id int); create table lines (id int,
        who int references customers (id), constraint k foreign key (who) references people (id));
        create table notes (id int, people int references customers (id));";
    let found = compared(
        &[SHOP, twice],
        "supabase.from('lines').select('who(colour)');
         supabase.from('notes').select('people(colour)'); supabase.from('lines').select('k(colour)');",
    );
    assert_eq!(differences(&found), ["column people.colour (never made)"]);
    assert_eq!(reason(&found, "lines.who"), reasons::TWO_WAYS);
    assert_eq!(reason(&found, "notes.people"), reasons::TWO_WAYS);
}

#[test]
fn a_query_for_all_columns_is_compared_in_full_for_its_table() {
    let found = compared(
        &[SHOP],
        "supabase.from('orders').select('*').eq('colour', 1); supabase.from('orders').select();
         supabase.from('orders').select('id');",
    );
    assert_eq!(differences(&found), ["column orders.colour (never made)"]);
    assert_eq!(found.not_compared, []);
    assert_eq!(
        (found.queries, found.compared, found.all_columns),
        (3, 3, 2)
    );
}

#[test]
fn an_argument_that_a_condition_gives_may_belong_to_another_overload() {
    let more = "create function two(a int) returns void language sql as $$ select 1 $$;
        create function two(b text) returns void language sql as $$ select 1 $$;";
    let found = compared(
        &[SHOP, more],
        "supabase.rpc('two', c ? { a: 1 } : { b: 2 }); supabase.rpc('two', c ? { a: 1 } : { d: 2 });",
    );
    assert_eq!(differences(&found), ["argument two.d (never made)"]);
}

#[test]
fn a_view_is_compared_like_a_table() {
    let view = "create view open_orders as select o.*, count(*) as lines from orders o;";
    let of = |code: &str| compared(&[SHOP, view], code);
    let right = of("supabase.from('open_orders').select('id, lines');");
    assert_eq!(differences(&right), Vec::<String>::new());
    assert!(right.not_compared.is_empty());
    let wrong = of("supabase.from('open_orders').select('id, lines_count');");
    assert_eq!(
        differences(&wrong),
        ["column open_orders.lines_count (never made)"]
    );
    // Which rows it is joined to is not shown by a view, and no write of it is called short.
    let joined = of("supabase.from('open_orders').select('id, orders(id)');");
    assert_eq!(differences(&joined), Vec::<String>::new());
    let written = of("supabase.from('open_orders').insert({ id: 1 });");
    assert_eq!(differences(&written), Vec::<String>::new());
}

#[test]
fn a_view_that_two_files_make_may_have_the_columns_of_either() {
    let made = "create view open_orders as select id from orders;";
    let of = |last: &str| {
        let code = "supabase.from('open_orders').select('id, note');";
        differences(&compared(&[SHOP, made, last], code))
    };
    assert_eq!(of("select 1;"), ["column open_orders.note (never made)"]);
    let again = "create or replace view open_orders as select id, 'a' as note from orders;";
    assert_eq!(of(again), Vec::<String>::new());
    let block = format!("do $$ begin if x then {again} end if; end $$;");
    assert_eq!(of(&block), Vec::<String>::new());
    let renamed = "alter view open_orders rename column id to note;";
    assert_eq!(of(renamed), ["column open_orders.id (never made)"]);
}

#[test]
fn a_view_in_the_place_of_a_table_is_the_view() {
    let made = "create table old_orders (id int, gone int);
        alter table old_orders rename to new_orders;
        create view old_orders as select id from new_orders;";
    let code = "supabase.from('old_orders').select('id, gone');";
    // An old copy beside the migrations still makes the table.
    let copy = [("db/dump.sql", "create table old_orders (id int, gone int);")];
    let found = compared_with(&[made], code, &copy);
    assert_eq!(differences(&found), ["column old_orders.gone (never made)"]);
}

#[test]
fn a_function_that_takes_a_row_is_a_column_of_its_table() {
    let sql = "create table orders (id int primary key); create table lines (id int primary key);
        create function total(orders) returns int language sql as $$ select 1 $$;
        create function state(o public.orders) returns text language sql as $$ select 'a' $$;";
    let found = compared_with(
        &[sql],
        "supabase.from('orders').select('id, total, state');",
        &[],
    );
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 0));
    let other = compared_with(&[sql], "supabase.from('lines').select('id, total');", &[]);
    assert_eq!((other.differences.len(), other.not_compared.len()), (0, 1));
}

#[test]
fn an_argument_that_a_condition_gives_is_compared_and_a_needed_one_stays_open() {
    let sql = "create function shut(day int, note text default null) returns int language sql as $$ select 1 $$;";
    let of = |code: &str| {
        let found = compared_with(&[sql], code, &[]);
        let open = found.not_compared.iter().map(|n| n.reason.clone());
        (differences(&found), open.collect::<Vec<_>>())
    };
    let fine = of("supabase.rpc('shut', { day: 1, ...(note && { note }) });");
    assert_eq!(fine, (vec![], vec![]));
    let wrong = of("supabase.rpc('shut', { day: 1, ...(note && { remark: note }) });");
    assert_eq!(wrong.0, ["argument shut.remark (never made)"]);
    let (none, open) = of("supabase.rpc('shut', { ...(day && { day }) });");
    assert_eq!(none, Vec::<String>::new());
    assert!(
        matches!(&open[..], [why] if why.contains("condition")),
        "{open:?}"
    );
}
