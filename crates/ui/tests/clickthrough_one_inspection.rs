#![allow(clippy::unwrap_used, clippy::expect_used)]
//! An inspection costs money, so a project has one at a time. Clicked through on the whole-app
//! harness (#757) with the answer to **Start inspection** held back for ten seconds, as on a large
//! repository, where the server works its plan out before it answers: whoever goes to another screen
//! and back meanwhile finds the inspection being started and no way to start a second one, neither
//! then nor once it runs. A second window that asks the server all the same is refused and told
//! which inspection is there. The run is the recorded one; no model is called.
//!
//! Run it with `scripts/clickthrough.sh`.

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

use std::time::{Duration, Instant};

use support::{post_json, Screen, Seed, Stack, INSPECTION, RUN_INSPECTION};

const RULES: Screen = Screen {
    tab: "Rules",
    shows: (".h1", "Rules"),
    boot_reads: &["/repo-health"],
};

const START: &str = "/api/onboard/audit/start";
/// How long the answer to the start is held back.
const WAIT: Duration = Duration::from_secs(10);
const STOP: &str = "!!document.querySelector('[data-control=\"stop-inspection\"]')";

#[test]
#[serial_test::serial(process_env)]
fn a_start_that_waits_for_its_answer_cannot_be_pressed_a_second_time() {
    let stack = Stack::open_app(Seed::Inspect);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_preflight();
    stack.wait_for_start_on();
    // The run stays at work until the test has looked at it.
    let held = stack.app_server().finder_gate.hold();
    let before = stack.mark();
    // Long enough to go to another screen and back on a slow machine.
    stack.answer_late(START, WAIT);
    stack.press_start();
    let sent = Instant::now();
    while !stack
        .requests_since(before)
        .iter()
        .any(|r| r.path() == START)
    {
        assert!(sent.elapsed() < WAIT, "the start was not sent");
        std::thread::sleep(Duration::from_millis(20));
    }

    stack.open_screen_meanwhile(&RULES);
    stack.open_screen_meanwhile(&INSPECTION);
    stack.wait_for(
        "the button that inspects",
        &format!("!!document.querySelector({RUN_INSPECTION:?})"),
    );
    assert!(
        !stack.inspect_is_on(),
        "a second inspection can be started while the first one's start waits"
    );
    assert!(!stack.js_bool(STOP), "the answer is there already");
    stack.wait_text(".audit-thinking", "Camerata is starting the inspection");

    stack.wait_for("the run", STOP);
    assert!(!stack.inspect_is_on(), "a second inspection can be started");
    assert!(
        !stack.start_is_on(),
        "a pre-flight offers a second inspection"
    );
    let sent = stack.requests_since(before);
    let started: Vec<_> = sent.iter().filter(|r| r.path() == START).collect();
    assert_eq!(started.len(), 1);

    // The same request from another window.
    let body = serde_json::from_str(&started[0].body).expect("the request is JSON");
    let again = format!("{}{}", stack.server, started[0].target);
    let (status, refusal) = post_json(&again, &body);
    assert_eq!(status, 409, "{refusal}");
    assert!(refusal.contains("already running"), "{refusal}");
    assert!(refusal.contains("running_job"), "{refusal}");

    drop(held);
    stack.wait_for_review_reporting(|_| String::new());
    stack.assert_no_model_calls();
}
