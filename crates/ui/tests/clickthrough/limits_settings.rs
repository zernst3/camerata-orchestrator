//! #673 on the whole app (#757): Settings, This project, Limits, clicked through. Open the seeded
//! project, open Settings, change Agents at once to 2, click Save limits, reload the app and see
//! the 2 kept. The server is the one in this process; no model is called.

use serde_json::Value;

use super::full_app::{INSPECTION, RULES};
use super::support::{get_json, js_str, Screen, Seed, Stack};

/// Settings, as this story reads it: the Limits section has drawn its rows.
const LIMITS_ON_SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".limits-section", "Agents at once"),
    boot_reads: &["/api/credentials", "/limits"],
};

const AGENTS_FIELD: &str = "[data-control='limit-input-agents_at_once']";

/// The Agents at once row of what the server holds.
fn agents_at_once(stack: &Stack) -> Value {
    let view = get_json(&format!("{}/limits", stack.api));
    view["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["key"] == "agents_at_once"))
        .cloned()
        .unwrap_or_else(|| panic!("no agents_at_once row: {view}"))
}

/// Wait until the Agents at once field shows `value`.
fn wait_field(stack: &Stack, value: &str) {
    stack.wait_reads(
        "the Agents at once field",
        &format!("document.querySelector({}).value", js_str(AGENTS_FIELD)),
        value,
    );
}

#[test]
fn a_limit_changed_in_settings_is_saved_and_kept_after_a_reload() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    assert_eq!(agents_at_once(&stack)["value"], 3, "the default to start");
    wait_field(&stack, "3");

    // Change Agents at once to 2 and save.
    stack.click(".limits-view-btn", "Run limits");
    stack.type_into(AGENTS_FIELD, "", "2");
    stack.click("[data-control='limits-save']", "Save limits");
    stack.wait_toast("Limits saved. They apply from the next run start.");
    assert_eq!(agents_at_once(&stack)["value"], 2, "the server holds 2");

    // Reload the app: the 2 is read back from the server.
    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    wait_field(&stack, "2");
    assert!(
        stack.page_text().contains("Default: 3"),
        "the default is still shown beside it"
    );
    stack.assert_no_model_calls();
}

/// Review 2 of the navigation screens: a limit that was typed and not saved is still there after a
/// look at the Rules, and says that it is not the one in use. Saved, the line goes.
#[test]
fn a_limit_that_was_not_saved_says_so_after_a_look_at_the_rules() {
    const LINE: &str = ".limits-section [data-control='form-not-saved']";
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    wait_field(&stack, "3");
    stack.type_into(AGENTS_FIELD, "", "7");
    stack.wait_text(LINE, "Not saved yet.");
    stack.open_screen(&RULES);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    wait_field(&stack, "7");
    stack.wait_text(LINE, "Not saved yet.");
    assert_eq!(agents_at_once(&stack)["value"], 3, "3 is in use");

    stack.click("[data-control='limits-save']", "Save limits");
    stack.wait_toast("Limits saved. They apply from the next run start.");
    stack.wait_for(
        "the line is gone",
        &format!("!document.querySelector({})", js_str(LINE)),
    );
    assert_eq!(agents_at_once(&stack)["value"], 7);
    stack.assert_no_model_calls();
}

/// Review 3 of the navigation screens: whoever leaves right after **Save** finds the saved value, and
/// nothing says that it is not saved.
#[test]
fn a_limit_saved_just_before_leaving_is_a_saved_one() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    wait_field(&stack, "3");
    stack.type_into(AGENTS_FIELD, "", "7");
    stack.click("[data-control='limits-save']", "Save limits");
    stack.open_screen(&RULES);
    stack.wait_toast("Limits saved. They apply from the next run start.");
    stack.open_screen(&LIMITS_ON_SETTINGS);
    wait_field(&stack, "7");
    assert!(!stack.page_text().contains("Not saved yet."));
    assert_eq!(agents_at_once(&stack)["value"], 7);
    stack.assert_no_model_calls();
}

/// Round 2 (#673): a value past its bound shows its message under the row, Save limits stays off
/// and nothing is saved. A setting nothing reads yet says when it takes effect. (The server's own
/// refusal sentence under Save is clicked through against a stub server in
/// `crates/ui/src/cockpit/settings/limits_click_tests.rs`: the form never sends a value the
/// server would refuse.)
#[test]
fn a_value_past_its_bound_is_not_saved_and_unread_settings_say_when() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);

    // Review rounds is saved but nothing reads it yet.
    stack.wait_text(
        "[data-control='limit-takes-effect-review_rounds']",
        "Takes effect when #659 lands.",
    );

    // Past its bound: the message shows under the row and Save limits is off.
    stack.click(".limits-view-btn", "Run limits");
    stack.type_into(AGENTS_FIELD, "", "2000");
    stack.wait_text(
        "[data-control='limit-error-agents_at_once']",
        "Type a whole number from 1 to",
    );
    assert!(
        stack.js_bool("document.querySelector(\"[data-control='limits-save']\").disabled"),
        "Save limits is off"
    );
    assert_eq!(agents_at_once(&stack)["value"], 3, "nothing was saved");

    // The per-tier efforts are saved now and read when the coordinator lands.
    stack.click(".limits-view-btn", "Effort");
    stack.click("[data-control='limits-automatic-effort']", "");
    stack.wait_text(
        "[data-control='limits-tier-takes-effect']",
        "Takes effect when #661 lands.",
    );
    stack.assert_no_model_calls();
}

const BUDGET_FIELD: &str = "[data-control='limit-input-batch_highlight_budget_seconds']";

/// The Batch highlight budget per file row of what the server holds.
fn batch_highlight_budget(stack: &Stack) -> Value {
    let view = get_json(&format!("{}/limits", stack.api));
    view["rows"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|r| r["key"] == "batch_highlight_budget_seconds")
        })
        .cloned()
        .unwrap_or_else(|| panic!("no batch_highlight_budget_seconds row: {view}"))
}

/// #1023 (PO ruling): Batch highlight budget per file is a Run limits row, 5 seconds by default.
/// Change it to 9, save, reload the app and see the 9 kept, read back from the server.
#[test]
fn the_batch_highlight_budget_is_saved_and_kept_after_a_reload() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    assert_eq!(batch_highlight_budget(&stack)["value"], 5, "the default");
    stack.wait_text(".limits-section", "Batch highlight budget per file");

    stack.click(".limits-view-btn", "Run limits");
    stack.type_into(BUDGET_FIELD, "", "9");
    stack.click("[data-control='limits-save']", "Save limits");
    stack.wait_text(
        ".toast-msg",
        "Limits saved. They apply from the next run start.",
    );
    assert_eq!(
        batch_highlight_budget(&stack)["value"],
        9,
        "the server holds 9"
    );

    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    stack.wait_reads(
        "the field to show the saved 9",
        &format!("document.querySelector({}).value", js_str(BUDGET_FIELD)),
        "9",
    );
    stack.assert_no_model_calls();
}
