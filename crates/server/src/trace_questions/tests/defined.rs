//! What a function does is read in its definition. A definition and a type supply nothing.

use serde_json::{json, Value};

use super::support::*;
use crate::onboard::Finding;

const LOG: &str = "lib/log.ts";
/// The helper hides what a client may not see, on line 2.
const LOG_CODE: &str = "export function logProblem(problem: Error) {
  console.error(hideSecrets(problem.message));
}
";
/// It is called from many places: on line 4 with a stored row, on line 6 with a request.
const CALLERS: &str = "import { logProblem } from '../lib/log';
export const ship = async () => {
  const row = await db.parcels.find(LAST);
  logProblem(row.error);
};
export const pay = (req) => logProblem(req.body);
";
const FILES: Files<'_> = &[(LOG, LOG_CODE), ("web/pay.ts", CALLERS)];

fn row() -> Finding {
    open_at(
        "web/pay.ts",
        4,
        "Whether logProblem only wraps console.error or hides secrets is outside this part.",
    )
}

fn shown(path: &str, line: usize, quote: &str) -> Value {
    json!({ "path": path, "line": line, "quote": quote })
}

fn says_what_it_does(shown_by: &[Value]) -> Value {
    json!({
        "n": 1, "asks": "code", "value": "the text in the log", "answer": "no_fault",
        "reached_by": [{ "kind": "function", "name": "logProblem" }], "shown_by": shown_by,
        "why": "the helper hides every secret before it writes",
    })
}

fn of_the_helper() -> Value {
    shown("1-shop/lib/log.ts", 2, "console.error(hideSecrets(")
}

#[tokio::test]
async fn a_question_about_what_a_helper_does_needs_its_definition_and_no_caller() {
    let answer = says_what_it_does(&[of_the_helper()]);
    let after = run(FILES, vec![row()], says(std::slice::from_ref(&answer))).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    assert_eq!(after.traced_away().shown_by[0].path, LOG);
    let text = &after.discarded[0].detail;
    let said = "The code that decides it stands at lib/log.ts:2.";
    assert!(text.contains(said), "{text}");

    // What the reported line hands in comes from a request: then it matters who sends that.
    let other = Finding { line: 6, ..row() };
    let after = run(
        FILES,
        vec![other.clone()],
        says(std::slice::from_ref(&answer)),
    )
    .await;
    assert_eq!(after.findings, [other]);
    let why = "comes in from outside its function";
    assert!(after.open().contains(why), "{}", after.open());

    // As a question about a value the callers are still wanted.
    let value = with(answer, "asks", json!("value"));
    let after = run(FILES, vec![row()], says(&[value])).await;
    assert_eq!(after.findings, [row()]);
}

#[tokio::test]
async fn every_definition_has_to_be_shown_and_the_question_has_to_be_about_it() {
    let answer = || says_what_it_does(&[of_the_helper()]);
    let another = "export const logProblem = (problem) => console.error(problem);\n";
    let renamed = "import { plain } from './plain';\nexport { plain as logProblem };\n";
    let in_a_class = "export class Log {\n  logProblem(\n    problem: Error,\n  ): void {\n    \
                      console.error(problem);\n  }\n}\n";
    for (more, wanted) in [
        (another, "also defined at 1-shop/lib/more.ts line 1"),
        (renamed, "also defined at 1-shop/lib/more.ts line 2"),
        (in_a_class, "also defined at 1-shop/lib/more.ts line 2"),
    ] {
        let files: Files<'_> = &[FILES[0], FILES[1], ("lib/more.ts", more)];
        let after = run(files, vec![row()], says(&[answer()])).await;
        assert_eq!(after.findings, [row()], "{more}");
        assert!(after.open().contains(wanted), "{}", after.open());
    }
    // A package has the helper, so nobody can read it here.
    let after = run(&FILES[1..], vec![row()], says(&[answer()])).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);
    // Its test shows how somebody wants it to be.
    let files: Files<'_> = &[FILES[0], FILES[1], ("lib/log.test.ts", LOG_CODE)];
    let of_a_test = shown("1-shop/lib/log.test.ts", 2, "console.error(hideSecrets(");
    let after = run(files, vec![row()], says(&[says_what_it_does(&[of_a_test])])).await;
    assert_eq!(after.findings, [row()], "{:?}", after.lines);

    for open in [
        "Who calls logProblem is not in this part.",
        "Whether logProblem is ever handed a request is not settled.",
        "Whether the callers of logProblem are trusted is not settled.",
        "Whether the helper hides secrets is not settled.",
    ] {
        let row = open_at("web/pay.ts", 4, open);
        let after = run(FILES, vec![row.clone()], says(&[answer()])).await;
        assert_eq!(after.findings, [row], "{open}");
        let why = "does not only ask what `logProblem` does";
        assert!(after.open().contains(why), "{}", after.open());
    }
}

/// The table is written once, with a number the server made. The types describe it.
const WRITER: &str = "export const add = (db) =>
  db.from('orders').insert({ order_number: crypto.randomUUID() });
";
const TYPES: &str = "export type Database = {
  public: {
    Tables: {
      orders: {
        Row: { order_number: string };
        Insert: { order_number: string };
        Update: { order_number?: string };
      };
    };
  };
};
";
const READER: &str = "export const clean = async (db) => {
  const { data } = await db.from('orders').select('order_number');
  await storage.remove(data.order_number);
};
";

fn of_the_table() -> Value {
    let sent = supplier(
        "1-shop/src/add.ts",
        2,
        "order_number: crypto.randomUUID()",
        "app",
    );
    let by = json!([{ "kind": "table", "name": "orders" }]);
    with(no_fault(&[sent]), "reached_by", by)
}

fn reads() -> Finding {
    let why = "Whether anybody can choose the stored number is not settled.";
    open_at("src/clean.ts", 3, why)
}

async fn beside(path: &str, text: &str) -> After {
    let files: Files<'_> = &[
        ("src/add.ts", WRITER),
        ("src/clean.ts", READER),
        (path, text),
    ];
    run(files, vec![reads()], says(&[of_the_table()])).await
}

#[tokio::test]
async fn types_and_statements_about_a_table_write_nothing_to_it() {
    for (path, text) in [
        ("src/database.types.ts", TYPES),
        (
            "src/model.ts",
            "export interface Tables {\n  orders: { Insert: { id: string }; Update: {} };\n}\n",
        ),
        (
            "db/1.sql",
            "create table orders (\n  id int references users on update cascade,\n  order_number text\n);\n\
             create index on orders (id);\n",
        ),
        (
            "db/2.sql",
            "insert into archive select * from orders;\ngrant select on orders to app;\n\
             create policy p on orders for select using (true);\n",
        ),
    ] {
        let after = beside(path, text).await;
        assert_eq!(after.discarded.len(), 1, "{path}: {:?}", after.lines);
    }
}

#[tokio::test]
async fn what_only_looks_like_a_type_or_a_statement_about_a_table_still_writes() {
    for (path, text) in [
        // The name of the file and the line at its top say nothing.
        (
            "src/database.types.ts",
            "// This file is generated. Do not edit.\nexport const put = (db, req) =>\n  \
             db.from('orders').insert(req.body);\n",
        ),
        (
            "src/both.ts",
            "type Row = { id: string }; export const put = (db, req) => db.from('orders').insert(req.body);\n",
        ),
        (
            "src/next.ts",
            "type Row = Array<string>\nexport const put = (db, req) => db.from('orders').insert(req.body)\n",
        ),
        ("db/1.sql", "insert into public.orders\n  select * from uploads;\n"),
        ("db/2.sql", "UPDATE ONLY \"orders\" SET order_number = x;\n"),
        ("db/3.sql", "execute format('insert into %I values ($1)', 'orders') using v;\n"),
        ("db/4.sql", "grant insert, update on orders to anon;\n"),
        (
            "db/5.sql",
            "create policy p on orders for insert with check (true);\n",
        ),
        (
            "db/6.sql",
            "create trigger t before insert on orders for each row execute function fill();\n",
        ),
        ("db/7.sql", "merge into orders o using uploads u on (o.id = u.id);\n"),
    ] {
        let after = beside(path, text).await;
        assert_eq!(after.findings, [reads()], "{path}: {text}");
        assert!(after.open().contains(path), "{path}: {}", after.open());
    }
}
