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
use crate::support::{js_str, Seed, Stack};

/// Found by a review: the limit of a resume was typed on a very slow screen, a key every 600 ms and
/// each redraw 2.5 s late, and 1250.75 became 1255. No pre-flight stands between this field and the
/// run, so that number was sent.
fn type_a_limit_on_a_very_slow_screen_and_resume(stack: &Stack) {
    const FIELD: &str = ".scan-resume-limit";
    crate::fast_typing::make_redraws_late_by(stack, 2_500);
    // The letter at the end makes the app say that this is no amount. The page draws in order, so
    // when that line has come and gone again every redraw of an earlier key is over.
    stack.js(&format!(
        "(async () => {{ const f = document.querySelector({}); f.focus(); f.select(); \
         for (const k of '1250.75x') {{ document.execCommand('insertText', false, k); \
         await new Promise(r => setTimeout(r, 600)); }} }})()",
        js_str(FIELD)
    ));
    let refused = "!!document.querySelector('.scan-resume-plan .scan-resume-refusal')";
    stack.wait_for("the line that this is no amount", refused);
    stack
        .js("document.querySelector('.scan-resume-limit').focus(), document.execCommand('delete')");
    stack.wait_for("that line to go", &format!("!{refused}"));
    stack.wait_reads(
        "the limit as it was typed",
        &format!("document.querySelector({}).value", js_str(FIELD)),
        "1250.75",
    );
    let before = stack.mark();
    stack.click(".scan-resume-confirm", "Start: run only these parts");
    let sent = || {
        let all = stack.requests_since(before);
        all.into_iter()
            .find(|r| r.method == "POST" && r.path().ends_with("/resume"))
    };
    stack.wait_on_state(
        "the resume request",
        || sent().is_some(),
        || stack.page_text(),
    );
    let sent = sent().expect("it was sent").target;
    assert!(sent.ends_with("/resume?max_cost_usd=1250.75"), "{sent}");
}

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
    stack.press_start();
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
    type_a_limit_on_a_very_slow_screen_and_resume(&stack);
    stack.assert_no_model_calls();
}
