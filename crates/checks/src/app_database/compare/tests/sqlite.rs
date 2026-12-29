//! A schema for SQLite, where a name without quotes keeps its letters.

use super::*;

const MADE: &str = "CREATE TABLE `lineItems` (
\t`id` text PRIMARY KEY NOT NULL,
\t`orderId` text,
\t`note` text,
\tFOREIGN KEY (`orderId`) REFERENCES `orders`(`id`)
\tFOREIGN KEY (`note`) REFERENCES `notes`(`id`)
);--> statement-breakpoint
CREATE TABLE `orders` (`id` text PRIMARY KEY NOT NULL);--> statement-breakpoint
CREATE TABLE `notes` (`id` text PRIMARY KEY NOT NULL);";

fn asked(later: &str, columns: &str) -> Comparison {
    let model = format!(
        "import {{ sqliteTable, text }} from 'drizzle-orm/sqlite-core';
const made = (name = 'createdAt') => text(name).$defaultFn(now);
export const orders = sqliteTable('orders', {{ id: text('id').primaryKey() }});
export const notes = sqliteTable('notes', {{ id: text('id').primaryKey() }});
export const items = sqliteTable('lineItems', {{
  id: text('id').primaryKey(),
  orderId: text('orderId').references(() => orders.id),
  note: text('note').references(() => notes.id),
  {columns}
}});"
    );
    let files = [
        ("drizzle/0000_a.sql".to_string(), MADE.to_string()),
        ("drizzle/0001_b.sql".to_string(), later.to_string()),
        ("src/schema.ts".to_string(), model),
    ];
    compare(&BTreeMap::from([(
        "shop".to_string(),
        read(&files, &readers()),
    )]))
}

#[test]
fn a_later_step_without_quotes_is_about_the_same_table() {
    let found = asked(
        "ALTER TABLE lineItems ADD `size` text;",
        "size: text('size'),",
    );
    assert!(differences(&found).is_empty(), "{:?}", differences(&found));
    assert!(found.not_compared.is_empty());
    let found = asked(
        "ALTER TABLE lineItems ADD `size` text;",
        "colour: text('colour'),",
    );
    assert_eq!(
        differences(&found),
        ["column lineItems.colour (never made)"]
    );
}

/// `const made = (name = "createdAt") => text(name)`
#[test]
fn a_column_has_the_usual_name_of_the_function_that_makes_it() {
    let later = "ALTER TABLE `lineItems` ADD `createdAt` text;";
    assert!(differences(&asked(later, "firstMade: made(),")).is_empty());
    let found = asked(later, "firstMade: made('madeAt'),");
    assert_eq!(
        differences(&found),
        ["column lineItems.madeAt (never made)"]
    );
}
