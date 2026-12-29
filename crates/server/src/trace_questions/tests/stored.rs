//! A value that goes through a table: what the migrations say about its column counts like code.

use serde_json::{json, Value};

use super::support::*;

const JOB_AT: &str = "src/jobs/empty.ts";
/// Empties a folder named after what an order row holds.
const READS: &str = "export async function emptyFolder(id: string) {
  const { data } = await db.from('orders').select('order_number').eq('id', id).single();
  await storage.empty(`orders/${data.order_number}`);
}
";
const WRITES: &str = "export async function POST(req: Request) {
  const body = await req.json();
  await db.from('orders').insert({ order_number: body.orderNumber });
}
";
const START: &str = "supabase/migrations/1_start.sql";

fn row() -> crate::onboard::Finding {
    let why = "Where the order number in the row comes from is not in this part.";
    open_at(JOB_AT, 3, why)
}

/// The route hands on what the request holds, and the column stands in between.
fn through(quote: &str) -> Value {
    let mut writer = supplier("1-shop/src/orders.ts", 3, "body.orderNumber", "outside");
    writer["between"] = json!([{
        "kind": "column", "path": format!("1-shop/{START}"), "line": 3, "quote": quote,
    }]);
    let by = json!([{ "kind": "table", "name": "orders" }]);
    with(no_fault(&[writer]), "reached_by", by)
}

fn table(column: &str) -> String {
    format!("create table orders (\n  id bigint primary key,\n  {column}\n);\n")
}

async fn traced(migrations: &[(&str, &str)], answer: Value) -> After {
    let mut files = vec![(JOB_AT, READS), ("src/orders.ts", WRITES)];
    files.extend(migrations);
    run(&files, vec![row()], says(&[answer])).await
}

#[tokio::test]
async fn a_column_that_takes_only_a_uuid_settles_a_doubt_about_any_text() {
    let uuid = table("order_number uuid not null");
    let after = traced(&[(START, &uuid)], through("order_number uuid not null")).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    let text = &after.discarded[0].detail;
    assert!(
        text.contains(
            "behind the type or limit of a stored column (supabase/migrations/1_start.sql:3)"
        ),
        "{text}"
    );
}

#[tokio::test]
async fn a_column_that_takes_any_text_settles_nothing() {
    let any = table("order_number text not null -- a uuid");
    let after = traced(&[(START, &any)], through("order_number text not null")).await;
    assert_eq!(after.findings, [row()]);
    assert!(
        after.open().contains("a text column takes anything"),
        "{}",
        after.open()
    );
    // What a comment says about the type is no type.
    let after = traced(
        &[(START, &any)],
        through("order_number text not null -- a uuid"),
    )
    .await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    // The quote has to stand there.
    let after = traced(&[(START, &any)], through("order_number uuid not null")).await;
    assert_eq!(after.findings, [row()]);
    assert!(
        after.open().contains("does not stand there"),
        "{}",
        after.open()
    );
}

#[tokio::test]
async fn a_later_migration_that_loosens_the_column_has_to_be_read() {
    let uuid = table("order_number uuid not null");
    let later = "supabase/migrations/2_free.sql";
    let loosens = "alter table orders\n  alter column order_number type text;\n";
    let after = traced(
        &[(START, &uuid), (later, loosens)],
        through("order_number uuid not null"),
    )
    .await;
    assert_eq!(after.findings, [row()]);
    assert!(
        after
            .open()
            .contains("2_free.sql line 2 changes the table `orders`"),
        "{}",
        after.open()
    );
    // Another column, and another table, are no change of this one.
    let others = "alter table orders alter column note type text;\n\
                  alter table parcels alter column order_number type text;\n";
    let after = traced(
        &[(START, &uuid), (later, others)],
        through("order_number uuid not null"),
    )
    .await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
}

#[tokio::test]
async fn the_column_of_another_table_or_beside_it_is_no_proof() {
    // The same name in another table of the same file.
    let two = "create table orders (\n  order_number text\n);\n\
               create table parcels (\n  order_number uuid not null\n);\n";
    let mut answer = through("order_number uuid not null");
    answer["suppliers"][0]["between"][0]["line"] = json!(5);
    let after = traced(&[(START, two)], answer).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    assert!(
        after.open().contains("names no table it belongs to"),
        "{}",
        after.open()
    );
    // The type of the column above it.
    let beside = table("order_number text not null");
    let quote = "id bigint primary key, order_number text not null";
    let after = traced(&[(START, &beside)], through(quote)).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    assert!(
        after.open().contains("a text column takes anything"),
        "{}",
        after.open()
    );
}
