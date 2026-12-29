//! What may have run, what never ran and what can't be read.

use super::*;

const ORDERS: &str = "create table orders (id int, note text);";

#[test]
fn the_order_of_the_names_decides_and_not_the_order_of_the_files() {
    let schema = one(&files(&[
        (
            "supabase/migrations/20260102_b.sql",
            "alter table orders drop column note;",
        ),
        ("supabase/migrations/20260101_a.sql", ORDERS),
    ]));
    assert_eq!(columns(&schema, "orders"), ["id"]);
}

#[test]
fn an_order_that_is_not_clear_takes_nothing_away() {
    let schema = one(&files(&[
        ("db/migrations/2_make.sql", ORDERS),
        (
            "db/migrations/10_drop.sql",
            "alter table orders drop column note;",
        ),
    ]));
    assert_eq!(columns(&schema, "orders"), ["id", "note"]);
    assert!(schema.removed.is_empty());
    assert_eq!(may_be_gone(&schema), ["orders.note"]);
}

/// What a statement takes away that may not have run, or not last.
#[test]
fn numbers_without_zeros_in_the_folder_of_the_command_line_tool() {
    let of = |last: &str| {
        one(&files(&[
            (
                "supabase/migrations/1_a.sql",
                "create table a (id int, x int, y int);",
            ),
            (
                "supabase/migrations/2_b.sql",
                "alter table a drop column x; alter table a rename column y to z;",
            ),
            (last, "alter table a add column x int, add column y int;"),
        ]))
    };
    let unclear = of("supabase/migrations/10_c.sql");
    assert!(unclear.removed.is_empty(), "{:?}", unclear.removed);
    assert!(["x", "y", "z"]
        .iter()
        .all(|c| columns(&unclear, "a").contains(&c.to_string())));
    let clear = of("supabase/migrations/3_c.sql");
    assert_eq!(may_be_gone(&clear), Vec::<String>::new());
}

fn may_be_gone(schema: &Schema) -> Vec<String> {
    let all = schema.may_be_gone.iter();
    all.map(|r| match &r.column {
        Some(column) => format!("{}.{column}", r.of),
        None => r.of.to_string(),
    })
    .collect()
}

#[test]
fn what_a_loose_file_or_a_block_takes_away_may_be_gone() {
    let make = "create table orders (id int, note text, old int); create table tags (id int);
        create function f(a int) returns void language sql as $$ select 1 $$;
        create view v as select 1;";
    let schema = one(&files(&[
        ("supabase/migrations/0001_a.sql", make),
        (
            "supabase/migrations/0002_b.sql",
            "do $$ begin alter table orders drop column old; drop table tags; end $$;",
        ),
        (
            "scripts/tidy.sql",
            "alter table orders rename column note to text; drop function f(int); drop view v;
             drop table if exists orders; create table orders (id int);",
        ),
    ]));
    // The script makes `orders` again, and nothing shows whether it ran after the block.
    assert_eq!(may_be_gone(&schema), ["orders.old", "tags", "f", "v"]);
    assert_eq!(tables_of(&schema), ["orders", "tags"]);
}

#[test]
fn what_comes_back_in_a_clear_order_is_there() {
    let schema = migrated(&[
        ORDERS,
        "do $$ begin alter table orders drop column note; end $$;",
        "alter table orders add column if not exists note text;",
    ]);
    assert!(may_be_gone(&schema).is_empty());
}

#[test]
fn two_folders_are_two_databases_and_a_loose_file_adds_to_both() {
    let found = SqlFiles.read(&files(&[
        ("a/migrations/001_a.sql", ORDERS),
        ("b/migrations/001_b.sql", "create table tags (id int);"),
        (
            "scripts/more.sql",
            "create table notes (id int); drop table orders;",
        ),
    ]));
    let tables: Vec<Vec<String>> = found.schemas.iter().map(tables_of).collect();
    assert_eq!(tables, [["notes", "orders"], ["notes", "tags"]]);
    let folders: Vec<&str> = found.schemas.iter().map(|s| s.database.as_str()).collect();
    assert_eq!(folders, ["a/migrations/", "b/migrations/"]);
}

#[test]
fn loose_files_alone_make_one_database() {
    let schema = one(&files(&[
        ("schema.sql", ORDERS),
        ("more.sql", "drop table orders;"),
    ]));
    assert_eq!(tables_of(&schema), ["orders"]);
}

#[test]
fn a_table_of_a_seed_file_is_there() {
    let schema = one(&files(&[
        ("supabase/migrations/0001_a.sql", ORDERS),
        (
            "supabase/seed.sql",
            "create table if not exists countries (code text);",
        ),
    ]));
    assert_eq!(tables_of(&schema), ["countries", "orders"]);
}

#[test]
fn what_undoes_a_migration_never_ran() {
    let schema = one(&files(&[
        ("db/migrations/001_a.up.sql", ORDERS),
        ("db/migrations/001_a.down.sql", "drop table orders;"),
        (
            "db/migrations/002_b.sql",
            "-- migrate:up\ncreate table tags (id int);\n-- migrate:down\ndrop table orders;",
        ),
        (
            "supabase/tests/x.sql",
            "create table only_in_a_test (id int);",
        ),
    ]));
    assert_eq!(tables_of(&schema), ["orders", "tags"]);
    assert!(schema.removed.is_empty());
}

#[test]
fn a_transaction_that_is_rolled_back_changes_nothing() {
    let schema = migrated(&[ORDERS, "begin; drop table orders; rollback;"]);
    assert_eq!(tables_of(&schema), ["orders"]);
}

#[test]
fn a_table_that_no_file_makes_says_so() {
    let schema = migrated(&["alter table profiles add column tier text;"]);
    let profiles = table(&schema, "profiles");
    assert!(!profiles.made);
    assert!(profiles.not_whole.is_some());
}

#[test]
fn a_block_adds_and_takes_nothing_away() {
    let schema = migrated(&[
        ORDERS,
        "do $$ begin
           if not exists (select 1) then alter table orders add column due_on date; end if;
           alter table orders drop column note;
           execute 'create table tags (id int)';
         end $$;",
    ]);
    assert_eq!(columns(&schema, "orders"), ["id", "note", "due_on"]);
    assert_eq!(tables_of(&schema), ["orders", "tags"]);
    assert!(hidden(&schema).is_empty(), "{:?}", schema.not_read);
}

#[test]
fn a_name_that_a_block_builds_may_be_any_name() {
    let schema = migrated(&["do $$ declare t text; begin
        for t in select tablename from pg_tables loop
          execute format('alter table %I add column %I uuid', t, c);
        end loop; end $$;"]);
    assert!(
        hidden(&schema).contains(&&Hides::Everything),
        "{:?}",
        schema.not_read
    );
}

#[test]
fn a_block_that_builds_only_rules_hides_nothing() {
    let schema = migrated(&["do $$ declare t text; begin
        for t in select tablename from pg_tables loop
          execute format('alter table %I enable row level security', t);
          execute format('create policy p on %I for select using (true)', t);
        end loop; end $$;"]);
    assert!(hidden(&schema).is_empty(), "{:?}", schema.not_read);
}

#[test]
fn a_function_that_runs_may_make_columns() {
    let make = "create function add_tenant(t text) returns void language plpgsql as $$ begin
        execute format('alter table %I add column %I uuid', t, c); end $$;";
    let schema = migrated(&[make]);
    assert!(hidden(&schema).is_empty(), "it is not called");
    let schema = migrated(&[make, "select add_tenant('orders');"]);
    assert_eq!(hidden(&schema), [&Hides::Everything]);
}

#[test]
fn a_statement_that_is_not_read_hides_its_own_names() {
    let schema = migrated(&[
        ORDERS,
        "alter table orders frobnicate column due_on;",
        "select 1 as x into copies;",
    ]);
    assert!(hides_name(&schema, "due_on") && hides_name(&schema, "copies"));
    assert!(!hides_name(&schema, "note"));
    assert!(table(&schema, "orders").not_whole.is_some());
}

#[test]
fn a_file_that_can_not_be_parted_takes_nothing_away_and_hides_its_names() {
    let schema = migrated(&[
        ORDERS,
        "drop table orders; create table tags (id int, note text default 'open);",
    ]);
    assert!(tables_of(&schema).contains(&"orders".to_string()));
    assert!(hides_name(&schema, "tags"));
}

#[test]
fn an_extension_hides_its_functions_and_an_unknown_one_more() {
    let known = migrated(&["create extension if not exists \"pg_trgm\" with schema extensions;"]);
    let functions =
        |h: &Hides| matches!(h, Hides::Functions(f) if f.iter().any(|f| f == "similarity"));
    assert!(known.not_read.iter().any(|n| functions(&n.hides)));
    let unknown = migrated(&["create extension my_own;"]);
    assert!(unknown
        .not_read
        .iter()
        .any(|n| n.hides == Hides::TablesAndFunctions));
}

#[test]
fn tables_of_another_database_may_have_any_name() {
    let schema = migrated(&["import foreign schema public from server old into public;"]);
    assert_eq!(hidden(&schema), [&Hides::TablesAndFunctions]);
}

#[test]
fn a_fixed_text_that_a_block_runs_is_read_like_a_file() {
    let block = "do $do$ begin if x then execute $sql$ create schema jobs;
        create table jobs.runs (id int, note text);
        create function jobs.next() returns text language sql as $f$ select 'a' || '%' $f$;
        $sql$; end if; end $do$;";
    let schema = migrated(&["create table orders (id int);", block]);
    let mut hidden = schema.not_read.iter();
    assert!(hidden.all(|n| n.reason.contains("the extension")));
    let runs = schema.tables.iter().find(|t| t.name.name == "runs");
    assert_eq!(runs.map(|t| t.columns.len()), Some(2));
}

#[test]
fn the_files_of_a_store_of_another_kind_are_left_out() {
    let files = [
        ("db/migrations/1_a.sql", "create table orders (id int);"),
        (
            "db/clickhouse/migrations/1_a.sql",
            "create table events (id int);",
        ),
        (
            "db/events/2_b.sql",
            "create table more (id int) engine = MergeTree order by id;",
        ),
    ];
    let files = files.map(|(p, t)| (p.to_string(), t.to_string()));
    let found = SqlFiles.read(&files);
    let names: Vec<String> = found
        .schemas
        .iter()
        .flat_map(|s| &s.tables)
        .map(|t| t.name.to_string())
        .collect();
    assert_eq!(names, ["orders"]);
}
