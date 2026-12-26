//! #1007, clicked through in the whole app: a decision made on a row with a stale decision waiting
//! names the stale one in its record, and the undo bar says so.
//!
//! The `Moved` seed's second run moved `sql-03`, whose Confirmed of the first run now waits on the
//! moved row as a stale decision. Its latest inspection is saved as the project's draft, which the
//! results screen opens.

use serde_json::{json, Value};

use super::one_table::reach;
use super::support::{self, js_str, Seed, SeededProject, Stack};
use super::{node_path_of, open_subgroup};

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
        &project.draft_path(),
        &json!({ "scan": report, "audit": report }),
    );
}

#[test]
fn a_decision_on_a_moved_row_says_it_replaces_an_earlier_decision() {
    let stack = Stack::open_app(MOVED_QUEUE);
    reach(&stack);
    let records = |stack: &Stack| {
        stack.store("decisions")["decisions"]
            .as_array()
            .expect("decisions")
            .clone()
    };
    let before = records(&stack);
    let stale = before
        .iter()
        .rev()
        .find(|d| d["reason"] == STALE_REASON)
        .cloned()
        .expect("the seed's stale decision");
    // Search for the moved row's file, and open its groups.
    let tree = support::get_json(&format!("{}/review/tree", stack.api));
    let sub = format!("sub:{SQL_RULE}/");
    let line = tree["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["id"].as_str().filter(|id| id.starts_with(&sub)))
        .flat_map(|id| {
            let page =
                support::get_json(&format!("{}/review/sites?node={id}&limit=500", stack.api));
            page["rows"].as_array().expect("rows").clone()
        })
        .find(|r| r["path"] == MOVED_FILE && !r["stale_decision"].is_null())
        .and_then(|r| r["line"].as_u64())
        .expect("the moved row with its stale decision");
    let (category, rule, sub, rows) = node_path_of(&stack, SQL_RULE, MOVED_FILE, line);
    open_subgroup(&stack, &category, &rule, &sub, rows);
    stack.click(".site-row .col-loc", &format!("{MOVED_FILE}:{line}"));
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");

    stack.wait_for(
        "the undo bar to say the decision replaced an earlier one",
        &format!(
            "T.has('.tree-undo-dock .pane-undo-msg', {})",
            js_str("1 row confirmed. It replaces the earlier Confirmed")
        ),
    );
    let all = records(&stack);
    assert_eq!(all.len(), before.len() + 1, "one record was written");
    let fresh = all.last().expect("the new record");
    assert_eq!(fresh["state"], "confirmed", "{fresh}");
    assert_eq!(fresh["replaces"], stale["id"], "{fresh}");
    stack.assert_no_model_calls();
}
