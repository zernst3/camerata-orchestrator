//! One severity for a whole group, clicked through in the whole app: the form names every row and
//! counts what changes, one save writes it, the rows and the package have it, one undo takes it
//! back.

use serde_json::Value;

use super::framework_refs::zip_json;
use super::no_decision_lost::{go_to_the_group, on, open, row_in, Row, ALMOST_DECIDED, COVERED};
use super::support::{js_str, Stack};
use super::{finish_export, start_export, LIVE_DOCK_UNDO};

const WHY: &str = "Only staff can reach these pages.";

/// The live severity edits, oldest first.
fn severities(held: &Value) -> Vec<Value> {
    let all = held["edits"].as_array().into_iter().flatten();
    let live = |e: &&Value| e["field"] == "severity" && e["discarded_at"].is_null();
    all.filter(live).cloned().collect()
}

/// With the group in hand: `E`, `S`, wait for its rows.
fn open_the_form(stack: &Stack) {
    go_to_the_group(stack);
    stack.wait_for("the keys to arm", "T.has('.pane-keys.armed', '')");
    stack.key("e");
    stack.wait_for(
        "the wait for a letter",
        "T.has('.site-detail-chord', 'S the severity')",
    );
    stack.key("s");
    stack.wait_for(
        "the rows of the form",
        "T.count('.group-severity-rows li') > 0",
    );
}

fn choose(stack: &Stack, severity: &str) {
    let select = js_str("[data-control=\"group-severity-choice\"]");
    let chosen = stack.js_bool(&format!(
        "(() => {{ const s = document.querySelector({select}); s.value = {};\
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value !== ''; }})()",
        js_str(severity)
    ));
    assert!(chosen, "{severity} is offered");
}

#[test]
fn a_group_gets_one_severity_that_one_undo_takes_back() {
    let stack = open(ALMOST_DECIDED);
    let row = row_in(&stack, COVERED);
    let before = severities(&stack.store("edits")).len();
    let decided = on(&stack.store("decisions"), &row).len();
    open_the_form(&stack);
    let place = js_str(&row.place);
    stack.wait_for(
        "the row by name",
        &format!("T.has('.group-severity-rows li', {place})"),
    );
    choose(&stack, "low");
    stack.wait_for("what changes", "T.has('.batch-sentence', ' to low')");
    stack.type_into(".queue-reason-input", "", WHY);
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_store("the severities", "edits", |held| {
        severities(held).len() > before
    });
    stack.wait_for(
        "the form closes",
        "T.count('[data-control=\"group-severity-form\"]') === 0",
    );
    let written = severities(&stack.store("edits")).split_off(before);
    let group = written[0]["group"].as_str().expect("the tie").to_string();
    assert!(written
        .iter()
        .all(|e| e["group"] == group.as_str() && e["new"] == "low" && e["reason"] == WHY));
    assert!(written.iter().any(|e| e["key"] == row.key.as_str()));
    let now = on(&stack.store("decisions"), &row).len();
    assert_eq!(now, decided, "a severity is no decision record");

    stack.wait_for(
        "the Undo",
        &format!("T.count({}) === 1", js_str(LIVE_DOCK_UNDO)),
    );
    stack.click(LIVE_DOCK_UNDO, "Undo");
    stack.wait_for_store("the undo", "edits", |held| severities(held).len() == before);
    stack.assert_no_model_calls();
}

#[test]
fn the_package_has_the_severity_of_the_group_and_its_reason_on_each_row() {
    let stack = open(ALMOST_DECIDED);
    let before = severities(&stack.store("edits")).len();
    open_the_form(&stack);
    choose(&stack, "low");
    stack.type_into(".queue-reason-input", "", WHY);
    stack.read_the_plan();
    stack.click(".queue-prompt-commit", "");
    stack.wait_for_store("the severities", "edits", |held| {
        severities(held).len() > before
    });
    // A false positive is no problem in the package, whatever its severity.
    let decisions = stack.store("decisions");
    let shipped = |e: &&Value| {
        let key = e["key"].as_str().expect("a key").to_string();
        let row = Row {
            key,
            place: String::new(),
        };
        let last = on(&decisions, &row).pop();
        last.is_none_or(|d| d["state"] != "false_positive")
    };
    let written = severities(&stack.store("edits")).split_off(before);
    let written: Vec<&Value> = written.iter().filter(shipped).collect();
    // The one row that held the export has a severity its reviewer chose now, and the gate takes
    // that for a review of the row, as after an edit on the row itself.
    let zip = finish_export(&stack, start_export(&stack));
    let file = zip_json(&zip, "json/inspection.json");
    let rows = file["findings"].as_array().expect("findings");
    let with_it = |r: &&Value| r["severity_adjustments"] == WHY;
    let changed: Vec<&Value> = rows.iter().filter(with_it).collect();
    assert_eq!(changed.len(), written.len(), "{written:?}");
    assert!(changed.iter().all(|r| r["severity"] == "low"));
    stack.assert_no_model_calls();
}
