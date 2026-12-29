//! A question has an answer for each of its places, and questions that nobody reported as a
//! problem are asked too.

use serde_json::{json, Value};

use super::super::in_scan::notes;
use super::super::record::Outcome;
use super::readers;
use super::support::*;
use crate::ai_audit::agent_finder::unsettled;
use crate::ai_audit::OPEN_QUESTION_RULE;
use crate::engine_discard::{reason_of, TRACED_NO_FAULT, TRACED_REPORTED};
use crate::onboard::Finding;

const HOOK: &str = "src/api/hook.ts";
const HOOK_CODE: &str = "app.post('/hooks/paid', async (req, res) => {
  if (!verifySignature(req.headers, process.env.PAY_SECRET)) return res.sendStatus(401);
  await inngest.send({ name: 'file/uploaded', data: { path: req.body.path } });
});
";
const FILES: Files<'_> = &[
    (JOB, JOB_CODE),
    ("web/finish.ts", SAFE_CODE),
    (HOOK, HOOK_CODE),
];

/// A place that one part noted in another part's file, as the joints step leaves it.
fn lead(path: &str, line: usize, what: &str) -> Finding {
    Finding {
        repo: SHOP.to_string(),
        path: path.to_string(),
        line,
        rule_id: OPEN_QUESTION_RULE.to_string(),
        severity: "medium".to_string(),
        detail: unsettled::detail_of(what),
        needs_review: true,
        ..Finding::default()
    }
}

fn asks_for_the_secret() -> Finding {
    lead(
        HOOK,
        2,
        "Check which secret this route verifies. It may be none.",
    )
}

fn asks_for_the_path() -> Finding {
    lead(
        JOB,
        6,
        "Check how this text becomes the path that the job removes.",
    )
}

fn hook(kind: &str) -> Value {
    let sent = supplier(
        "1-shop/src/api/hook.ts",
        3,
        "path: req.body.path",
        "other_system",
    );
    match kind {
        "" => sent,
        kind => behind(sent, kind, 2, "verifySignature(req.headers"),
    }
}

#[tokio::test]
async fn each_place_of_one_question_gets_its_own_answer() {
    let second = "export const other = inngest.createFunction(
  { id: 'other' },
  { event: 'file/again' },
  async ({ event }) => { await storage.remove(event.data.path); },
);
";
    let files: Files<'_> = &[
        (JOB, JOB_CODE),
        ("web/finish.ts", SAFE_CODE),
        ("src/jobs/other.ts", second),
        (
            "web/again.ts",
            "export const again = (req) =>
  inngest.send({ name: 'file/again', data: { path: req.body.path } });
",
        ),
    ];
    let mut other = open_row();
    other.path = "src/jobs/other.ts".to_string();
    other.line = 4;
    let rows = || vec![open_row(), other.clone()];
    let first = with(
        no_fault(&[safe("1-shop/web/finish.ts")]),
        "places",
        json!([1]),
    );
    let by = json!([{ "kind": "event", "name": "file/again" }]);
    let second = with(
        fault(&[unsafe_one("1-shop/web/again.ts")], "high"),
        "places",
        json!([2]),
    );
    let second = with(second, "reached_by", by);
    let after = run(files, rows(), says(&[first.clone(), second])).await;
    assert_eq!(after.lines.len(), 1, "one question");
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    assert_eq!(after.discarded[0].path, JOB);
    assert_eq!(after.findings[0].path, "src/jobs/other.ts");
    assert_eq!(after.findings[0].severity, "high");
    let shown = notes(&after.lines);
    assert!(
        shown[0].starts_with("2 findings asked 1 question. 1 settled"),
        "{shown:?}"
    );

    // A place that the answers leave out is asked for, and then stays open.
    let agent = says(&[first]);
    let asked = agent.clone();
    let after = run(files, rows(), agent).await;
    assert_eq!(after.findings, [other]);
    let asked = asked.messages().join("");
    assert!(
        asked.contains("question 1, place 2: there is no answer"),
        "{asked}"
    );
}

#[tokio::test]
async fn a_question_nobody_answered_is_settled_by_the_code_of_another_part() {
    let by = json!([{ "kind": "address", "name": "/hooks/paid" }]);
    let answer = |hook| with(no_fault(&[hook]), "reached_by", by.clone());
    let after = run(
        FILES,
        vec![asks_for_the_secret()],
        says(&[answer(hook("signature"))]),
    )
    .await;
    assert_eq!(
        after.lines[0].question,
        "Check which secret this route verifies. It may be none."
    );
    assert!(after.findings.is_empty(), "{:?}", after.lines);
    let row = &after.discarded[0];
    assert_eq!(reason_of(row), Some(TRACED_NO_FAULT));
    assert!(row.detail.contains("(src/api/hook.ts:2)"), "{}", row.detail);
    assert!(!row.detail.contains("no later step"), "{}", row.detail);
    // Nobody in the repositories calls the address, and without its own check anybody may.
    let after = run(
        FILES,
        vec![asks_for_the_secret()],
        says(&[answer(hook("login"))]),
    )
    .await;
    assert_eq!(after.findings, [asks_for_the_secret()]);
}

#[tokio::test]
async fn a_problem_that_has_a_row_makes_that_row_stronger_and_no_second_one() {
    let rows = || vec![asks_for_the_path(), open_row()];
    let senders = [safe("1-shop/web/finish.ts"), hook("")];
    let same = with(fault(&senders, "high"), "same_as", json!(1));
    // The problem's own question stays open in this script.
    let own = with(fault(&[], "high"), "n", json!(2));
    let after = run(FILES, rows(), says(&[same.clone(), own])).await;
    assert_eq!(after.findings.len(), 1, "{:?}", after.lines);
    let kept = &after.findings[0];
    assert_eq!(
        (kept.rule_id.as_str(), kept.severity.as_str()),
        ("ARCH-BOUNDARY-VALIDATION-1", "high")
    );
    assert!(kept.detail.contains("src/api/hook.ts:3"), "{}", kept.detail);
    assert_eq!(reason_of(&after.discarded[0]), Some(TRACED_REPORTED));
    let there = format!("The finding at {JOB}:6 already reports it.");
    assert!(
        after.discarded[0].detail.ends_with(&there),
        "{}",
        after.discarded[0].detail
    );
    assert!(notes(&after.lines)[1].starts_with("1 finding asked about a problem"));

    // A number that is on no list settles nothing.
    let wrong = with(same, "same_as", json!(9));
    let after = run(FILES, vec![asks_for_the_path()], says(&[wrong])).await;
    assert_eq!(after.findings, [asks_for_the_path()]);
}

#[tokio::test]
async fn a_place_goes_to_another_finding_only_when_a_second_reader_sees_one_problem() {
    let mut retry = open_at(JOB, 5, "");
    retry.captures.clear();
    retry.severity = "low".to_string();
    retry.detail =
        "The job has no retry limit \u{2014} It runs again and again for the path of a file \
                    that is gone."
            .to_string();
    let rows = || vec![asks_for_the_path(), retry.clone()];
    let senders = [safe("1-shop/web/finish.ts"), hook("")];
    let same = with(fault(&senders, "high"), "same_as", json!(1));
    let titled = with(
        same.clone(),
        "title",
        json!("The job removes any path a webhook names."),
    );
    let sheets = readers::sheets(run(FILES, rows(), says(std::slice::from_ref(&titled)))).await;
    assert!(sheets[0].contains("Is this the same problem"), "{sheets:?}");
    assert!(sheets[0].contains("The other finding: The job has no retry limit"));
    assert!(!sheets[0].contains("a webhook names"), "{sheets:?}");

    let how = "one is about retries and the other about whose file goes";
    let says_two = |word: &str| says(&[json!({ "n": 1, "answer": word, "how": how })]);
    let after = readers::read_by(
        says_two("two_problems"),
        run(FILES, rows(), says(&[titled])),
    )
    .await;
    assert_eq!(after.findings.len(), 2, "{:?}", after.lines);
    let own = &after.findings[0];
    assert!(
        own.detail.starts_with("The job removes any path"),
        "{}",
        own.detail
    );
    assert_eq!(own.severity, "high");
    assert_eq!(after.findings[1], retry);
    // Without words of its own it waits as it was.
    for word in ["two_problems", "perhaps"] {
        let step = run(FILES, rows(), says(std::slice::from_ref(&same)));
        let after = readers::read_by(says_two(word), step).await;
        assert_eq!(after.findings, rows(), "{:?}", after.lines);
        assert!(after.open().contains(how), "{}", after.open());
    }
}

#[tokio::test]
async fn a_finding_that_was_itself_no_problem_takes_nothing_over() {
    let senders = [safe("1-shop/web/finish.ts"), hook("signature")];
    let same = with(fault(&senders, "high"), "same_as", json!(1));
    let own = with(no_fault(&senders), "n", json!(2));
    let after = run(
        FILES,
        vec![asks_for_the_path(), open_row()],
        says(&[same, own]),
    )
    .await;
    assert_eq!(after.findings, [asks_for_the_path()], "{:?}", after.lines);
    assert_eq!(after.discarded.len(), 1);
}

#[tokio::test]
async fn a_row_that_is_only_a_question_reports_nothing() {
    let senders = [safe("1-shop/web/finish.ts"), hook("")];
    let same = with(fault(&senders, "high"), "same_as", json!(1));
    // The other row is a question of its own, and nobody settles it.
    let other = || lead(JOB, 6, "Check whether the job may remove a folder.");
    let own = with(fault(&[], "high"), "n", json!(2));
    let rows = vec![asks_for_the_path(), other()];
    let after = run(FILES, rows, says(&[same.clone(), own])).await;
    assert_eq!(after.findings, [asks_for_the_path(), other()]);
    assert!(
        after.open().contains("an open question itself"),
        "{}",
        after.open()
    );
    // The other row is a problem only under a condition.
    let own = with(cannot_tell(&senders, "high"), "n", json!(2));
    let after = run(
        FILES,
        vec![asks_for_the_path(), open_row()],
        says(&[same, own]),
    )
    .await;
    assert_eq!(after.findings[0], asks_for_the_path(), "{:?}", after.lines);
    assert!(
        after.open().contains("depends on a check itself"),
        "{}",
        after.open()
    );
}

#[tokio::test]
async fn a_problem_without_a_row_gets_a_title_and_waits_for_a_person() {
    let senders = [safe("1-shop/web/finish.ts"), hook("")];
    let bare = fault(&senders, "high");
    let after = run(
        FILES,
        vec![asks_for_the_path()],
        says(std::slice::from_ref(&bare)),
    )
    .await;
    assert_eq!(after.findings, [asks_for_the_path()]);
    assert!(after.open().contains("needs a `title`"), "{}", after.open());
    let titled = with(
        bare,
        "title",
        json!("The job removes any path a webhook names."),
    );
    let after = run(FILES, vec![asks_for_the_path()], says(&[titled])).await;
    let row = &after.findings[0];
    let start = "The job removes any path a webhook names \u{2014} The value comes";
    assert!(row.detail.starts_with(start), "{}", row.detail);
    assert_eq!(row.severity, "high");
    assert!(row.needs_review);
    assert_eq!(after.traced().outcome, Outcome::Fault);
}

#[tokio::test]
async fn the_agent_sees_what_other_findings_say_about_the_same_value() {
    let mut asked = open_row();
    asked.snippet = "await storage.remove(orderNumber)".to_string();
    let mut says_otherwise = open_at("web/orders.ts", 9, "");
    says_otherwise.detail =
        "The order number can be any text \u{2014} Nothing limits it.".to_string();
    says_otherwise.captures.clear();
    let mut unrelated = says_otherwise.clone();
    unrelated.detail =
        "The page has no title \u{2014} A reader can't tell the tabs apart.".to_string();
    unrelated.path = "web/page.ts".to_string();
    let rows = vec![asked, unrelated, says_otherwise];
    let senders = [safe("1-shop/web/finish.ts"), hook("signature")];
    let why = json!([{ "finding": 1, "why": "it says any text, and the column is a uuid" }]);
    let agent = says(&[with(no_fault(&senders), "disagrees", why)]);
    let after = run(FILES, rows, agent).await;
    assert_eq!(after.discarded.len(), 1, "{:?}", after.lines);
    let other = &after.traced().disagrees_with[0];
    assert_eq!((other.path.as_str(), other.line), ("web/orders.ts", 9));
    let notes = notes(&after.lines);
    assert!(
        notes[1].starts_with("the finding at web/orders.ts in acme/shop, line 9 says"),
        "{notes:?}"
    );
}
