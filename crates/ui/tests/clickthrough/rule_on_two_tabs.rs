//! A rule whose results stand on more than one tab of an inspection's result: the screen says in
//! plain words what that means for the numbers, that it is a fault of the app worth reporting, and
//! copies the rule with its tabs.

use serde_json::{json, Value};

use super::full_app::INSPECTION;
use super::support::{Seed, Stack};

/// The report with one more row of its first rule, of a kind that another tab lists.
fn put_a_rule_on_two_tabs(report: &mut Value) {
    let Some(findings) = report["findings"].as_array_mut() else {
        return;
    };
    let Some(mut again) = findings
        .iter()
        .find(|f| f["kind"]["kind"] == "defect" || f["kind"] == "defect")
        .cloned()
    else {
        return;
    };
    let not_assessed = json!({
        "kind": "not_assessed", "reason": "tool_failed", "reason_detail": "the tool stopped"
    });
    if again["kind"].is_object() {
        again["kind"] = not_assessed;
    } else {
        for (key, value) in not_assessed.as_object().unwrap() {
            again[key] = value.clone();
        }
    }
    again["severity"] = json!("info");
    findings.push(again);
}

#[test]
fn a_rule_on_two_tabs_is_explained_in_plain_words() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    stack.wait_for_start_on();
    stack.app_server().change_reports(put_a_rule_on_two_tabs);
    stack.press_start();
    stack.wait_text(
        ".kind-conflict-banner",
        "1 rule is listed on more than one tab",
    );
    let note = stack.text(".kind-conflict-banner");
    assert!(note.contains("the numbers of results are right"), "{note}");
    assert!(note.contains("a fault of Camerata"), "{note}");
    assert!(note.contains("worth reporting"), "{note}");
    stack.click("[data-test='kind-conflict-copy']", "Copy for a report");
    stack.wait_text(".kind-conflict-actions", "Copied the rules and their tabs.");
    for technical in ["Pipeline bug", "kind surface", "emission"] {
        assert!(!note.contains(technical), "{technical:?} is on it: {note}");
    }
    stack.assert_no_model_calls();
}
