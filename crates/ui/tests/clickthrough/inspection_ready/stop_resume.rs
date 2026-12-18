//! #1193, step A7 (the part that works today): an inspection stops at the cost checkpoint and
//! **Run what remains** is pressed at once. The plan shows with what it would run and cost, and
//! the screen never says the run is "being worked on" (#942, #947). A crash mid-inspection is
//! #1188.
//!
//! The spend limit is the pre-flight's own projection, and the recorded replies are charged a
//! large multiple of their base price (`Spend::set_price`), so the run's real spend outruns the
//! limit and the limit stops it, as a run whose spend outruns its estimate does. The harness's
//! recorded run has one piece, so it is the piece's own spend ceiling that stops it; the cost
//! panel's pause between pieces (Approve and continue) needs a run of several pieces.

use crate::full_app::INSPECTION;
use crate::support::{Seed, Stack};

/// Open the pre-flight, set the limit to the projection (to the cent, rounded up) and make every
/// reply cost enough to cross it.
fn start_a_run_the_limit_will_stop(stack: &Stack) {
    stack.open_project("Acme Portal", &INSPECTION);
    stack.propose_rules();
    stack.press_inspect();
    let projected = stack.preflight_dollars("Projected cost: about $");
    let limit = format!("{:.2}", (projected * 100.0).ceil() / 100.0);
    stack.inspect_with_limit(&limit);
    stack.wait_for(
        "the limit to be accepted",
        "!document.querySelector('#inspection-preflight .preflight-refusal')",
    );
    stack.app_server().finder.spend.set_price(500);
    stack.click("#preflight-start", "Start inspection");
}

#[test]
fn run_what_remains_at_once_after_the_cost_checkpoint_stop_shows_its_plan() {
    let stack = Stack::open_app(Seed::Inspect);
    start_a_run_the_limit_will_stop(&stack);

    // The spend limit stops the run: the incomplete banner says so and offers Run what remains.
    stack.wait_for(
        "the spend limit to stop the run",
        "T.has('.scan-incomplete-banner', 'Stopped by the spend limit')",
    );
    let banner = stack.text(".scan-incomplete-banner");
    assert!(
        banner.contains("the review stopped at its spend limit")
            && banner.contains("This inspection is incomplete"),
        "the banner says what was left: {banner}"
    );
    stack.wait_for(
        "Run what remains to be on",
        "!!document.querySelector('.scan-run-what-remains:not([disabled])')",
    );

    // Pressed at once: the plan shows, with its limit field and its Confirm, and nothing says the
    // run is being worked on.
    let before = stack.mark();
    stack.click(".scan-run-what-remains", "Run what remains");
    stack.wait_for(
        "the plan of what remains",
        "!!document.querySelector('.scan-resume-plan')",
    );
    let plan = stack.text(".scan-resume-plan");
    assert!(
        !plan.to_lowercase().contains("being worked on"),
        "the plan is refused as busy: {plan}"
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.scan-resume-refusal')"),
        "the plan carries a refusal: {plan}"
    );
    assert!(
        stack.js_bool("!!document.querySelector('.scan-resume-confirm:not([disabled])')"),
        "Confirm is on: {plan}"
    );
    assert!(
        stack.js_bool("!!document.querySelector('.scan-resume-limit')"),
        "the plan offers the spend limit to resume at"
    );
    let asked: Vec<_> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.path().ends_with("/plan") && r.path().starts_with("/api/inspections/"))
        .collect();
    assert_eq!(asked.len(), 1, "one plan was asked for: {asked:?}");
    assert!(
        !stack.page_text().to_lowercase().contains("being worked on"),
        "no screen says the run is being worked on"
    );
    stack.assert_no_model_calls();
}
