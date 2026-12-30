//! Text in SQL files that is no statement, and types that tell what a hand-made table is.

use super::*;

const NOTES: &str = "create table orders (id int);
-- extensions
pg_cron | pg_catalog
pg_net | extensions
auth.users | on_new_user | CREATE TRIGGER on_new_user AFTER INSERT ON auth.users EXECUTE FUNCTION greet()
\\echo '== 2. the columns =='
select 'columns' as check, (select string_agg(a.attname, ', ') from pg_attribute a) as found;
\\echo '== 3. done =='";

#[test]
fn notes_and_orders_of_psql_hide_nothing() {
    let code = "supabase.from('orders').select('id, note'); supabase.from('bills').select('id');";
    let found = compared(&[NOTES], code);
    assert_eq!(found.not_compared, []);
    assert_eq!(
        differences(&found),
        [
            "column orders.note (never made)",
            "table bills (never made)"
        ]
    );
}

/// Something in it may make a table, so a name that is missing stays open.
#[test]
fn a_text_with_a_word_that_makes_something_stays_open() {
    let odd = "create table orders (id int);\nmaybe create table bills (id int);";
    let found = compared(&[odd], "supabase.from('bills').select('id');");
    assert_eq!((found.differences.len(), found.not_compared.len()), (0, 1));
}

fn with_types(tables: &[&str], code: &str) -> Comparison {
    let rows = tables.iter().map(|name| {
        format!("{name}: {{ Row: {{ id: number }}, Insert: {{ id: number }}, Update: {{ id?: number }}, Relationships: [] }},")
    });
    let rows: String = rows.collect();
    let types = format!(
        "export type Database = {{ public: {{ Tables: {{ {rows} }}, Views: {{}}, Functions: {{}} }} }};"
    );
    let code = format!("supabase.from('orders').select('id'); {code}");
    compared_with(
        &["create table orders (id int);"],
        &code,
        &[("src/database.types.ts", &types)],
    )
}

const MISSING: &str = "supabase.from('bills').select('id'); supabase.from('carts').select('id');";

/// Two tables that no file makes say that somebody changes the database by hand. The types of the
/// live database would list them.
#[test]
fn tables_that_the_live_types_lack_too() {
    let found = with_types(&["orders"], MISSING);
    assert_eq!(
        differences(&found),
        ["table bills (never made)", "table carts (never made)"]
    );
}

/// These types are older than the files, so they may lack what was made by hand since.
#[test]
fn old_types_decide_nothing() {
    let found = with_types(&["customers"], MISSING);
    assert_eq!(differences(&found), Vec::<String>::new());
    // Both are one cause, and it names both.
    let names: Vec<_> = found
        .not_compared
        .iter()
        .map(|n| n.name.as_deref())
        .collect();
    assert_eq!(names, [Some("bills, carts")]);
}

#[test]
fn tables_that_only_the_live_types_have_are_no_fault() {
    let found = with_types(&["orders", "bills", "carts"], MISSING);
    assert_eq!(differences(&found), Vec::<String>::new());
    assert_eq!(found.in_types_only.len(), 2);
}
