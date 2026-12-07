//! #673 on the whole app (#757): Settings, This project, Limits, clicked through. Open the seeded
//! project, open Settings, change Agents at once to 2, click Save limits, reload the app and see
//! the 2 kept. The server is the one in this process; no model is called.

use serde_json::Value;

use super::full_app::INSPECTION;
use super::support::{get_json, js_str, Screen, Seed, Stack};

/// Settings, as this story reads it: the Limits section has drawn its rows.
const LIMITS_ON_SETTINGS: Screen = Screen {
    tab: "Settings",
    shows: (".limits-section", "Agents at once"),
    boot_reads: &["/api/credentials", "/limits"],
};

const AGENTS_AT_ONCE: &str = "[data-control='limit-input-agents_at_once']";

/// The Agents at once row of what the server holds.
fn agents_at_once(stack: &Stack) -> Value {
    let view = get_json(&format!("{}/limits", stack.api));
    view["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|r| r["key"] == "agents_at_once"))
        .cloned()
        .unwrap_or_else(|| panic!("no agents_at_once row: {view}"))
}

fn field_value(stack: &Stack) -> String {
    stack.js_string(&format!(
        "document.querySelector({}).value",
        js_str(AGENTS_AT_ONCE)
    ))
}

#[test]
fn a_limit_changed_in_settings_is_saved_and_kept_after_a_reload() {
    let stack = Stack::open_app(Seed::Base);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    assert_eq!(agents_at_once(&stack)["value"], 3, "the default to start");
    assert_eq!(field_value(&stack), "3");

    // Change Agents at once to 2 and save.
    stack.click(".limits-view-btn", "Run limits");
    stack.type_into(AGENTS_AT_ONCE, "", "2");
    stack.click("[data-control='limits-save']", "Save limits");
    stack.wait_text(
        ".toast-msg",
        "Limits saved. They apply from the next run start.",
    );
    assert_eq!(agents_at_once(&stack)["value"], 2, "the server holds 2");

    // Reload the app: the 2 is read back from the server.
    stack.reload();
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&LIMITS_ON_SETTINGS);
    assert_eq!(field_value(&stack), "2", "the field shows the saved 2");
    assert!(
        stack.page_text().contains("Default: 3"),
        "the default is still shown beside it"
    );
    stack.assert_no_model_calls();
}
