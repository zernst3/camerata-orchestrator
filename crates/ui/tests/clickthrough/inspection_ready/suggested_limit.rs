//! #1193, step A6: the spend limit the pre-flight itself suggests must be one the pre-flight
//! accepts. The operator reads "Suggested spend limit" on the pre-flight, types that figure into
//! the Spend limit field, and expects to be able to start.
//!
//! Kept in its own file because it holds one bug down: before #1202 was fixed the pre-flight
//! suggested a limit under its projection, then refused that limit as under the projection.

use crate::full_app::{INSPECTION, SETTINGS};
use crate::support::{js_str, Seed, Stack};

#[test]
fn the_spend_limit_the_preflight_suggests_is_accepted_by_the_preflight() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();

    let suggested = stack.preflight_dollars("Suggested spend limit: $");
    stack.inspect_with_limit(&format!("{suggested:.2}"));
    stack.wait_for(
        "the Spend limit line",
        &format!(
            "T.has('#inspection-preflight .preflight-figures', {})",
            js_str(&format!("Spend limit: ${suggested:.2}"))
        ),
    );
    assert!(
        !stack.js_bool("T.count('#inspection-preflight .preflight-refusal') > 0"),
        "the pre-flight refuses the limit it suggested: {}",
        stack.text("#inspection-preflight")
    );
    assert!(stack.start_is_on(), "Start is on under the suggested limit");
}

/// Found by the first full click-through: after a look at another screen the field was empty and the
/// inspection had no limit, without a word.
#[test]
fn the_spend_limit_is_still_there_after_a_look_at_another_screen() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    // The field comes up with the proposed rules, and they are still there on the way back.
    stack.propose_rules();
    stack.set_spend_limit("35");
    stack.open_screen(&SETTINGS);
    stack.open_screen(&INSPECTION);
    stack.wait_text(".this-run-line", "spend limit $35");
    stack.change_this_run(|| {
        stack.wait_for(
            "the spend limit",
            "document.querySelector('#inspection-spend-limit')?.value === '35'",
        );
    });
    stack.press_inspect();
    assert!(
        stack
            .preflight_figures()
            .iter()
            .any(|line| line == "Spend limit: $35.00"),
        "{:?}",
        stack.preflight_figures()
    );
}
