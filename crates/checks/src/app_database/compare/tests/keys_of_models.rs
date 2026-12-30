//! An upsert on the key or on a shared unique rule of a model, in an app without migrations.

use super::*;

const DRIZZLE: &str = "import { pgTable, text, integer, primaryKey, unique, uniqueIndex } from 'drizzle-orm/pg-core';
export const pays = pgTable('pays', {
  payId: text('pay_id').primaryKey(), mail: text('mail').unique(), a: integer('a'), b: integer('b'),
}, (t) => [unique().on(t.a, t.b)]);
export const seats = pgTable('seats', {
  shopId: integer('shop_id'), no: integer('no'), x: integer('x'), y: integer('y'),
}, (t) => [primaryKey({ columns: [t.shopId, t.no] }), uniqueIndex('u').on(t.x, t.y).where(sql`x > 0`)]);";
const PRISMA: &str = "datasource db {
  provider = \"postgresql\"
  url = env(\"DATABASE_URL\")
}
model pays {
  payId String @id @map(\"pay_id\")
  mail String? @unique
  a Int?
  b Int?
  @@unique([a, b])
}
model seats {
  shopId Int @map(\"shop_id\")
  no Int
  x Int?
  y Int?
  @@id([shopId, no])
}
";

fn open(model: (&str, &str), table: &str, on: &str) -> usize {
    let key = if table == "pays" {
        "pay_id: 1"
    } else {
        "shop_id: 1, no: 1"
    };
    let more = on.split(',').filter(|name| !key.contains(name));
    let row: String = more.map(|name| format!(", {name}: 1")).collect();
    let code = format!(
        "import {{ createClient }} from '@supabase/supabase-js';
const db = createClient(process.env.SUPABASE_URL, k);
db.from('{table}').upsert({{ {key}{row} }}, {{ onConflict: '{on}' }});"
    );
    let files = [model, ("src/a.ts", code.as_str())];
    let files = files.map(|(path, text)| (path.to_string(), text.to_string()));
    let found = compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]));
    assert_eq!(found.differences, [], "{table} {on}");
    found.not_compared.len()
}

#[test]
fn the_rules_of_the_model_are_the_ones_of_the_table() {
    for model in [("src/schema.ts", DRIZZLE), ("prisma/schema.prisma", PRISMA)] {
        for (table, on) in [
            ("pays", "pay_id"),
            ("pays", "mail"),
            ("pays", "a,b"),
            ("seats", "shop_id,no"),
        ] {
            assert_eq!(open(model, table, on), 0, "{} {table} {on}", model.0);
        }
        // One column of two, and a rule that holds for some rows only.
        for (table, on) in [("pays", "a"), ("seats", "shop_id"), ("seats", "x,y")] {
            assert_eq!(open(model, table, on), 1, "{} {table} {on}", model.0);
        }
    }
}
