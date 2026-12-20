//! #1544: the internal review timer runs in the Tree lane, clicked through in the whole app.
//!
//! The project has a saved inspection draft (the results screen, which owns the one timer, opens
//! on it) and the base inspection the Review tab's Tree shows. A row and a group decided in the
//! Tree are read back from the saved draft with their `review_decision_ms`; Undo takes the group's
//! rows back out; a decision in the Queue (the Flat view) lands in the same log without resetting
//! the Tree's; and idle minutes are not counted.
//!
//! The timer's clocks run on real time, moved forward at once by `Stack::move_review_clock`, so a
//! known stretch of work sits before each decision and ten idle minutes take no time to pass.

use std::time::{Duration, Instant};

use headless_chrome::protocol::cdp::Emulation;
use serde_json::Value;

use super::queue_headers::{reach_saved_queue, QUEUE_CONTROLS};
use super::support::{self, Stack};
use super::{node_path_of, open_subgroup, token, Model};

/// The rule whose sub-group the tests decide in, and its one sub-group.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// The timer's state text, on the Tree lane's strip.
const STATE: &str = ".review-strip .progress-timer-state";

/// The whole app on the saved inspection, its window reported focused (a headless page is not a
/// focused window by itself, and the timer does not count while the window is not focused), the
/// Review tab's Tree lane open.
fn open_tree() -> Stack {
    let stack = Stack::open_app(QUEUE_CONTROLS);
    stack
        .tab
        .call_method(Emulation::SetFocusEmulationEnabled { enabled: true })
        .expect("Chrome emulates a focused window");
    reach_saved_queue(&stack);
    // The bridge reads the focus again on the window's focus event.
    stack.js("window.dispatchEvent(new Event('focus'))");
    stack.click("#review-open", "Review");
    stack.wait_text(".triage-tab", "Tree");
    stack.wait_for(
        "the Tree's timer control",
        "T.count('#camerata-tree-timer-toggle') === 1",
    );
    stack
}

/// The saved draft's review log, as the server holds it.
fn saved_log(stack: &Stack) -> Value {
    support::get_json(&format!("{}/api/onboard/draft", stack.server))["review_log"].clone()
}

/// Wait until the saved draft's log satisfies `done`, and answer it.
fn wait_for_log(stack: &Stack, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let start = Instant::now();
    loop {
        let log = saved_log(stack);
        if done(&log) {
            return log;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "the saved draft never showed {what}: {log}"
        );
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// The `review_decision_ms` the saved log holds for `key`, when it has a record of it.
fn decision_ms(log: &Value, key: &str) -> Option<u64> {
    log["review_rows"][key]["review_decision_ms"].as_u64()
}

/// The undecided, unheld, non-outlier site of [`RULE`] the single-row decision is made on, as
/// (path, line).
fn plain_site(model: &Model) -> (String, u64) {
    let held = model.held();
    let prior = model.prior_states();
    let outliers = model.outliers();
    let id = model
        .subgroup_of_rule(RULE)
        .into_iter()
        .find(|m| !held.contains(m) && !prior.contains_key(m) && !outliers.contains(m))
        .expect("the rule has a plain undecided row");
    let site = model.site(&id);
    (
        site["path"].as_str().unwrap().to_string(),
        site["line"].as_u64().unwrap(),
    )
}

/// The site key the server gives the site at `path:line` under `sub`.
fn site_key_at(stack: &Stack, sub: &str, path: &str, line: u64) -> String {
    let page = support::get_json(&format!("{}/review/sites?node={sub}&limit=500", stack.api));
    page["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == path && r["line"] == line)
        .and_then(|r| r["site_key"].as_str())
        .expect("the site's key")
        .to_string()
}

/// Open the rule's sub-group and put the cursor on the row at `path:line` (its detail opens).
fn open_row(stack: &Stack, path: &str, line: u64) -> String {
    let (cat, rule_node, sub, rows) = node_path_of(stack, RULE, path, line);
    open_subgroup(stack, &cat, &rule_node, &sub, rows);
    let place = format!("{path}:{line}");
    stack.click(".site-row .col-loc", &place);
    stack.wait_for(
        "the row's detail",
        "T.count('.site-detail-actions .pane-dispose') > 0",
    );
    sub
}

#[test]
fn a_row_and_a_group_decided_in_the_tree_save_their_review_time_and_undo_takes_it_back() {
    let model = Model::load();
    let stack = open_tree();
    assert_eq!(
        stack.text(STATE).trim(),
        "Review timer starts when you open a group",
        "nothing opened yet"
    );

    // One row: the cursor on it opens its group and starts the timer; six seconds of work, then
    // Confirmed in its detail.
    let (path, line) = plain_site(&model);
    let sub = open_row(&stack, &path, line);
    stack.wait_text(STATE, "Review timer running");
    let row_key = site_key_at(&stack, &sub, &path, line);
    stack.move_review_clock(6_000);
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for("the undo bar", "T.has('.tree-undo-dock', 'Undo')");
    let log = wait_for_log(&stack, "the row's record", |l| {
        decision_ms(l, &row_key).is_some()
    });
    let row_ms = decision_ms(&log, &row_key).unwrap();
    assert!(
        row_ms >= 6_000,
        "the six seconds before it are the row's: {log}"
    );
    assert_eq!(log["review_rows"][&row_key]["reviewed_by"], "operator");

    // A group: Confirm all on the sub-group, its two outliers ticked in (one is held and stays
    // out), nine seconds of work before it.
    for _ in 0..2 {
        stack.click(".site-row .col-tick input:not(:checked)", "");
    }
    stack.wait_for(
        "both ticks to stick",
        "T.count('.site-row .col-tick input:checked') === 2",
    );
    stack.click(
        &format!(".tree-node[data-node=\"{}\"] .tree-label", token(&sub)),
        "",
    );
    stack.move_review_clock(9_000);
    stack.click(".tree-right .pane-dispose", "Confirm all");
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    stack.type_into(
        ".queue-reason-input",
        "",
        "every query here concatenates input",
    );
    stack.click(".queue-prompt-commit", "");
    stack.wait_for("the prompt to close", "T.count('.batch-sentence') === 0");
    let node_rec = {
        let start = Instant::now();
        loop {
            let found = stack.store("decisions")["decisions"]
                .as_array()
                .expect("decisions")
                .iter()
                .rev()
                .find(|d| d["scope"]["node"] == sub.as_str())
                .cloned();
            if let Some(rec) = found {
                break rec;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "the group's record was never written"
            );
            std::thread::sleep(Duration::from_millis(200));
        }
    };
    let covered: Vec<String> = node_rec["applies_to"]
        .as_array()
        .expect("applies_to")
        .iter()
        .map(|k| k.as_str().unwrap().to_string())
        .collect();
    assert!(covered.len() >= 2, "a group of rows: {node_rec}");
    assert!(
        !covered.contains(&row_key),
        "the row decided alone keeps its own decision"
    );
    let log = wait_for_log(&stack, "every row of the group", |l| {
        covered.iter().all(|k| decision_ms(l, k).is_some())
    });
    let shares: Vec<u64> = covered
        .iter()
        .map(|k| decision_ms(&log, k).unwrap())
        .collect();
    assert!(
        shares.iter().all(|s| *s == shares[0]),
        "the group's time is split evenly across its rows: {shares:?}"
    );
    assert!(
        shares[0] * covered.len() as u64 >= 9_000 - covered.len() as u64,
        "the nine seconds are the group's, split {} ways: {shares:?}",
        covered.len()
    );
    assert_eq!(
        decision_ms(&log, &row_key),
        Some(row_ms),
        "the row's own record stands"
    );

    // Undo the group decision: its rows are no longer reviewed; the row decided alone still is.
    stack.click(".tree-undo-dock .pane-undo-btn", "Undo");
    let log = wait_for_log(&stack, "the group's rows gone after Undo", |l| {
        covered.iter().all(|k| decision_ms(l, k).is_none())
    });
    assert_eq!(decision_ms(&log, &row_key), Some(row_ms), "{log}");

    // The Flat view (the Queue tab) feeds the same log: its decision adds rows, and the Tree's
    // record is neither reset nor counted again.
    let before = log["review_rows"].as_object().map_or(0, |o| o.len());
    stack.click(".kind-tab", "Queue");
    stack.wait_for(
        "the deviation rule's header",
        "T.count('.queue-hdr[data-rule=\"API-1\"]') > 0",
    );
    stack.click(
        ".queue-hdr[data-rule=\"API-1\"] [data-control='queue-hdr-confirm-all']",
        "Confirm all 3",
    );
    let log = wait_for_log(&stack, "the Queue's three rows beside the Tree's", |l| {
        l["review_rows"].as_object().map_or(0, |o| o.len()) == before + 3
    });
    assert_eq!(
        decision_ms(&log, &row_key),
        Some(row_ms),
        "switching lanes neither resets nor doubles the Tree's record: {log}"
    );
    stack.assert_no_model_calls();
}

#[test]
fn idle_minutes_in_the_tree_are_not_counted() {
    let model = Model::load();
    let stack = open_tree();
    let (path, line) = plain_site(&model);
    let sub = open_row(&stack, &path, line);
    stack.wait_text(STATE, "Review timer running");
    let row_key = site_key_at(&stack, &sub, &path, line);

    // Ten minutes with no key or click: the timer pauses by itself, and says why.
    stack.move_review_clock(600_000);
    stack.wait_text(STATE, "Review timer paused (no key or click for 3 minutes)");
    assert_eq!(stack.text("#camerata-tree-timer-toggle").trim(), "Resume");

    // The decision after it resumes the timer and records only what ran since.
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    let log = wait_for_log(&stack, "the row's record", |l| {
        decision_ms(l, &row_key).is_some()
    });
    let ms = decision_ms(&log, &row_key).unwrap();
    assert!(
        ms < 60_000,
        "the idle ten minutes are not the row's: {ms} ms in {log}"
    );
    let group_ms: u64 = log["review_groups"]
        .as_object()
        .expect("groups")
        .values()
        .filter_map(|g| g["active_ms"].as_u64())
        .sum();
    assert!(group_ms < 60_000, "nor any group's: {group_ms} ms in {log}");
    stack.assert_no_model_calls();
}
