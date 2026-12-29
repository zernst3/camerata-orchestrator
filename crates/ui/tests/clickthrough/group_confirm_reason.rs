//! A group is confirmed without a reason, clicked through in the whole app: the plan shows first, an
//! empty field commits, the package goes out and holds the rows as confirmed. Every other decision
//! on a group is still refused without one.

use serde_json::{json, Value};

use super::framework_refs::zip_json;
use super::no_decision_lost::{
    go_to_the_group, on, open, plan_the_group, row_in, ALMOST_DECIDED, COVERED,
};
use super::support::Stack;
use super::{finish_export, start_export};

const FIELD: &str = ".queue-reason-prompt .queue-reason-input";

fn records(held: &Value) -> usize {
    held["decisions"].as_array().map_or(0, Vec::len)
}

/// Whether the reason field is empty, has the keyboard and says `words`.
fn empty_field(words: &str) -> String {
    format!(
        "(() => {{ const f = document.querySelector('{FIELD}');\
         return !!f && f === document.activeElement && f.value === ''\
         && f.placeholder === '{words}'; }})()"
    )
}

#[test]
fn a_group_is_confirmed_with_an_empty_field_and_exported() {
    let stack = open(ALMOST_DECIDED);
    let held = stack.gate_held().pop().expect("the undecided row");
    let key = held["key"].as_str().expect("a key").to_string();
    let before = records(&stack.store("decisions"));
    go_to_the_group(&stack);
    plan_the_group(&stack);
    stack.wait_for(
        "the empty field",
        &empty_field("note for your own record (optional)"),
    );

    // An Enter that is still held down from opening the form is no answer to the plan.
    stack.js(&format!(
        "for (let i = 0; i < 5; i++) document.querySelector('{FIELD}').dispatchEvent(\
         new KeyboardEvent('keydown', {{ key: 'Enter', bubbles: true, cancelable: true, repeat: true }}))"
    ));
    stack.wait_frames(60);
    assert_eq!(records(&stack.store("decisions")), before);
    assert!(stack.js_bool("T.has('.batch-sentence', 'This writes')"));

    stack.key("Enter");
    stack.wait_for_store("the group decision", "decisions", |held| {
        records(held) > before
    });
    stack.wait_for("the form closes", "T.count('.batch-sentence') === 0");
    let mut row = row_in(&stack, COVERED);
    row.key = key;
    let last = on(&stack.store("decisions"), &row).pop().expect("a record");
    assert_eq!(last["state"], "confirmed", "{last}");
    assert_eq!(last["reason"], "", "{last}");
    let id = last["inherited_from"].clone();
    assert!(id.is_string(), "the group decided it: {last}");

    let zip = finish_export(&stack, start_export(&stack));
    let file = zip_json(&zip, "json/decisions.json");
    let all = file["decisions"].as_array().expect("records");
    let of_the_group = |d: &&Value| d["id"] == id || d["inherited_from"] == id;
    let written: Vec<&Value> = all.iter().filter(of_the_group).collect();
    assert!(written.len() > 1, "the group and its rows");
    assert!(written.iter().all(|d| d["has_reason"] == json!(false)));
    let rows = zip_json(&zip, "json/inspection.json");
    let rows = rows["findings"].as_array().expect("findings");
    let place = |r: &&Value| r["path"] == COVERED && r["line"] == held["line"];
    let shipped = rows.iter().find(place).expect("the row");
    let label = shipped["disposition_label"].as_str().expect("a label");
    assert!(label.starts_with("Confirmed by the reviewer"), "{label}");
    stack.assert_no_model_calls();
}

/// Press **Commit** with nothing typed: the form stays, says why, and nothing is stored.
fn refuses_an_empty_field(stack: &Stack, button: &str, words: &str) {
    let before = records(&stack.store("decisions"));
    go_to_the_group(stack);
    stack.click(".node-actions .pane-dispose", button);
    stack.wait_for("the plan", "T.has('.batch-sentence', 'This writes')");
    stack.wait_for("the empty field", &empty_field(words));
    stack.click(".queue-prompt-commit", "");
    stack.wait_for(
        "the refusal",
        "T.has('.queue-reason-prompt .batch-error', 'This decision needs a reason.')",
    );
    assert_eq!(records(&stack.store("decisions")), before, "{button}");
    stack.click(".queue-prompt-cancel", "Cancel");
    stack.wait_for("the form closes", "T.count('.batch-sentence') === 0");
}

#[test]
fn ignore_and_false_positive_on_a_group_still_need_a_reason() {
    let stack = open(ALMOST_DECIDED);
    let client = "why (the client reads this)";
    refuses_an_empty_field(&stack, "Ignore all", client);
    refuses_an_empty_field(&stack, "False positive all", client);
    refuses_an_empty_field(&stack, "Tech debt all", "why (for your own record)");
    stack.assert_no_model_calls();
}
