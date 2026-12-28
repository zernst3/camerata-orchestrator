//! #1188 (Inspection ready A7): the offer to **Run what remains** is on the Inspection screen
//! while the restored draft is open. After a crash the saved draft (the proposed rules) comes back
//! with the screen, and the interrupted inspection the app lost is the first thing to finish: the
//! offer used to be drawn only while no rules were proposed, so a restored draft hid it.
//!
//! The real screen (`OnboardView`, with `ScanResults` inside it) over a stub server, the way
//! `inspection_screen_tests` mounts it: once with rules proposed and an inspection the server lists
//! as interrupted, once with the rules proposed and no such inspection.

use std::time::Duration;

use dioxus::prelude::*;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::inspection_screen_tests::{rules_proposed, Screen};
use crate::click_harness::no_draft_saved;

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
    no_draft_saved(&server).await;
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
    no_draft_saved(&server).await;
    listing(&server, "complete").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(700).await;
    let html = screen.html();
    assert!(!html.contains("Run what remains"), "{html}");
    assert!(!html.contains("saved-inspection-offer"), "{html}");
}

/// The Inspection screen with rules proposed and a job running (`job-9`).
fn running_inspection() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(Some(super::inspection_screen_tests::the_report())));
    use_context_provider(|| Signal::new(crate::cockpit::CockpitView::Stories));
    let jobs = use_context_provider(super::AuditJobs::default);
    let folder = super::use_app_folder();
    use_hook(|| jobs.keep(super::AuditJob::new(&folder, "", "job-9")));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    rsx! { super::OnboardView { connection: None } }
}

/// "Stop scan" reads "Stop inspection" wherever the operator sees it (#1188, one word per
/// concept): the button while the inspection works.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_stop_button_of_a_running_inspection_reads_stop_inspection() {
    let server = MockServer::start().await;
    no_draft_saved(&server).await;
    super::inspection_screen_tests::mount_job_of(&server, "", "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(running_inspection);
    screen.pump(1_500).await;
    let html = screen.html();
    assert!(
        html.contains("btn-stop"),
        "a running inspection has its Stop button: {html}"
    );
    assert!(html.contains("Stop inspection"), "{html}");
    assert!(!html.contains("Stop scan"), "{html}");
}

/// A restored draft whose last result is an incomplete one (a failed pass, saved as run `r1`).
async fn draft_with_an_incomplete_result(server: &MockServer) {
    late_draft_with_an_incomplete_result(server, Duration::ZERO).await;
}

/// The same, answered `late`.
async fn late_draft_with_an_incomplete_result(server: &MockServer, late: Duration) {
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(late)
                .set_body_json(json!({
                    "scan": {
                        "repos": ["me/api"], "files_scanned": 1, "findings": [],
                        "proposed_rules": [], "gated": false
                    },
                    "audit": {
                        "repos": ["me/api"], "files_scanned": 1, "findings": [],
                        "proposed_rules": [], "gated": false, "run_id": "r1",
                        "failed_passes": [{
                            "repo": "me/api", "pass": "fix-specific generation",
                            "reason": "the run stopped", "class": "spend_limit"
                        }]
                    }
                })),
        )
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"ok": true})))
        .mount(server)
        .await;
}

/// One button to finish an inspection, not two (#1188): the incomplete result on screen carries
/// its own **Run what remains**, so the saved inspections panel, which lists the same run as
/// interrupted, does not draw a second one beside it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_incomplete_result_on_screen_and_an_unfinished_saved_run_draw_one_run_what_remains() {
    let server = MockServer::start().await;
    listing(&server, "interrupted").await;
    draft_with_an_incomplete_result(&server).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(1_500).await;
    let html = screen.html();
    assert!(
        html.contains("Inspect code against selected rules"),
        "the restored draft is open: {html}"
    );
    assert!(
        html.contains("the run stopped") || html.contains("fix-specific generation"),
        "the incomplete result is on screen: {html}"
    );
    assert_eq!(
        html.matches("scan-run-what-remains").count(),
        1,
        "exactly one Run what remains button: {html}"
    );
}

/// The offer is there before the restored draft is read, and its result then takes the offer's
/// place, with its own **Run what remains**. A press on the first one brought its plan to a place
/// that was gone, and nothing happened on the screen.
async fn the_plan_is_on_screen_after_the_result_came(plan_late: Duration) {
    let server = MockServer::start().await;
    listing(&server, "interrupted").await;
    late_draft_with_an_incomplete_result(&server, Duration::from_secs(3)).await;
    Mock::given(method("GET"))
        .and(path("/api/inspections/r1/plan"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(plan_late)
                .set_body_json(json!({"text": "Two parts remain."})),
        )
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    until(&mut screen, "saved-inspection-offer").await;
    screen.click_control(super::banners_panels::RUN_WHAT_REMAINS_CONTROL);
    let html = until(&mut screen, "the run stopped").await;
    assert!(!html.contains("saved-inspection-offer"), "{html}");
    let html = until(&mut screen, "Two parts remain.").await;
    assert_eq!(html.matches("scan-resume-confirm").count(), 1, "{html}");
}

/// Let the screen work until it says `words`.
async fn until(screen: &mut Screen, words: &str) -> String {
    let limit = tokio::time::Instant::now() + Duration::from_secs(60);
    loop {
        let html = screen.html();
        if html.contains(words) {
            return html;
        }
        assert!(
            tokio::time::Instant::now() < limit,
            "never said {words}: {html}"
        );
        screen.pump(20).await;
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_plan_asked_for_before_the_result_came_is_shown_under_it() {
    the_plan_is_on_screen_after_the_result_came(Duration::ZERO).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_plan_that_comes_after_the_result_is_shown_under_it() {
    the_plan_is_on_screen_after_the_result_came(Duration::from_secs(5)).await;
}

/// After a Stop the worker still holds the run's lock for a moment, so the first listing shows the
/// run as live; the screen reads the list again and draws the offer once the run lists as
/// interrupted, in the same session, with no restart (#1188).
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_that_lists_as_live_is_offered_once_it_lists_as_interrupted() {
    let server = MockServer::start().await;
    no_draft_saved(&server).await;
    let body = |status: &str| {
        json!({
            "project_id": "p1",
            "inspections": [{
                "id": "r1", "started": "2026-12-15T10:00:00Z", "repos": ["me/api"],
                "status": status, "origin": "cockpit", "remaining_parts": 6,
                "estimate_usd": 0.4, "resumable_here": false, "reasons": ["a process works on it"]
            }]
        })
    };
    // The first listing: the worker has not let go of the lock yet.
    Mock::given(method("GET"))
        .and(path("/api/inspections"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body("live")))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let mut interrupted = body("interrupted");
    interrupted["inspections"][0]["resumable_here"] = json!(true);
    interrupted["inspections"][0]["reasons"] = json!([]);
    Mock::given(method("GET"))
        .and(path("/api/inspections"))
        .respond_with(ResponseTemplate::new(200).set_body_json(interrupted))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(rules_proposed);
    screen.pump(300).await;
    assert!(
        !screen.html().contains("Run what remains"),
        "no offer while the run lists as live"
    );
    screen.pump(3_500).await;
    let html = screen.html();
    assert_eq!(
        html.matches("Run what remains").count(),
        1,
        "the offer is drawn once the run lists as interrupted: {html}"
    );
}

/// The server crashes under a running inspection and the app, which stays open, starts another:
/// the new server does not know the job and lists the run as interrupted. The way to go on is then
/// on the same screen, over the open rules, with no restart and no **Set up a new inspection**.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_server_that_came_back_without_the_job_brings_the_offer_to_the_open_screen() {
    let server = MockServer::start().await;
    no_draft_saved(&server).await;
    super::inspection_screen_tests::mount_job_of(&server, "", "running").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = Screen::mount(running_inspection);
    screen.pump(2_000).await;
    let html = screen.html();
    assert!(html.contains("Stop inspection"), "it runs: {html}");
    assert!(!html.contains("saved-inspection-offer"), "{html}");

    server.reset().await;
    no_draft_saved(&server).await;
    listing(&server, "interrupted").await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/audit/job/job-9"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!(null)))
        .mount(&server)
        .await;
    screen.pump(4_000).await;
    let html = screen.html();
    assert!(html.contains("The scan is no longer running"), "{html}");
    assert!(html.contains("This inspection was interrupted"), "{html}");
    assert_eq!(html.matches("saved-inspection-offer").count(), 1, "{html}");
    assert!(
        html.contains("Inspect code against selected rules"),
        "the rules are still open: {html}"
    );
}
