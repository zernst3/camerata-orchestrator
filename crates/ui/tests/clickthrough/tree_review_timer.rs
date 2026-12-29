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

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::tree::batch::batch_plan;
use camerata_ui_core::tree::is_outlier;
use headless_chrome::protocol::cdp::Emulation;
use serde_json::Value;

use super::queue_headers::{reach_saved_queue, QUEUE_CONTROLS};
use super::support::{self, Stack};
use super::{open_subgroup, token};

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
    stack.open_review();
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

/// Where the tests decide: a sub-group of the seeded inspection, one plain row in it, and the
/// outliers its Confirm all ticks in. Picked from what the server holds when the test runs, so a
/// change to the seed's prior decisions or held rows moves the pick and not the test.
struct Pick {
    category: String,
    rule: String,
    sub: String,
    /// How many sites the sub-group holds.
    rows: usize,
    /// The plain row the single decision is made on, as `path:line`, and its site key.
    place: String,
    key: String,
    /// How many outliers the sub-group shows a tick box for; the test ticks every one in.
    outliers: usize,
}

/// A row a button in its detail decides at once: no decision (not even a stale one), not held,
/// not an outlier, alone at its place, not thrown out or merged, and nothing the gate needs
/// decided on the row itself.
fn is_plain(row: &SiteRow) -> bool {
    row.decision.is_none()
        && row.stale_decision.is_none()
        && row.new_since_decision.is_none()
        && row.merged_into.is_none()
        && row.held.is_none()
        && row.carried_by.is_none()
        && row.carries.is_empty()
        && row.place_id.is_empty()
        && row.thrown_out_reason.is_none()
        && !row.needs_own_decision
        && !row.decided_alone
        && !is_outlier(row)
}

/// The first sub-group (in the tree's order, under a rule under a category) with a plain row to
/// decide alone and a group decision to make after it: the Confirm all the Tree plans for the
/// sub-group, every outlier ticked in and that row decided, covers at least two rows. The row
/// decided alone is one whose `path:line` no other row of the sub-group contains, so a click on
/// its location lands on it.
fn pick(stack: &Stack) -> Pick {
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let nodes = tree["nodes"].as_array().expect("nodes");
    let parent_of = |id: &str| -> Option<String> {
        nodes
            .iter()
            .find(|n| n["id"] == id)
            .and_then(|n| n["parent"].as_str())
            .map(str::to_string)
    };
    let mut looked: Vec<String> = Vec::new();
    for sub in nodes.iter().filter(|n| {
        n["id"].as_str().is_some_and(|id| id.starts_with("sub:"))
            && !n["thrown_out"].as_bool().unwrap_or(false)
    }) {
        let id = sub["id"].as_str().unwrap();
        let Some(rule) = parent_of(id).filter(|r| r.starts_with("rule:")) else {
            looked.push(format!("{id}: not under a rule"));
            continue;
        };
        let Some(category) = parent_of(&rule).filter(|c| parent_of(c).is_none()) else {
            looked.push(format!("{id}: {rule} is not under a top-level category"));
            continue;
        };
        let page = support::get_json(&format!("{}/review/sites?node={id}&limit=500", stack.api));
        let rows: Vec<SiteRow> =
            serde_json::from_value(page["rows"].clone()).expect("the sub-group's rows");
        let place = |r: &SiteRow| format!("{}:{}", r.path, r.line);
        let ticked: BTreeSet<String> = rows
            .iter()
            .filter(|r| is_outlier(r))
            .map(|r| r.site_key.clone())
            .collect();
        let found = rows.iter().filter(|r| is_plain(r)).find_map(|row| {
            let here = place(row);
            if rows.iter().filter(|o| place(o).contains(&here)).count() != 1 {
                return None;
            }
            let rest: Vec<SiteRow> = rows
                .iter()
                .filter(|o| o.site_key != row.site_key)
                .cloned()
                .collect();
            let plan = batch_plan(id, &DecisionState::Confirmed, &rest, &ticked);
            (plan.keys.len() >= 2).then_some((row, here))
        });
        match found {
            Some((row, here)) => {
                return Pick {
                    category,
                    rule,
                    sub: id.to_string(),
                    rows: rows.len(),
                    place: here,
                    key: row.site_key.clone(),
                    outliers: ticked.len(),
                }
            }
            None => looked.push(format!(
                "{id}: {} rows, {} plain, none with a group decision of two rows after it",
                rows.len(),
                rows.iter().filter(|r| is_plain(r)).count()
            )),
        }
    }
    panic!(
        "the seeded inspection has no sub-group with a plain row and a group decision after it:\n{}",
        looked.join("\n")
    );
}

/// Open the picked sub-group and put the cursor on its plain row (its detail opens).
fn open_row(stack: &Stack, at: &Pick) {
    open_subgroup(stack, &at.category, &at.rule, &at.sub, at.rows);
    stack.click(".site-row .col-loc", &at.place);
    stack.wait_for(
        "the row's detail",
        "T.count('.site-detail-actions .pane-dispose') > 0",
    );
}

#[test]
fn a_row_and_a_group_decided_in_the_tree_save_their_review_time_and_undo_takes_it_back() {
    let stack = open_tree();
    stack.wait_reads(
        "the timer's line while nothing is open yet",
        &format!("T.text({}).trim()", support::js_str(STATE)),
        "Review timer starts when you open a group",
    );

    // One row: the cursor on it opens its group and starts the timer; six seconds of work, then
    // Confirmed in its detail.
    let at = pick(&stack);
    let (sub, row_key) = (at.sub.clone(), at.key.clone());
    open_row(&stack, &at);
    stack.wait_text(STATE, "Review timer running");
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

    // A group: Confirm all on the sub-group, every outlier ticked in (a held one stays out), nine
    // seconds of work before it.
    for _ in 0..at.outliers {
        stack.click(".site-row .col-tick input:not(:checked)", "");
    }
    stack.wait_for(
        "every tick to stick",
        &format!(
            "T.count('.site-row .col-tick input:checked') === {}",
            at.outliers
        ),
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
    stack.read_the_plan();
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
    stack.open_queue_tab();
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
    let stack = open_tree();
    let at = pick(&stack);
    let row_key = at.key.clone();
    open_row(&stack, &at);
    stack.wait_text(STATE, "Review timer running");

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
