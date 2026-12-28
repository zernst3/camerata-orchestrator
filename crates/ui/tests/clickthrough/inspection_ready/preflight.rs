//! #1193, step A6: the estimate and the pre-flight, before Start. The operator proposes rules,
//! reads the cost estimate, presses **Inspect code against selected rules** and reads the
//! pre-flight: the figures, the Spend limit line, and every reason Start would refuse, each shown
//! before Start is pressed, with Start switched off while a refusal stands.
//!
//! Nothing is started: the test ends with no inspection job and no model call.

use crate::full_app::INSPECTION;
use crate::support::{Seed, Stack, PREFLIGHT_START};

/// Whether Start is switched off on the pre-flight.
fn start_is_off(stack: &Stack) -> bool {
    stack.js_bool(&format!(
        "document.querySelector('{PREFLIGHT_START}').disabled"
    ))
}

#[test]
fn the_preflight_shows_the_estimate_the_spend_limit_and_every_refusal_before_start() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    let before = stack.mark();
    stack.propose_rules();

    // The cost estimate is on the screen before anything is pressed.
    stack.wait_for(
        "the cost estimate",
        "T.has('#inspection-estimate, .audit-cost', 'about $')",
    );
    let estimate = stack.page_text();
    assert!(
        estimate.to_lowercase().contains("estimated cost"),
        "the estimate says what it is: {estimate}"
    );

    // The pre-flight: the figures, no limit set, nothing refused, Start on.
    stack.press_inspect();
    let lines = stack.preflight_figures();
    assert!(lines.iter().any(|l| l.starts_with("Lines: ")), "{lines:?}");
    assert!(
        lines.iter().any(|l| l.starts_with("Files admitted: ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("acme/portal: ") && l.contains("files admitted")),
        "{lines:?}"
    );
    let projected = stack.preflight_dollars("Projected cost: about $");
    assert!(projected > 0.0, "a projected cost: {lines:?}");
    assert!(lines.iter().any(|l| l == "Spend limit: none"), "{lines:?}");
    assert!(
        stack.js_bool("T.has('#inspection-preflight .preflight-warnings', 'Warnings: none')"),
        "no warnings"
    );
    assert!(
        !stack.js_bool("T.count('#inspection-preflight .preflight-refusal') > 0"),
        "nothing is refused"
    );
    assert!(!start_is_off(&stack), "Start is on");

    // A spend limit above the projection: the pre-flight says it in its Spend limit line.
    let enough = format!("{:.2}", (projected * 2.0).ceil());
    stack.inspect_with_limit(&enough);
    assert!(
        stack
            .preflight_figures()
            .iter()
            .any(|l| l == &format!("Spend limit: ${enough}")),
        "the Spend limit line follows the field: {:?}",
        stack.preflight_figures()
    );
    assert!(
        !start_is_off(&stack),
        "Start is on under a limit that covers it"
    );

    // A spend limit under the projection is refused before Start, with the reason, and Start is
    // switched off.
    stack.inspect_with_limit("0.01");
    stack.wait_for(
        "the refusal",
        "T.has('#inspection-preflight .preflight-refusal', 'Raise the spend limit')",
    );
    assert!(
        stack
            .text("#inspection-preflight .preflight-refusal")
            .contains("This inspection did not start"),
        "{}",
        stack.text("#inspection-preflight .preflight-refusal")
    );
    assert!(
        start_is_off(&stack),
        "Start is off while the limit is refused"
    );
    assert!(stack
        .preflight_figures()
        .iter()
        .any(|l| l == "Spend limit: $0.01"));

    // A client engagement with no limit is refused for the missing limit, in plain words.
    stack.click("#preflight-back", "Back");
    stack.wait_for(
        "the pre-flight to close",
        "!document.querySelector('#inspection-preflight')",
    );
    stack.open_settings();
    stack.click("#client-engagement-toggle", "");
    stack.wait_for(
        "the engagement to be on",
        "document.querySelector('#client-engagement-toggle').checked && \
         T.has('.client-engagement-editor', 'On. Client work runs only')",
    );
    stack.close_settings();
    stack.set_spend_limit("");
    stack.press_inspect();
    stack.wait_for(
        "the refusal for no limit",
        "T.has('#inspection-preflight .preflight-refusal', 'it needs a spend limit')",
    );
    assert!(
        start_is_off(&stack),
        "Start is off with no limit on a client inspection"
    );
    assert!(
        stack
            .preflight_figures()
            .iter()
            .any(|l| l == "Spend limit: none"),
        "{:?}",
        stack.preflight_figures()
    );

    // An exclusion that matches no file is refused before Start, naming the pattern.
    stack.click("#preflight-back", "Back");
    stack.open_settings();
    stack.enter("#scan-exclusions-text", "portal/no-such-folder/**");
    stack.click("#scan-exclusions-save", "Save list");
    stack.wait_for(
        "the exclusion to be saved",
        "T.has('.scan-exclusions-editor .review-settings-bad', 'matches no file')",
    );
    stack.close_settings();
    stack.press_inspect_button();
    stack.wait_for(
        "the pre-flight's own refusal",
        "T.has('#inspection-preflight .preflight-failed', 'Excluded by agreement')",
    );
    let failed = stack.text("#inspection-preflight .preflight-failed");
    assert!(
        failed.contains("Excluded by agreement holds a pattern that matches no file")
            && failed.contains("portal/no-such-folder/**"),
        "the pre-flight names the pattern: {failed}"
    );

    // Nothing was started: no job, no model.
    let started = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/audit/start")
        .count();
    assert_eq!(started, 0, "no inspection was started");
    stack.assert_no_model_calls();
}
