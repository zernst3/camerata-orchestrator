//! #790: an inspection opened by its id. The `moved` seed holds two inspections of the project:
//! the first run and the rerun with the moved lines (the latest). The review lanes are opened on
//! the first one, the way #419's **Open** opens it: the screen says it is read only, a decision is
//! refused by the server and nothing is written, and **Open latest** shows the latest.

use serde_json::Value;

use super::support::{self, Seed, Stack};
use super::{open_subgroup, place_of, Model};

const READ_ONLY: &str = "This is an earlier inspection. It is read only.";

/// The id of the seeded project's first (earlier) inspection, from the store's own file.
fn earlier_inspection(stack: &Stack) -> String {
    let dir = stack.data.path().join("camerata/inspections");
    for entry in std::fs::read_dir(&dir).expect("the inspections folder") {
        let path = entry.expect("an entry").path();
        if path.is_dir() || path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let file: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("json");
        let entries = file["entries"].as_array().expect("entries");
        if entries.len() == 2 {
            return entries[0]["id"].as_str().expect("an id").to_string();
        }
    }
    panic!("the moved seed holds a project with two inspections");
}

#[test]
fn an_earlier_inspection_is_read_only_and_open_latest_shows_the_latest() {
    let model = Model::load();
    let stack = Stack::open(Seed::Moved);
    let earlier = earlier_inspection(&stack);
    let latest = support::get_json(&format!("{}/review", stack.api))["run_id"]
        .as_str()
        .expect("the latest's id")
        .to_string();
    assert_ne!(earlier, latest);
    let decisions_before = support::get_json(&format!("{}/decisions", stack.api));

    // Open the earlier inspection.
    stack
        .tab
        .navigate_to(&format!("{}/?inspection={earlier}", stack.page))
        .expect("the page opens")
        .wait_until_navigated()
        .expect("the page loads");
    stack.wait_text(".review-read-only", READ_ONLY);
    stack.wait_text(".review-read-only button", "Open latest");

    // A decision on one of its rows is refused, and the screen says why.
    let rule = "SEC-NO-RAW-SQL-CONCAT-1";
    open_subgroup(
        &stack,
        "cat:injection",
        &format!("rule:{rule}"),
        &format!("sub:{rule}/0"),
        1,
    );
    stack.click(".site-row .col-loc", &place_of(&model, "sql-01"));
    stack.wait_for(
        "the detail",
        "T.count('.site-detail-actions .pane-dispose') > 0",
    );
    stack.click(".site-detail-actions .pane-dispose", "Confirmed");
    stack.wait_for(
        "the refusal on screen",
        &format!(
            "document.body.innerText.includes({})",
            support::js_str(READ_ONLY)
        ),
    );
    let page = stack.page_text();
    assert!(
        page.matches(READ_ONLY).count() >= 2,
        "the banner and the refusal both say it:\n{page}"
    );
    assert_eq!(
        support::get_json(&format!("{}/decisions", stack.api)),
        decisions_before,
        "a decision on the earlier inspection was written"
    );

    // Open latest: the banner goes and the screen reads the latest.
    stack.click(".review-read-only button", "Open latest");
    stack.wait_for(
        "the latest, without the banner",
        "T.count('.review-read-only') === 0",
    );
    let shell = support::get_json(&format!("{}/review", stack.api));
    assert_eq!(shell["run_id"], latest.as_str());
    stack.assert_no_model_calls();
}
