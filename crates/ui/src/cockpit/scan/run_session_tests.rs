//! A run goes on while the Inspection screen is not there (story B2 of the navigation plan): the
//! results are taken down by another screen and mounted again, over the whole cockpit and a
//! stand-in server whose job the test moves on meanwhile.

use serde_json::json;

use super::inspection_screen_tests::{tag_of, Screen};
use super::job_of_project_tests::{
    go_to, scan, shows, start_in_p1, started_in_p1, until, Camerata, REPORT, START, STOP,
};
use super::SUMMARY_OVERRIDE;

/// Another screen of the project, from which nothing of the inspection is drawn.
async fn leave(screen: &mut Screen) {
    go_to(screen, "rules").await;
    until(screen, "another screen", |html| {
        html.contains("open-p1") && !html.contains(START)
    })
    .await;
}

/// Back to the Inspection screen, with no more time than it takes to draw it.
async fn come_back(screen: &mut Screen) {
    go_to(screen, "inspection").await;
    until(screen, "the rules of p1", |html| html.contains(START)).await;
}

/// Pump until the server was asked `more` times where the job stands.
async fn asked_again(screen: &mut Screen, own: &Camerata, more: usize) {
    let before = own.state().asked;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(12);
    while own.state().asked < before + more {
        assert!(
            tokio::time::Instant::now() < deadline,
            "nobody asks for the run while another screen shows"
        );
        screen.pump(50).await;
    }
    screen.pump(50).await;
}

pub(super) fn paused_at_its_limit() -> serde_json::Value {
    json!({
        "approved_usd": 5.0, "spent_usd": 4.2, "projected_usd": 9.5, "pieces_done": 5,
        "pieces_left": 2, "stopped": true, "new_estimate_usd": 9.5, "difference_usd": 4.5,
        "stopped_before": "agent finder", "reserve_usd": 0.5,
    })
}

/// The progress goes on while another screen shows, and the first look on the way back has it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_run_goes_on_in_the_project_menu() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;

    leave(&mut screen).await;
    own.state().more_done = 3;
    asked_again(&mut screen, &own, 2).await;
    come_back(&mut screen).await;
    let html = screen.html();
    assert!(html.contains("5/7 passes") && html.contains(STOP), "{html}");

    // It ends while the person is away, and its report is there when they are back.
    leave(&mut screen).await;
    own.end_the_job();
    asked_again(&mut screen, &own, 1).await;
    let asked = own.state().asked;
    come_back(&mut screen).await;
    until(&mut screen, "the report", |html| shows(html, REPORT)).await;
    assert!(!screen.html().contains(STOP), "{}", screen.html());
    screen.pump(2_000).await;
    assert_eq!(
        own.state().asked,
        asked,
        "a run that is over is not asked for"
    );
    assert_eq!(own.saved_for("p1").last(), Some(&Some(REPORT[0].into())));
    assert_eq!(own.state().started, 1);
}

/// A run that paused at its spend limit while the person was away still offers to go on, and so it
/// does after another look elsewhere.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_pause_at_the_spend_limit_is_still_offered_after_another_screen() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;

    leave(&mut screen).await;
    {
        let mut report = scan("me/a", REPORT);
        report["run_id"] = json!("r1");
        let mut state = own.state();
        state.checkpoint = paused_at_its_limit();
        state.job = Some(("p1".into(), "done", report));
    }
    asked_again(&mut screen, &own, 1).await;
    for _ in 0..2 {
        come_back(&mut screen).await;
        let html = screen.html();
        assert!(html.contains("Approve and continue"), "{html}");
        leave(&mut screen).await;
    }
}

/// Why a run failed stays on the screen until the next one starts, whatever was looked at since.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn why_a_run_failed_is_still_said_after_another_screen() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    const WHY: &str = "The disk of the test is full.";
    {
        let mut state = own.state();
        state.why_failed = Some(WHY);
        state.job = Some(("p1".into(), "failed", json!(null)));
    }
    until(&mut screen, "why", |html| html.contains(WHY)).await;
    leave(&mut screen).await;
    come_back(&mut screen).await;
    assert!(screen.html().contains(WHY), "{}", screen.html());
}

/// **Set up a new inspection** leaves nothing of the run before, although it had ended while the
/// window kept its report above the page.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_new_set_up_starts_with_nothing_of_the_run_before() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    own.end_the_job();
    until(&mut screen, "the report", |html| shows(html, REPORT)).await;

    screen.click_control(super::rule_draft::CTRL_START_OVER);
    screen.pump(100).await;
    screen.click_control(super::rule_draft::CTRL_START_OVER);
    until(&mut screen, "the empty page", |html| !html.contains(START)).await;
    screen.click_control(super::onboard::CTRL_PROPOSE);
    until(&mut screen, "the rules", |html| html.contains(START)).await;
    screen.pump(500).await;
    assert!(!shows(&screen.html(), REPORT), "{}", screen.html());

    // And it stays so after another screen.
    leave(&mut screen).await;
    come_back(&mut screen).await;
    screen.pump(500).await;
    assert!(!shows(&screen.html(), REPORT), "{}", screen.html());
}

/// The menu is one more screen a run goes on under: the server is asked on, and its console shows
/// where the run stands by then.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_running_inspection_goes_on_in_the_menu() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    screen.click_control("nav-back");
    until(&mut screen, "the menu", |html| {
        html.contains("menu-inspection") && !html.contains(START)
    })
    .await;
    own.state().more_done = 3;
    asked_again(&mut screen, &own, 2).await;
    come_back(&mut screen).await;
    until(&mut screen, "where it stands now", |html| {
        html.contains("5/7 passes")
    })
    .await;
    screen.click_control("nav-back");
    screen.pump(100).await;
    own.end_the_job();
    asked_again(&mut screen, &own, 1).await;
    come_back(&mut screen).await;
    until(&mut screen, "the report", |html| shows(html, REPORT)).await;
    assert_eq!(own.state().started, 1);
}

/// What an inspection found is read although no folder is linked (owner's decision of December
/// 26, 2026). Only a new inspection is held, with the reason beside its button.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn results_open_from_the_menu_although_a_folder_is_not_linked() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    {
        let mut state = own.state();
        state.unlinked = true;
        state.drafts.insert(
            "p1".into(),
            json!({ "scan": scan("me/a", &[]), "audit": scan("me/a", REPORT) }),
        );
    }
    let mut screen = super::job_of_project_tests::inspection_screen().await;
    let html = until(&mut screen, "the results", |html| {
        shows(html, REPORT) && html.contains("is not linked to a folder on this computer")
    })
    .await;
    let start = super::inspection_screen_tests::tag_of(&html, "run-inspection");
    assert!(
        start.contains("disabled"),
        "a new inspection waits: {start}"
    );
    assert!(
        html.contains("audit-export-panel"),
        "the export is there: {html}"
    );
}

const SUMMARY: &str = "Three critical problems, all in the orders module.";

/// A summary typed for an inspection is kept over another screen and is not offered for the next
/// inspection, whether it was started from the results or set up anew. This server never says which
/// inspection was the latest, so the text is kept below the field, once, to copy.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_summary_is_not_offered_for_the_next_inspection() {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut screen = started_in_p1().await;
    for set_up_anew in [false, true] {
        own.end_the_job();
        until(&mut screen, "the report", |html| shows(html, REPORT)).await;
        assert!(!is_offered(&screen), "anew: {set_up_anew}");
        screen.type_into(SUMMARY_OVERRIDE, SUMMARY);
        screen.pump(100).await;
        leave(&mut screen).await;
        come_back(&mut screen).await;
        until(&mut screen, "the panel", |html| {
            html.contains(SUMMARY_OVERRIDE)
        })
        .await;
        assert!(is_offered(&screen), "it is still there");
        if set_up_anew {
            screen.click_control(super::rule_draft::CTRL_START_OVER);
            screen.pump(100).await;
            screen.click_control(super::rule_draft::CTRL_START_OVER);
            until(&mut screen, "the empty page", |html| !html.contains(START)).await;
            screen.click_control(super::onboard::CTRL_PROPOSE);
            until(&mut screen, "the rules", |html| html.contains(START)).await;
        }
        start_in_p1(&mut screen).await;
    }
    own.end_the_job();
    until(&mut screen, "the last report", |html| shows(html, REPORT)).await;
    let html = screen.html();
    assert!(!is_offered(&screen), "{html}");
    assert_eq!(html.matches(SUMMARY).count(), 1, "kept, once: {html}");
}

/// The field for the summary of the package holds it.
fn is_offered(screen: &Screen) -> bool {
    tag_of(&screen.html(), SUMMARY_OVERRIDE).contains(SUMMARY)
}
