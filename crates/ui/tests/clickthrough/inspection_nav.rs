//! What opens over the Inspection page and how one gets back (#1520), clicked through in the whole
//! app.

use super::support::{js_str, Seed, Stack, INSPECTION, RULES, SETTINGS_SHOW};

const GEAR: &str = "#inspection-settings-gear";
const LIMIT: &str = "#inspection-spend-limit";

fn wait_focus(stack: &Stack, what: &str, selector: &str) {
    stack.wait_for(
        what,
        &format!(
            "document.activeElement === document.querySelector({})",
            js_str(selector)
        ),
    );
}

/// The keyboard alone: Enter opens, Tab stays inside, Esc closes and the way in has the keyboard.
/// Then the ways that lead to one part of the settings.
#[test]
fn overlays_open_and_return_focus() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.wait_for(
        "the gear to be on",
        &format!("document.querySelector('{GEAR}:not([disabled])') !== null"),
    );
    stack.js(&format!("document.querySelector('{GEAR}').focus()"));
    stack.key("Enter");
    stack.wait_settings();
    wait_focus(&stack, "the keyboard in the frame", "#overlay-panel");
    let inside = format!(
        "document.querySelector({}).contains(document.activeElement)",
        js_str(SETTINGS_SHOW)
    );
    // Tab from the last stop comes in again at the first.
    stack.js("document.querySelector('#overlay-back').focus()");
    stack.key("Tab");
    wait_focus(&stack, "Tab to come in again", "#overlay-panel");
    stack.key("Tab");
    stack.wait_for("Tab to stay inside", &inside);
    stack.key("Escape");
    wait_focus(&stack, "Esc to give the keyboard back", GEAR);
    stack.wait_for(
        "the settings closed",
        &format!("T.count({}) === 0", js_str(SETTINGS_SHOW)),
    );
    stack.wait_screen_name("Inspection");

    // The line on the page leads to the choices of this run.
    stack.set_spend_limit("0.01");
    // A start that the limit refuses leads to the limit itself.
    stack.press_inspect();
    stack.click("#preflight-open-setting", "Change the spend limit");
    stack.wait_settings();
    wait_focus(&stack, "the keyboard in the limit", LIMIT);
    stack.close_settings();
    wait_focus(
        &stack,
        "the keyboard back on the link",
        "#preflight-open-setting",
    );
    stack.assert_no_model_calls();
}

/// The movement a screen came in with.
const MOVED: &str = "getComputedStyle(document.querySelector('#console-page')).animationName";

/// With motion on every press still lands: a screen slides in from the side it lies on, and the
/// overlay appears. With less motion asked for nothing moves.
#[test]
fn motion_on_still_lands() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.wait_reads("no movement as the system asks", MOVED, "none");
    stack.with_motion();
    stack.go_to_menu();
    stack.wait_reads("the menu to come in from the left", MOVED, "nav-from-left");
    stack.open_screen(&RULES);
    stack.wait_reads("Rules to come in from the right", MOVED, "nav-from-right");
    stack.go_to_menu();
    stack.open_screen(&INSPECTION);
    stack.open_settings();
    stack.wait_reads(
        "the overlay to appear",
        "getComputedStyle(document.querySelector('#overlay-panel')).animationName",
        "nav-rise",
    );
    stack.close_settings();
    stack.assert_no_model_calls();
}
