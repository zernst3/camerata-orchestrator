//! #913, Tier 4: on a client engagement a click on Begin investigation sends the one request and
//! the server refuses it before any model call, stage change or run. The server's sentence shows
//! under the button. The seeded project is a client engagement (set explicitly by the seed, never
//! left to a default) with one native unit of work at Intake.
//!
//! The other run controls (Re-run investigation, Update branch, Resolve with agent) are covered
//! by the real-component click tests in `crates/ui/src/cockpit/uow/tests/run_hold_click_tests.rs`
//! and by the server's route tests in `crates/server/src/client_run_hold/tests.rs`.

use super::full_app::{GOVERNED_DEVELOPMENT, INSPECTION};
use super::support::{Seed, SeededProject, Stack};
use camerata_server::client_run_hold::{notice, HeldRun, HoldCause};
use serde_json::json;

#[allow(non_upper_case_globals)]
impl Seed {
    /// The base project, a client engagement, with one native unit of work at Intake.
    pub const ClientEngagementWithUnit: Seed =
        Seed::variant("base").then(client_engagement_with_a_unit);
}

fn client_engagement_with_a_unit(project: &SeededProject) {
    let id = project.project;
    let answer = project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": true }),
    );
    assert_eq!(answer["project"]["client_engagement"], true, "{answer}");
    let unit = project.post(
        "/api/uow/native",
        &json!({
            "title": "Acme checkout fix",
            "description": "The checkout total rounds the wrong way.",
        }),
    );
    assert!(unit["uow_id"].is_string(), "{unit}");
}

#[test]
fn a_client_engagement_refuses_begin_investigation_and_starts_nothing() {
    let stack = Stack::open_app(Seed::ClientEngagementWithUnit);
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&GOVERNED_DEVELOPMENT);

    // Open the unit, then its Investigation & Refinement phase: Begin investigation shows.
    stack.click(".govdev-uow-cardmain", "");
    stack.click(".uow-phase-tab", "Investigation & Refinement");
    stack.wait_for(
        "Begin investigation to be enabled",
        "!!document.querySelector(\"[data-control='begin-investigation']:not([disabled])\")",
    );

    let before = stack.mark();
    stack.click(
        "[data-control='begin-investigation']",
        "Begin investigation",
    );
    let expected = notice(HeldRun::Investigation, HoldCause::ClientEngagement);
    stack.wait_text(
        "[data-control='run-hold-notice:begin-investigation']",
        &expected,
    );

    let sent: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(
        sent.len(),
        1,
        "the click sent the one start request and nothing else: {sent:?}"
    );
    assert!(sent[0].ends_with("/begin-investigation"), "{sent:?}");

    // The stage did not move: the button is still there and still enabled.
    stack.wait_for(
        "Begin investigation to stay",
        "!!document.querySelector(\"[data-control='begin-investigation']:not([disabled])\")",
    );
    stack.assert_no_model_calls();
}
