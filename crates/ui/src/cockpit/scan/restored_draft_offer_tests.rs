//! #1188 (Inspection ready A7): the offer to **Run what remains** is on the Inspection screen
//! while the restored draft is open. After a crash the saved draft (the proposed rules) comes back
//! with the screen, and the interrupted inspection the app lost is the first thing to finish: the
//! offer used to be drawn only while no rules were proposed, so a restored draft hid it.
//!
//! The real screen (`OnboardView`, with `ScanResults` inside it) over a stub server, the way
//! `inspection_screen_tests` mounts it: once with rules proposed and an inspection the server lists
//! as interrupted, once with the rules proposed and no such inspection.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{rules_proposed, Screen};

/// The server's listing of the project's saved inspections, one of them in `status`.
async fn listing(server: &MockServer, status: &str) {
    Mock::given(method("GET"))
        .and(path("/api/inspections"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "project_id": "p1",
            "inspections": [{
                "id": "r1", "started": "2026-12-15T10:00:00Z", "repos": ["me/api"],
                "status": status, "origin": "cockpit", "remaining_parts": 6,
                "estimate_usd": 0.4, "resumable_here": true, "reasons": []
            }]
        })))
        .mount(server)
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_interrupted_inspection_is_offered_with_the_restored_draft_open() {
    let server = MockServer::start().await;
    listing(&server, "interrupted").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(700).await;
    let html = screen.html();
    assert!(
        html.contains("Inspect code against selected rules"),
        "the restored draft's results are on screen, with its Inspect button: {html}"
    );
    assert!(html.contains("saved-inspection-offer"), "{html}");
    assert!(html.contains("This inspection was interrupted"), "{html}");
    assert_eq!(html.matches("Run what remains").count(), 1, "{html}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_finished_inspection_is_not_offered_over_the_restored_draft() {
    let server = MockServer::start().await;
    listing(&server, "complete").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(700).await;
    let html = screen.html();
    assert!(!html.contains("Run what remains"), "{html}");
    assert!(!html.contains("saved-inspection-offer"), "{html}");
}
