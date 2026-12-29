//! A model of the app against the migrations, SQL in the code, and what the run says it does not
//! cover.

use super::*;

const MODEL: &str = "src/schema.ts";
const START: &str = "migrations/0001_start.sql";
const MODEL_CODE: &str = "import { pgTable, integer, text } from 'drizzle-orm/pg-core';
export const customers = pgTable('customers', { id: integer('id').primaryKey() });
export const orders = pgTable('orders', {
  id: integer('id').primaryKey(),
  number: text('number').notNull(),
  code: text('code').unique(),
  customer: integer('customer').references(() => customers.id),
  colour: text('colour'),
});
";
const START_SQL: &str = "create table customers (id integer primary key);
create table orders (
  id integer primary key,
  number text,
  code text,
  customer integer
);
";

fn app(model: &str, sql: &str, more: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut all = vec![(MODEL, model), (START, sql)];
    all.extend(more);
    let own = |(p, t): (&str, &str)| (p.to_string(), t.to_string());
    all.into_iter().map(own).collect()
}

/// The model without its four faults.
fn right() -> String {
    let lines = MODEL_CODE.lines().filter(|l| !l.contains("colour"));
    let lines: Vec<&str> = lines.collect();
    lines
        .join("\n")
        .replace(".notNull()", "")
        .replace(".unique()", "")
        .replace(".references(() => customers.id)", "")
}

#[tokio::test]
async fn a_rule_that_only_the_model_has_is_a_row_that_says_so() {
    let files = app(MODEL_CODE, START_SQL, &[]);
    let after = run(files.clone(), reviewer(&files, |_| {}).await, Vec::new()).await;
    assert!(after.failed.is_empty(), "{:?}", after.failed);
    assert_eq!(reasons_of(&after), Vec::<&str>::new());
    let row = |line: usize| {
        let mut rows = after.findings.iter();
        let row = rows.find(|f| f.path == MODEL && f.line == line);
        row.unwrap_or_else(|| panic!("a row for line {line}: {:?}", after.findings))
    };
    for (line, title, says) in [
        (
            5,
            "does not require",
            "it always has a value. The schema files let it stay empty.",
        ),
        (
            6,
            "the same one twice",
            "no two rows have the same value in it.",
        ),
        (
            7,
            "does not check the link",
            "the one of a row in `customers`.",
        ),
        (
            8,
            "the schema files do not have",
            "No schema file of the inspected code makes it.",
        ),
    ] {
        let row_title = &row(line).detail;
        assert!(row_title.contains(title), "{row_title}");
        assert!(row(line).detail.contains(says), "{}", row(line).detail);
    }
    // A client of this kind throws, so no row says that nobody sees the error.
    for line in 5..=8 {
        let text = &row(line).detail;
        assert!(!text.contains("throws nothing"), "{text}");
    }
    assert!(row(6)
        .fix_specific
        .as_deref()
        .unwrap()
        .contains("adds the unique rule"));
}

#[tokio::test]
async fn the_reviewer_is_asked_for_the_rule_and_not_for_the_name() {
    let files = app(MODEL_CODE, START_SQL, &[]);
    let both = compared(&files).await;
    let differences = &done(&both).differences;
    let code = RepoCode::of_run([(SHOP.to_string(), files.clone())]);
    let all: Vec<usize> = (0..differences.len()).collect();
    let sheet = Sheet::about(&all, differences, &code, &[], &[]);
    let text = &sheet.text;
    assert!(
        text.contains("that no two rows have the same value in it."),
        "{text}"
    );
    assert!(
        text.contains("Does the database have the column `colour` of `orders`"),
        "{text}"
    );
    assert!(
        text.contains("The model:") && !text.contains("The query:"),
        "{text}"
    );
}

#[tokio::test]
async fn sql_that_fails_is_no_silent_error() {
    let query = "import { Pool } from 'pg';
const pool = new Pool();
export const a = () => pool.query('select id, colour from orders');
";
    let files = app(&right(), START_SQL, &[("src/a.ts", query)]);
    let after = run(files.clone(), reviewer(&files, |_| {}).await, Vec::new()).await;
    let [row] = after.findings.as_slice() else {
        panic!("one row: {:?}", after.findings);
    };
    assert_eq!((row.path.as_str(), row.line), ("src/a.ts", 3));
    assert!(
        row.detail.contains("refuses every query that uses it"),
        "{}",
        row.detail
    );
}

/// The names of the model are fine and its queries are not read, so the rule is not clean.
#[tokio::test]
async fn a_package_that_is_not_read_keeps_the_rule_open_and_is_named() {
    let query = "import { eq } from 'drizzle-orm';
import { db } from './db';
import { orders } from './schema';
export const a = () => db.select().from(orders).where(eq(orders.id, 1));
";
    let nobody =
        || ScriptedAgent::new(Vec::new()).with_stop(AgentStop::Failed("asked".to_string()));
    let files = app(
        &right(),
        START_SQL,
        &[("src/a.ts", query), ("src/b.ts", query)],
    );
    let after = run(files, nobody(), Vec::new()).await;
    assert!(after.failed.is_empty() && after.findings.is_empty());
    let (report, lines) = noted(&after);
    assert_ne!(state(&report), CellState::Clean, "{lines:?}");
    let said = "App and database, not covered in acme/shop: queries that `drizzle-orm` builds are \
                not compared (2 places), the first in src/a.ts line 1.";
    assert!(lines.iter().any(|l| l == said), "{lines:?}");
    // With nothing left out the same model reads clean.
    let after = run(app(&right(), START_SQL, &[]), nobody(), Vec::new()).await;
    let (report, lines) = noted(&after);
    assert_eq!(state(&report), CellState::Clean, "{lines:?}");
}
