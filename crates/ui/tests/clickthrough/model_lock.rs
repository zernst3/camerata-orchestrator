//! #1612: a project keeps the models of its first inspection. The whole app: an inspection with
//! every model row unset locks them, a change asks first (by mouse and by keyboard), the lock
//! outlives a reload and a server restart, an older saved project reads as locked and a retired
//! model refuses to start. The recorded judgments answer every model pass.

use std::path::Path;

use serde_json::{json, Value};

use super::support::*;

/// The rows an inspection calls a model for, by step key.
const ROLES: [&str; 8] = [
    "finder_model",
    "group_review",
    "duplicate_check",
    "rule_fit",
    "clone_judge",
    "audit",
    "calibration",
    "fix",
];

/// Take every stored model out of the saved projects, as a release before the lock could leave
/// them: every model row reads "(not set)".
fn no_model_stored(data_dir: &Path) {
    let file = data_dir.join("camerata/projects.json");
    let mut stores: Value =
        serde_json::from_str(&std::fs::read_to_string(&file).expect("projects.json"))
            .expect("json");
    for project in stores["projects"].as_array_mut().expect("projects") {
        let project = project.as_object_mut().expect("a project");
        for key in ["step_models", "inspection_models"] {
            project.remove(key);
        }
        if let Some(review) = project.get_mut("review").and_then(Value::as_object_mut) {
            review.retain(|key, _| !key.ends_with("_model"));
        }
    }
    std::fs::write(&file, stores.to_string()).expect("writable");
}

/// The same, with two inspections on record: the later one, on a day of its own, group reviewed
/// on another model. Both judged clones on the same one, and neither names a finder model.
fn inspected_before_the_lock(data_dir: &Path) {
    no_model_stored(data_dir);
    let dir = data_dir.join("camerata/inspections");
    for entry in std::fs::read_dir(dir).expect("the inspections folder") {
        let path = entry.expect("an entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let mut history: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("readable")).expect("json");
        let entries = history["entries"].as_array_mut().expect("the inspections");
        let mut first = entries.first().expect("an inspection").clone();
        first["started_at"] = json!("2026-11-02T09:00:00Z");
        first["report"]["provenance"]["group_review_model"] = json!("claude-opus-5");
        first["report"]["provenance"]["clone_judge_model"] = json!("claude-opus-5");
        let mut latest = first.clone();
        latest["id"] = json!("insp-later");
        latest["started_at"] = json!("2026-12-01T09:00:00Z");
        latest["report"]["run_id"] = json!("run-later");
        latest["report"]["provenance"]["group_review_model"] = json!("claude-fable-5-2");
        *entries = vec![first, latest];
        std::fs::write(&path, history.to_string()).expect("writable");
    }
}

fn select(step: &str) -> String {
    format!("#is-model-{step}")
}

/// The model rows on screen: step key and the model each shows.
fn rows_on_screen(stack: &Stack) -> Vec<(&'static str, String)> {
    ROLES
        .into_iter()
        .filter(|step| stack.js_bool(&format!("!!document.querySelector('{}')", select(step))))
        .map(|step| {
            let value = stack.js_string(&format!("T.find('{}').value", select(step)));
            (step, value)
        })
        .collect()
}

/// The lock line under a row, or nothing.
fn lock_line(stack: &Stack, step: &str) -> String {
    stack.js_string(&format!(
        "T.find('{}').closest('.inspection-settings-row')\
         .querySelector('.inspection-settings-lock')?.textContent ?? ''",
        select(step)
    ))
}

fn project(stack: &Stack) -> Value {
    get_json(&format!("{}/api/projects/active", stack.server))
}

fn open_settings(stack: &Stack) {
    stack.click_in(".pg-card", "Acme Portal", "[data-test='open-project']");
    let row = format!("!!document.querySelector('{}')", select("finder_model"));
    stack.wait_for(
        "the settings or the unfinished onboarding question",
        &format!("{row} || document.body.textContent.includes('Onboarding in progress')"),
    );
    // A finished inspection leaves a draft: the app asks before it shows the settings again.
    if !stack.js_bool(&row) {
        stack.click("button", "Start over");
        stack.wait_for("the finder model row", &row);
    }
}

/// A model the row offers other than the one it shows.
fn another_model(stack: &Stack, step: &str) -> String {
    stack.js_string(&format!(
        "[...T.find('{}').options].map(o => o.value)\
         .find(v => v.startsWith('claude-') && v !== T.find('{}').value)",
        select(step),
        select(step)
    ))
}

/// Pick `model` in a row's select, as the browser reports a mouse pick.
fn pick(stack: &Stack, step: &str, model: &str) {
    stack.js(&format!(
        "(() => {{ const s = T.find('{}'); s.value = '{model}'; \
         s.dispatchEvent(new Event('change', {{ bubbles: true }})); return s.value; }})()",
        select(step)
    ));
}

fn wait_dialog(stack: &Stack, open: bool) {
    stack.wait_for(
        if open {
            "the change dialog"
        } else {
            "the change dialog to close"
        },
        &format!("!!document.querySelector('.change-model-dialog') === {open}"),
    );
}

fn start_an_inspection(stack: &Stack) {
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    stack.click("#preflight-start", "Start inspection");
}

#[test]
fn the_first_inspection_locks_every_row_and_a_change_asks_first_across_a_restart() {
    let mut stack = Stack::open_app_with(Seed::Inspect, no_model_stored);
    open_settings(&stack);
    for (step, value) in rows_on_screen(&stack) {
        assert_eq!(value, "", "{step} starts (not set)");
        assert_eq!(lock_line(&stack, step), "", "{step}");
    }

    start_an_inspection(&stack);
    stack.wait_for(
        "the finished inspection",
        "!!document.querySelector('#review-open')",
    );

    // Every row shows the exact model and says the first inspection set it.
    stack.reload();
    open_settings(&stack);
    let saved = project(&stack);
    let set_on = saved["inspection_models"]["set_on"]
        .as_str()
        .unwrap_or_else(|| panic!("no lock was saved: {saved}"))
        .to_string();
    let line = format!("Set by the first inspection on {set_on}.");
    let locked = rows_on_screen(&stack);
    assert!(!locked.is_empty());
    for (step, value) in &locked {
        assert!(value.starts_with("claude-"), "{step} shows {value:?}");
        assert_eq!(lock_line(&stack, step), line, "{step}");
    }

    // Cancel by mouse: nothing changes.
    let old = stack.js_string(&format!("T.find('{}').value", select("group_review")));
    let new = another_model(&stack, "group_review");
    pick(&stack, "group_review", &new);
    wait_dialog(&stack, true);
    let asked = stack.text(".change-model-dialog");
    assert!(
        asked.contains("Change the model for this project?"),
        "{asked}"
    );
    stack.click("#is-change-model-cancel", "Cancel");
    wait_dialog(&stack, false);
    assert_eq!(rows_on_screen(&stack), locked);
    assert_eq!(project(&stack), saved, "Cancel saved nothing");

    // Confirm by mouse: the row, its line and the saved project change.
    pick(&stack, "group_review", &new);
    wait_dialog(&stack, true);
    stack.click("#is-change-model-confirm", "Change model");
    stack.wait_text(".inspection-settings-saved", "Saved");
    let changed = lock_line(&stack, "group_review");
    assert!(
        changed.starts_with("Changed on ") && changed.contains("Earlier inspections used "),
        "{changed}"
    );
    let saved = project(&stack);
    let changes = saved["inspection_models"]["changes"]
        .as_array()
        .expect("changes");
    assert_eq!(changes.len(), 1, "{saved}");
    assert_eq!(changes[0]["old_model"], old.as_str());
    assert_eq!(changes[0]["new_model"], new.as_str());

    // A restarted server reads the same lock and the same change.
    stack.restart_server();
    open_settings(&stack);
    assert_eq!(project(&stack), saved);
    assert_eq!(lock_line(&stack, "group_review"), changed);
    assert_eq!(
        stack.js_string(&format!("T.find('{}').value", select("group_review"))),
        new
    );
}

#[test]
fn an_older_project_reads_as_locked_changes_by_keyboard_and_a_retired_model_refuses() {
    let mut stack = Stack::open_app_with(Seed::Inspect, inspected_before_the_lock);
    open_settings(&stack);
    let finder = stack.js_string(&format!("T.find('{}').value", select("finder_model")));
    assert!(finder.starts_with("claude-"), "{finder:?}");
    // The record names no finder model, so its row may not say an inspection set it.
    assert_eq!(
        lock_line(&stack, "finder_model"),
        "The latest inspection recorded no model here. It is the built-in default."
    );
    assert_eq!(
        lock_line(&stack, "clone_judge"),
        "Set by the first inspection on 2026-11-02.",
        "both inspections agree"
    );
    assert_eq!(
        lock_line(&stack, "group_review"),
        "Taken from the inspection of 2026-12-01.",
        "only the later inspection used this model"
    );
    let lines: Vec<(&str, String)> = rows_on_screen(&stack)
        .iter()
        .map(|(step, _)| (*step, lock_line(&stack, step)))
        .collect();

    // Keyboard only: an arrow picks, the question opens on Cancel, Escape keeps the model.
    let focus_finder = format!("T.find('{}').focus()", select("finder_model"));
    let focused = "document.activeElement?.id";
    stack.js(&focus_finder);
    stack.key("ArrowDown");
    wait_dialog(&stack, true);
    stack.wait_for(
        "the focus on Cancel",
        &format!("{focused} === 'is-change-model-cancel'"),
    );
    stack.key("Escape");
    wait_dialog(&stack, false);
    stack.wait_for(
        "the focus back on the row",
        &format!("{focused} === 'is-model-finder_model'"),
    );
    assert_eq!(
        stack.js_string(&format!("T.find('{}').value", select("finder_model"))),
        finder
    );
    assert_eq!(project(&stack)["inspection_models"]["changes"], json!(null));

    // Again, and Tab to Change model, then Enter.
    stack.key("ArrowDown");
    wait_dialog(&stack, true);
    stack.wait_for(
        "the focus on Cancel",
        &format!("{focused} === 'is-change-model-cancel'"),
    );
    stack.key("Tab");
    stack.wait_for(
        "the focus on Change model",
        &format!("{focused} === 'is-change-model-confirm'"),
    );
    stack.key("Enter");
    stack.wait_text(".inspection-settings-saved", "Saved");
    let changed = lock_line(&stack, "finder_model");
    assert!(
        changed.starts_with("Changed on ") && changed.ends_with(" before."),
        "no inspection is known to have used it: {changed}"
    );
    let saved = project(&stack);
    assert_eq!(
        saved["inspection_models"]["changes"][0]["old_model"],
        finder.as_str()
    );

    // A locked model the registry no longer lists: the inspection says so and does not start.
    let answer = post_json(
        &format!("{}/step-models", stack.api),
        &json!({ "step": "finder_model", "model": "claude-retired-1", "confirmed": true }),
    );
    assert_eq!(answer.0, 200, "{answer:?}");
    stack.reload();
    open_settings(&stack);
    start_an_inspection(&stack);
    let refusal = "The inspection did not start: claude-retired-1 is no longer available. \
                   Pick another model for";
    stack.wait_for(
        "the refusal",
        &format!("document.body.textContent.includes({})", js_str(refusal)),
    );
    assert_eq!(
        project(&stack)["review"]["finder_model"],
        "claude-retired-1",
        "nothing was switched"
    );
    stack.assert_no_model_calls();

    // The saved lock keeps where each row came from across a restart. Last: a restarted server
    // reads its model list again, which this rig refuses.
    stack.restart_server();
    open_settings(&stack);
    for (step, line) in lines.iter().filter(|(step, _)| *step != "finder_model") {
        assert_eq!(&lock_line(&stack, step), line, "{step}");
    }
}
