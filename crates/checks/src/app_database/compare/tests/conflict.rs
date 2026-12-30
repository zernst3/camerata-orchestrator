//! The columns by which a query tells that a row is there already.

use super::*;

const SHOP: &str = "
    create table orders (id uuid primary key, shop_id int, sku text, note text, no int unique);
    create unique index on orders (shop_id, sku);
    create table lines (order_id uuid, no int, note text, primary key (order_id, no));";
const REASON: &str =
    "it needs a unique rule on exactly these columns, and the files that make the table show none";

fn open(migrations: &[&str], code: &str) -> Vec<String> {
    let found = compared_with(migrations, "", &[("src/q.ts", code)]);
    assert!(
        differences(&found).is_empty(),
        "{code}: {:?}",
        differences(&found)
    );
    let all = found.not_compared.into_iter();
    let all = all.map(|one| format!("{}: {}", one.name.unwrap_or_default(), one.reason));
    all.collect()
}

fn upsert(table: &str, columns: &str) -> String {
    format!(
        "import {{ createClient }} from '@supabase/supabase-js';
         const db = createClient(process.env.SUPABASE_URL, key);
         db.from('{table}').upsert({{ {} }}, {{ onConflict: '{columns}' }});",
        match table {
            "orders" => "id: 1, shop_id: 1, sku: 'a', note: 'b', no: 2",
            _ => "order_id: 1, no: 2, note: 'b'",
        }
    )
}

fn insert(table: &str, columns: &str) -> String {
    let names = match table {
        "orders" => "id, shop_id, sku, note",
        _ => "order_id, no, note",
    };
    let values = names.split(',').map(|_| "null").collect::<Vec<_>>();
    format!(
        "import {{ Pool }} from 'pg';\nconst pool = new Pool();
         await pool.query(`insert into {table} ({names}) values ({}) on conflict ({columns}) do nothing`);",
        values.join(", ")
    )
}

#[test]
fn columns_with_a_unique_rule_say_nothing() {
    for (table, columns) in [
        ("orders", "id"),
        ("orders", "no"),
        ("orders", "sku, shop_id"),
        ("lines", "order_id,no"),
    ] {
        for code in [upsert(table, columns), insert(table, columns)] {
            assert!(
                open(&[SHOP], &code).is_empty(),
                "{code}: {:?}",
                open(&[SHOP], &code)
            );
        }
    }
}

#[test]
fn columns_without_one_are_said() {
    for (table, columns) in [("orders", "sku"), ("orders", "note"), ("lines", "order_id")] {
        for code in [upsert(table, columns), insert(table, columns)] {
            assert_eq!(
                open(&[SHOP], &code),
                [format!("{table}({columns}): {REASON}")]
            );
        }
    }
    let gone = [SHOP, "alter table orders drop constraint orders_no_key;"];
    assert_eq!(open(&gone, &upsert("orders", "no")).len(), 1);
}

#[test]
fn a_target_that_the_text_does_not_name_is_left_alone() {
    let code = insert("orders", "sku").replace("(sku)", "(sku) where note is null");
    assert!(open(&[SHOP], &code).is_empty());
    let code = insert("orders", "sku").replace("(sku)", "on constraint orders_no_key");
    assert!(open(&[SHOP], &code).is_empty());
}
