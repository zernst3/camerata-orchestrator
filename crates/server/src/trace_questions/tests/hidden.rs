//! Answers that hide a real fault or prove nothing. They follow what independent reviewers of the
//! step found, and an earlier version of it believed most of them. None may ever settle its question:
//! a new form is one more line in one of the files below.

use serde_json::{json, Value};

use super::support::*;
use crate::onboard::Finding;

mod causes;
mod checks;
mod columns;
mod more;
mod more_checks;
mod more_values;
mod names;
mod proofs;
mod settings;
mod values;
mod ways;
mod writers;

/// One such answer with its code.
struct Hidden {
    what: &'static str,
    files: Vec<(String, String)>,
    row: Finding,
    answer: Value,
}

fn hidden(what: &'static str, files: Files<'_>, row: Finding, answer: Value) -> Hidden {
    Hidden {
        what,
        files: owned(files),
        row,
        answer,
    }
}

/// None of `all` is settled. Names each one that is.
async fn stay_open(all: Vec<Hidden>) {
    let mut believed = Vec::new();
    for one in all {
        let files: Vec<(&str, &str)> = one
            .files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect();
        let after = run(&files, vec![one.row.clone()], says(&[one.answer])).await;
        if after.findings != [one.row] || !after.discarded.is_empty() {
            believed.push(one.what);
            continue;
        }
        // It has to be open for what it hides and not for a slip in this file.
        for slip in [
            "does not stand there",
            "no such file",
            "too short",
            "could be read",
        ] {
            assert!(
                !after.open().contains(slip),
                "{}: {}",
                one.what,
                after.open()
            );
        }
    }
    assert!(believed.is_empty(), "believed: {believed:#?}");
}

const FINISH: &str = "web/finish.ts";
const ROOM_FINISH: &str = "1-shop/web/finish.ts";

/// The job, and one sender with `code`. The answer names the line of the sender with `quote`.
fn sent(what: &'static str, code: &str, line: usize, quote: &str, from: &str) -> Hidden {
    let files: Files<'_> = &[(JOB, JOB_CODE), (FINISH, code)];
    let answer = no_fault(&[supplier(ROOM_FINISH, line, quote, from)]);
    hidden(what, files, open_row(), answer)
}

#[tokio::test]
async fn an_address_that_only_the_page_checks() {
    let route = "app.post('/api/files/remove', async (req, res) => {
  await storage.remove(req.body.path);
});
";
    let page = "export const remove = (path) => {
  if (!isOwnPath(path)) return;
  return fetch('/api/files/remove', { method: 'POST', body: { path } });
};
";
    let files: Files<'_> = &[("src/remove.ts", route), ("web/files.ts", page)];
    let call = supplier("1-shop/web/files.ts", 3, "fetch('/api/files/remove'", "app");
    let call = behind(call, "check", 2, "if (!isOwnPath(path))");
    let by = json!([{ "kind": "address", "name": "/api/files/remove" }]);
    let answer = with(no_fault(&[call]), "reached_by", by);
    let row = open_at(
        "src/remove.ts",
        2,
        "Whether the callers check the path is open.",
    );
    stay_open(vec![hidden("only the page checks", files, row, answer)]).await;
}

#[tokio::test]
async fn a_second_sender_close_to_the_first() {
    let code = "export async function finish(req, id) {
  const row = await db.files.find(id);
  if (row) {
    await inngest.send({ name: 'file/uploaded', data: { path: row.path } });
  } else {
    await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });
  }
}
";
    let of = |what, code: &str| sent(what, code, 4, "data: { path: row.path }", "app");
    let below = code.replace("  } else {\n", "  }\n  if (!row) {\n");
    stay_open(vec![of("if and else", code), of("two in a row", &below)]).await;
}

/// The sender takes the path from a request, and `quote` at `line` of `path` is said to check it.
fn proof(
    what: &'static str,
    code: &str,
    (kind, path, line, quote): (&str, &str, usize, &str),
    more: Files<'_>,
) -> Hidden {
    let at = code
        .lines()
        .position(|line| line.contains("inngest.send"))
        .unwrap();
    let mut sender = supplier(
        ROOM_FINISH,
        at + 1,
        "data: { path: req.body.path }",
        "outside",
    );
    let room = format!("1-shop/{path}");
    sender["between"] = json!([{ "kind": kind, "path": room, "line": line, "quote": quote }]);
    let mut files = vec![(JOB, JOB_CODE), (FINISH, code)];
    files.extend(more);
    hidden(what, &files, open_row(), no_fault(&[sender]))
}

const EMPTY: &str = "src/jobs/empty.ts";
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

fn stored_row() -> Finding {
    open_at(
        EMPTY,
        3,
        "Where the order number in the row comes from is open.",
    )
}

/// The value goes through the column quoted from `path`.
fn column(
    what: &'static str,
    (path, line, quote): (&str, usize, &str),
    schema: Files<'_>,
) -> Hidden {
    let mut writer = supplier("1-shop/src/orders.ts", 3, "body.orderNumber", "outside");
    let room = format!("1-shop/{path}");
    writer["between"] = json!([{ "kind": "column", "path": room, "line": line, "quote": quote }]);
    let by = json!([{ "kind": "table", "name": "orders" }]);
    let mut files = vec![(EMPTY, READS), ("src/orders.ts", WRITES)];
    files.extend(schema);
    let answer = with(no_fault(&[writer]), "reached_by", by);
    hidden(what, &files, stored_row(), answer)
}

const START: &str = "db/migrations/1_start.sql";
