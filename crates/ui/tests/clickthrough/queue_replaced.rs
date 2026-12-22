//! #1007, clicked through in the whole app: a decision made in the Queue table on a row with a
//! stale decision waiting names the stale one in its record, and the table's undo bar says so.
//!
//! The `Moved` seed's second run moved `sql-03`, whose Confirmed of the first run now waits on the
//! moved row as a stale decision. Its latest inspection is saved as the project's draft, so the
//! results screen's Queue table shows the second run's rows. The bulk count ("N of them replace an
//! earlier decision.") is proved on the real component in `replaced_note_tests.rs`; here the one
//! row goes through the whole write path (the table, the write-through bridge, the server's link).

use serde_json::{json, Value};

use super::support::{js_str, Seed, SeededProject, Stack};

/// The rule of the moved rows in the `Moved` seed.
const SQL_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";

/// The file of `sql-03`, the moved row with the stale Confirmed.
const MOVED_FILE: &str = "src/orders/search.rs";

/// The reason the stale decision of the `Moved` seed carries.
const STALE_REASON: &str = "the status comes straight from the query string";

/// The seed: the moved project, with its latest inspection saved as the draft the results screen
/// opens.
const MOVED_QUEUE: Seed = Seed::Moved.then(save_the_latest_inspection);

/// The report of the seeded project's latest inspection.
pub fn latest_inspection(project: &SeededProject) -> Value {
    let dir = project.data.join("seed/camerata/inspections");
    let file = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("cannot list {}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|x| x == "json"))
        .unwrap_or_else(|| panic!("no inspection file in {}", dir.display()));
    let text = std::fs::read_to_string(&file).expect("the inspection file");
    let stored: Value = serde_json::from_str(&text).expect("the inspection file is JSON");
    stored["entries"]
        .as_array()
        .and_then(|e| e.last())
        .map(|e| e["report"].clone())
        .expect("the latest inspection")
}

fn save_the_latest_inspection(project: &SeededProject) {
    let report = latest_inspection(project);
    project.post(
        "/api/onboard/draft",
        &json!({ "scan": report, "audit": report }),
    );
}

#[test]
fn a_queue_decision_on_a_moved_row_says_it_replaces_an_earlier_decision() {
    let stack = Stack::open_app(MOVED_QUEUE);
    stack.click("[data-test='open-project']", "");
    stack.click("button", "Continue where you left off");
    stack.wait_for(
        "the Queue tab",
        "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
    );
    stack.click(".kind-tab", "Queue");
    stack.wait_for(
        "the SQL rule's header",
        &format!("T.count('.queue-hdr[data-rule={}]') > 0", js_str(SQL_RULE)),
    );
    // Open the rule's group, then the moved row's file, then put the cursor on the row.
    stack.click_in("tr.chorale-group-header", SQL_RULE, ".chorale-group-toggle");
    stack.wait_for(
        "the moved row's file",
        &format!(
            "T.all('tr.chorale-group-header').some(e => e.textContent.includes({}))",
            js_str(MOVED_FILE)
        ),
    );
    stack.click_in(
        "tr.chorale-group-header",
        MOVED_FILE,
        ".chorale-group-toggle",
    );
    stack.wait_for(
        "the moved row",
        &format!(
            "T.all('.queue-split-table tbody tr:not(.chorale-group-header)').some(e => e.textContent.includes({}))",
            js_str("search.rs")
        ),
    );
    let stale = stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .iter()
        .rev()
        .find(|d| d["reason"] == STALE_REASON)
        .cloned()
        .expect("the seed's stale decision");
    let before = stack.store("decisions")["decisions"]
        .as_array()
        .expect("decisions")
        .len();
    stack.click_in(
        ".queue-split-table tbody tr:not(.chorale-group-header)",
        "search.rs",
        "td:nth-child(3)",
    );
    stack.click(".pane-dispose", "Confirmed");

    stack.wait_for(
        "the undo bar to say the decision replaced an earlier one",
        &format!(
            "T.has('.pane-undo-msg', {})",
            js_str("Confirmed 1 finding. It replaces an earlier decision.")
        ),
    );
    let decisions = stack.store("decisions");
    let all = decisions["decisions"].as_array().expect("decisions");
    assert_eq!(all.len(), before + 1, "one record was written");
    let fresh = all.last().expect("the new record");
    assert_eq!(fresh["state"], "confirmed", "{fresh}");
    assert_eq!(fresh["replaces"], stale["id"], "{fresh}");
    stack.assert_no_model_calls();
}
