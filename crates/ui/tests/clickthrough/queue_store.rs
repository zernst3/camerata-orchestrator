//! The Queue and Review write to one decision store, clicked through in the whole app: what is
//! decided in Review shows in the Queue, and a decision the server could not take waits, is said
//! on the screen and is stored once.

use serde_json::{json, Value};

use super::queue_replaced::latest_inspection;
use super::support::{js_str, Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup};

/// An undecided medium row of the base seed, alone at its place.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const FILE: &str = "src/orders/export.rs";
const LINE: u64 = 31;

const NOT_STORED: &str = "Your last decisions are not stored yet";

/// The base project with its latest inspection saved as the draft the results screen opens.
const SAVED: Seed = Seed::Base.then(save_the_inspection);

/// The same, closed while the decision on the row waited for the server.
const WAITING: Seed = Seed::Base.then(save_a_waiting_decision);

/// The same, with the row found by a rule that is in preview.
const PREVIEW: Seed = Seed::Base.then(save_a_preview_finding);

fn save_a_preview_finding(project: &SeededProject) {
    let mut report = latest_inspection(project);
    for finding in report["findings"].as_array_mut().expect("findings") {
        if finding["path"] == FILE && finding["line"] == LINE {
            finding["preview"] = json!(true);
        }
    }
    project.post(
        "/api/onboard/draft",
        &json!({ "scan": report, "audit": report }),
    );
}

fn save_the_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    project.post(
        "/api/onboard/draft",
        &json!({ "scan": report, "audit": report }),
    );
}

fn save_a_waiting_decision(project: &SeededProject) {
    let report = latest_inspection(project);
    let key = report["findings"]
        .as_array()
        .expect("findings")
        .iter()
        .find(|f| f["path"] == FILE && f["line"] == LINE)
        .and_then(|f| f["site_key"].as_str())
        .expect("the row has a key")
        .to_string();
    // An old draft's decisions were moved to the store long ago: what it holds now is a queue.
    project.post(
        &format!("/api/projects/{}/decisions", project.project),
        &json!({ "migrated_from_draft": true, "dispositions": {} }),
    );
    project.post(
        "/api/onboard/draft",
        &json!({
            "scan": report, "audit": report,
            "dispositions": { key.clone(): { "state": "Confirmed", "reason": "", "bucket": "Later" } },
            "pending_stamps": { key: { "run_id": "", "at": "2026-12-22T09:00:00Z", "seen": "" } },
        }),
    );
}

/// Open the saved inspection's results on the Queue.
fn open_queue(seed: Seed) -> Stack {
    let stack = Stack::open_app(seed);
    stack.wait_text(".pg-card-name", "Acme Portal");
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.wait_for(
        "the Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    stack.click(".kind-tab", "Queue");
    stack.wait_for("the Queue's counts", UNDECIDED_SHOWN);
    stack
}

const UNDECIDED_SHOWN: &str = "/Undecided \\d+ of \\d+/.test(document.body.innerText)";

fn undecided(stack: &Stack) -> i64 {
    stack
        .js("Number(document.body.innerText.match(/Undecided (\\d+) of/)[1])")
        .as_i64()
        .expect("a count")
}

fn wait_undecided(stack: &Stack, count: i64) {
    stack.wait_for(
        &format!("the Queue to count {count} undecided"),
        &format!("document.body.innerText.includes('Undecided {count} of')"),
    );
}

fn records(stack: &Stack) -> usize {
    stack.store("decisions")["decisions"]
        .as_array()
        .map_or(0, Vec::len)
}

/// The records on the row, as the store's file has them.
fn on_the_row(held: &Value) -> Vec<Value> {
    held["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|d| d["scope"] == "site" && d["key"].as_str().is_some_and(|k| k.contains(FILE)))
        .cloned()
        .collect()
}

/// Put the Queue's cursor on the row.
fn go_to_the_row(stack: &Stack) {
    for group in [RULE, FILE] {
        stack.click_in("tr.chorale-group-header", group, ".chorale-group-toggle");
    }
    let row = ".queue-split-table tbody tr:not(.chorale-group-header)";
    stack.wait_for(
        "the row",
        &format!("T.all('{row}').some(e => e.textContent.includes('export.rs'))"),
    );
    stack.click_in(row, "export.rs", "td:nth-child(3)");
}

fn screen_says(text: &str) -> String {
    format!("document.body.innerText.includes({})", js_str(text))
}

/// By mouse: a row is confirmed in Review, and the Queue counts it when the reviewer comes back.
#[test]
fn a_decision_made_in_review_shows_in_the_queue() {
    let stack = open_queue(SAVED);
    let before = undecided(&stack);
    stack.click("#review-open", "Review");
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });

    stack.click(".kind-tab", "Queue");
    wait_undecided(&stack, before - 1);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}

/// By keyboard: the tabs with Enter, the row with C.
#[test]
fn the_same_visit_to_review_by_keyboard() {
    let stack = open_queue(SAVED);
    let before = undecided(&stack);
    stack.js("document.getElementById('review-open').focus()");
    stack.key("Enter");
    let (category, rule, sub, rows) = node_path_of(&stack, RULE, FILE, LINE);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{FILE}:{LINE}"));
    stack.wait_for(
        "the row under the cursor",
        "T.count('.site-row.focused') === 1",
    );
    stack.key("c");
    stack.wait_for_store("the decision", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    stack.js("document.querySelector('.kind-tab[data-kind=\"Queue\"]').focus()");
    stack.key("Enter");
    wait_undecided(&stack, before - 1);
    stack.assert_no_model_calls();
}

/// The finding of a check that calls no model and is not wired into CI yet: its detail window says
/// so and does not call it an AI finding.
#[test]
fn the_detail_window_of_a_preview_finding_does_not_say_ai() {
    let stack = open_queue(PREVIEW);
    go_to_the_row(&stack);
    stack.click(".pane-full-detail", "Full detail");
    stack.wait_for("the window", "T.count('.rule-modal-tag') > 0");
    let tags = stack.js_string(
        "[...document.querySelectorAll('.rule-modal-tag')].map(e => e.textContent).join('|')",
    );
    assert!(tags.contains("preview"), "{tags}");
    assert!(!tags.contains("AI"), "{tags}");
    stack.assert_no_model_calls();
}

/// The server goes away while the reviewer decides. The screen says that the decision is not
/// stored, also after a visit to Review, and it is stored once when the server is back.
#[test]
fn a_decision_waits_for_a_server_that_goes_away() {
    let stack = open_queue(SAVED);
    let (before, held) = (undecided(&stack), records(&stack));
    go_to_the_row(&stack);
    stack.server_away(true);
    stack.click(".pane-dispose", "Confirmed");
    stack.wait_for("the line", &screen_says(NOT_STORED));
    wait_undecided(&stack, before - 1);

    stack.click("#review-open", "Review");
    stack.click(".kind-tab", "Queue");
    wait_undecided(&stack, before - 1);
    assert!(
        stack.js_bool(&screen_says(NOT_STORED)),
        "{}",
        stack.page_text()
    );
    assert_eq!(records(&stack), held, "nothing reached the server");

    stack.server_away(false);
    stack.wait_for("the line leaves", &format!("!{}", screen_says(NOT_STORED)));
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    assert_eq!(records(&stack), held + 1);
    wait_undecided(&stack, before - 1);
    stack.assert_no_model_calls();
}

/// The app was closed with a decision waiting: opening the inspection again stores it.
#[test]
fn a_restart_stores_the_decision_that_waited() {
    let stack = open_queue(WAITING);
    stack.wait_for_store("the decision that waited", "decisions", |held| {
        on_the_row(held).len() == 1
    });
    let shown = undecided(&stack);
    stack.click("#review-open", "Review");
    stack.click(".kind-tab", "Queue");
    wait_undecided(&stack, shown);
    assert_eq!(on_the_row(&stack.store("decisions")).len(), 1);
    stack.assert_no_model_calls();
}
