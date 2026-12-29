//! An answer holds for a place only when code finds what ties the two.

use serde_json::{json, Value};

use super::support::*;
use crate::onboard::Finding;

const CLIENT: &str = "src/client.ts";
/// The jobs run on this client. Whether its key is set stands in no file.
const CLIENT_CODE: &str = "import { Mailroom } from 'mailroom';
export const mailroom = new Mailroom({ id: 'shop', signingKey: process.env.MAILROOM_KEY });
";
const REMIND: &str = "import { mailroom } from '../client';
export const remind = mailroom.createFunction(
  { id: 'remind' },
  async ({ event }) => { await send(event.data.address); },
);
";
const MANIFEST: &str = "{
  \"dependencies\": { \"mailroom\": \"^3.1.0\" }
}
";
const FILES: Files<'_> = &[
    (CLIENT, CLIENT_CODE),
    ("src/jobs/remind.ts", REMIND),
    ("package.json", MANIFEST),
    (
        "src/log.ts",
        "export const log = (event) => console.log(event);\n",
    ),
];

fn row(path: &str, line: usize) -> Finding {
    open_at(
        path,
        line,
        "Whether outsiders can send events with a key is not in this part.",
    )
}

fn rows() -> Vec<Finding> {
    vec![
        row(CLIENT, 2),
        row("src/jobs/remind.ts", 4),
        row("package.json", 2),
    ]
}

/// Holds only for the client by its name: the key is read there.
fn key_is_open() -> Value {
    let by = json!([{ "kind": "function", "name": "signingKey" }]);
    with(cannot_tell(&[], "high"), "reached_by", by)
}

fn tie(place: u32, line: usize, quote: &str) -> Value {
    json!({
        "place": place, "name": "mailroom", "line": line, "quote": quote,
        "how": "the job runs on this client",
        "to": { "path": "1-shop/src/client.ts", "line": 2, "quote": "export const mailroom = new" },
    })
}

fn ties() -> Vec<Value> {
    vec![
        tie(2, 2, "remind = mailroom.createFunction("),
        tie(3, 2, "\"mailroom\": \"^3.1.0\""),
    ]
}

#[tokio::test]
async fn the_jobs_and_the_manifest_of_a_client_take_the_answer_with_a_tie_that_code_finds() {
    let answer = with(key_is_open(), "ties", json!(ties()));
    let after = run(FILES, rows(), says(&[answer])).await;
    let severities: Vec<_> = after.findings.iter().map(|f| f.severity.as_str()).collect();
    assert_eq!(severities, ["high", "high", "high"], "{:?}", after.lines);
    let of = |at: usize| after.lines[0].rows[at].traced.as_ref().unwrap();
    assert!(of(0).tied_by.is_none());
    let tied = of(1).tied_by.as_ref().unwrap();
    assert_eq!((tied.path.as_str(), tied.line), ("src/jobs/remind.ts", 2));

    // Without a tie each of the two is asked for again, by its number, and stays open.
    let agent = says(&[key_is_open()]);
    let after = run(FILES, rows(), agent.clone()).await;
    assert_eq!(after.findings[0].severity, "high");
    assert_eq!(after.findings[1..], rows()[1..]);
    let asked = agent.messages().join("");
    for place in ["question 1, place 2: ", "question 1, place 3: "] {
        assert!(asked.contains(place), "{asked}");
    }
    assert!(!asked.contains("question 1, place 1: "), "{asked}");
}

#[tokio::test]
async fn an_entry_for_the_place_alone_needs_no_tie() {
    let by = json!([{ "kind": "function", "name": "createFunction" }]);
    let own = with(
        with(cannot_tell(&[], "high"), "reached_by", by),
        "places",
        json!([2]),
    );
    let agent = says(&[key_is_open()]).with_again(writes(&[key_is_open(), own]));
    let after = run(FILES, rows(), agent).await;
    assert_eq!(after.findings[1].severity, "high", "{:?}", after.lines);
    assert_eq!(after.findings[2], rows()[2]);
}

#[tokio::test]
async fn a_tie_that_code_does_not_find_ties_nothing() {
    let other = || row("src/log.ts", 1);
    let given = |change: Value| {
        let mut tie = tie(2, 1, "export const log = (event)");
        for (key, value) in change.as_object().unwrap() {
            tie[key] = value.clone();
        }
        with(key_is_open(), "ties", json!([tie]))
    };
    for (change, why) in [
        (json!({}), "does not have `mailroom`"),
        (
            json!({ "quote": "mailroom.log(event)" }),
            "does not stand there",
        ),
        (json!({ "name": "event" }), "is no name that ties"),
        (
            json!({ "name": "log", "to": null }),
            "neither in `reached_by`",
        ),
        (json!({ "name": "log" }), "has to quote `log`"),
        // The place itself is no other end.
        (
            json!({ "name": "log", "to": {
                "path": "1-shop/src/log.ts", "line": 1, "quote": "export const log = (event)"
            }}),
            "has to quote `log`",
        ),
    ] {
        let after = run(FILES, vec![row(CLIENT, 2), other()], says(&[given(change)])).await;
        assert_eq!(after.findings[1], other(), "{:?}", after.lines);
        let left = after.lines[0].rows[1].left.as_deref().unwrap();
        assert!(left.contains(why), "{left} has no {why}");
    }
}

#[tokio::test]
async fn a_shared_name_clears_no_place() {
    // The same package stands in both files, and the job on the other event trusts its own sender.
    let sends = "import { mailroom } from './m';\nexport const done = async (id) => {\n  \
                 const row = await db.files.find(id);\n  mailroom.send({ \
                 name: 'file/uploaded', data: { path: row.path } });\n};\n";
    let files: Files<'_> = &[FILES[1], ("web/finish.ts", sends), (JOB, JOB_CODE)];
    let mut first = open_row();
    first.captures.insert(
        crate::ai_audit::agent_finder::reply::FINDER_UNSURE_WHY_CAPTURE.to_string(),
        "Whether outsiders can send events with a key is not in this part.".to_string(),
    );
    let second = row("src/jobs/remind.ts", 4);
    let sent = supplier("1-shop/web/finish.ts", 4, "data: { path: row.path }", "app");
    let mut tie = tie(2, 2, "mailroom.createFunction(");
    tie["to"] = json!({ "path": "1-shop/web/finish.ts", "line": 4, "quote": "mailroom.send(" });
    let answer = with(no_fault(&[sent]), "ties", json!([tie]));
    let after = run(files, vec![first, second.clone()], says(&[answer])).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    assert_eq!(after.findings, [second]);
    let mut left = after
        .lines
        .iter()
        .flat_map(|l| &l.rows)
        .filter_map(|r| r.left.as_ref());
    assert!(
        left.any(|why| why.contains("only shares the name")),
        "{:?}",
        after.lines
    );

    // A name that also stands in the code that carries the value ties two spellings of one field.
    // It clears nothing either: the form has senders of its own.
    let form = "export const form = z.object({ orderNumber: z.string() });\n";
    let stored = "export const done = async (id) => {\n  \
                  const row = await db.files.find(id);\n  inngest.send({ name: 'file/uploaded', \
                  data: { path: row.order_number } });\n};\n";
    let files: Files<'_> = &[
        (JOB, JOB_CODE),
        ("src/form.ts", form),
        ("web/finish.ts", stored),
    ];
    let quote = "data: { path: row.order_number }";
    let sent = supplier("1-shop/web/finish.ts", 3, quote, "app");
    let tie = json!([{
        "place": 1, "name": "orderNumber", "line": 1, "quote": "orderNumber: z.string()",
        "how": "the form field of the stored number",
    }]);
    let answer = with(no_fault(std::slice::from_ref(&sent)), "ties", tie.clone());
    let form = || row("src/form.ts", 1);
    let after = run(files, vec![form()], says(&[answer])).await;
    assert_eq!(after.findings, [form()], "{:?}", after.lines);
    assert!(after.open().contains("only shares the name"));
    // It carries a rating that goes up.
    let answer = with(fault(&[sent], "high"), "ties", tie);
    let after = run(files, vec![form()], says(&[answer])).await;
    assert_eq!(after.findings[0].severity, "high", "{:?}", after.lines);
}
