//! The run chip over the whole cockpit and a stand-in server (#1514, story C4 of the navigation
//! plan).

use std::time::Duration;

use serde_json::json;

use super::inspection_screen_tests::Screen;
use super::job_of_project_tests::{
    cockpit, go_to, scan, started_in_p1, until, Camerata, REPORT, START,
};
use super::running_inspection::RUN_STATUS;
use super::{AuditJob, AuditJobs};
use crate::cockpit::run_chip::{RunChip, RUN_CHIP};
use crate::cockpit::viewer::FOCUS_LOG;
use camerata_ui::app_folder::AppFolder;
use dioxus::prelude::*;

/// The words of the chips on the screen.
fn chips(html: &str) -> Vec<String> {
    let mark = format!("data-control=\"{RUN_CHIP}\"");
    let after = html.split(&mark).skip(1);
    after
        .map(|rest| {
            let text = rest.split_once('>').expect("the button").1;
            text.split('<').next().unwrap_or_default().to_string()
        })
        .collect()
}

async fn chip_says(screen: &mut Screen, words: &[&str]) {
    until(screen, &format!("the chip {words:?}"), |html| {
        chips(html) == words
    })
    .await;
}

async fn running() -> (Camerata, wiremock::MockServer, camerata_test_env::EnvGuard) {
    let own = Camerata::on("ours");
    let server = own.serve().await;
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    (own, server, env)
}

/// On the Inspection, the menu, three other screens and on Projects, with the numbers of the run as
/// they go on. It goes when the run has ended.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_chip_is_on_every_screen_while_a_run_goes_on() {
    let (own, _server, _env) = running().await;
    let mut screen = Screen::mount(cockpit);
    screen.pump(300).await;
    assert_eq!(chips(&screen.html()), [""; 0], "nothing runs");
    drop(screen);

    let mut screen = started_in_p1().await;
    chip_says(&mut screen, &["Inspection running: 2 of 7 parts"]).await;
    for (more, console) in [(1, "rules"), (2, "settings"), (3, "docs")] {
        go_to(&mut screen, console).await;
        own.state().more_done = more;
        let words = format!("Inspection running: {} of 7 parts", 2 + more);
        chip_says(&mut screen, &[&words]).await;
        let here = format!("data-screen=\"{console}\"");
        assert!(screen.html().contains(&here), "another screen");
    }
    screen.click_control("crumb-project");
    chip_says(&mut screen, &["Inspection running: 5 of 7 parts"]).await;
    screen.click_control("crumb-projects");
    chip_says(&mut screen, &["Acme: Inspection running: 5 of 7 parts"]).await;
    own.end_the_job();
    chip_says(&mut screen, &[]).await;
}

/// Until the Status overlay is there, the slot is the part of the page that says what the run does.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_chip_opens_the_status_slot() {
    let (_own, _server, _env) = running().await;
    let mut screen = started_in_p1().await;
    let focused = || FOCUS_LOG.with(|l| std::mem::take(&mut *l.borrow_mut()));
    chip_says(&mut screen, &["Inspection running: 2 of 7 parts"]).await;
    let is_there = |html: &str| {
        html.matches(&format!("id=\"{RUN_STATUS}\"")).count() == 1 && html.contains(START)
    };

    // On the Inspection itself, from another screen and from Projects.
    for from in ["", "rules", "projects"] {
        match from {
            "" => {}
            "projects" => {
                screen.click_control("crumb-projects");
                chip_says(&mut screen, &["Acme: Inspection running: 2 of 7 parts"]).await;
            }
            console => go_to(&mut screen, console).await,
        }
        screen.pump(200).await;
        focused();
        screen.click_control(RUN_CHIP);
        until(&mut screen, "the status", is_there).await;
        screen.pump(500).await;
        let focused = focused();
        assert_eq!(
            focused.last().map(String::as_str),
            Some(RUN_STATUS),
            "from {from:?}: {focused:?}"
        );
    }
    // Opened from the menu, the Inspection does not go to the status again.
    go_to(&mut screen, "rules").await;
    screen.pump(200).await;
    focused();
    go_to(&mut screen, "inspection").await;
    until(&mut screen, "the inspection", is_there).await;
    screen.pump(500).await;
    let focused = focused();
    assert!(!focused.iter().any(|id| id == RUN_STATUS), "{focused:?}");
}

/// A stop at the spend limit is said until the person has answered it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_pause_is_said_on_every_screen_until_it_is_answered() {
    let (own, _server, _env) = running().await;
    let mut screen = started_in_p1().await;
    go_to(&mut screen, "rules").await;
    {
        let mut report = scan("me/a", REPORT);
        report["run_id"] = json!("r1");
        let mut state = own.state();
        state.checkpoint = super::run_session_tests::paused_at_its_limit();
        state.job = Some(("p1".into(), "done", report));
    }
    chip_says(&mut screen, &["Paused at the spend limit"]).await;
    screen.click_control(RUN_CHIP);
    until(&mut screen, "the offer", |html| {
        html.contains("Approve and continue")
    })
    .await;
    screen.click_control(super::cost_panel::STOP_HERE);
    chip_says(&mut screen, &[]).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_failed_run_is_said_and_the_chip_leads_to_why() {
    let (own, _server, _env) = running().await;
    let mut screen = started_in_p1().await;
    go_to(&mut screen, "settings").await;
    {
        let mut state = own.state();
        state.why_failed = Some("No credit is left.");
        state.job = Some(("p1".into(), "failed", json!(null)));
    }
    chip_says(&mut screen, &["Inspection failed"]).await;
    screen.click_control(RUN_CHIP);
    until(&mut screen, "why", |html| {
        html.contains("No credit is left.")
    })
    .await;
}

/// A run that no results follow is asked for by the chip, and is still there for the results.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_chip_reads_a_run_nobody_follows_and_leaves_it_there() {
    thread_local! {
        static JOBS: std::cell::Cell<Option<AuditJobs>> = const { std::cell::Cell::new(None) };
    }
    fn app() -> Element {
        let jobs = use_context_provider(AuditJobs::default);
        use_hook(|| {
            jobs.keep(AuditJob::new(&AppFolder::default(), "p1", "job-1"));
            JOBS.set(Some(jobs));
        });
        rsx! {
            RunChip { project: "p1", on_press: |()| {} }
            RunChip { project: "p2", on_press: |()| {} }
        }
    }
    let (own, _server, _env) = running().await;
    own.state().job = Some(("p1".into(), "running", json!(null)));
    let mut screen = Screen::mount(app);
    chip_says(&mut screen, &["Inspection running: 2 of 7 parts"]).await;
    own.state().more_done = 4;
    chip_says(&mut screen, &["Inspection running: 6 of 7 parts"]).await;
    own.end_the_job();
    chip_says(&mut screen, &[]).await;
    let asked = own.state().asked;
    screen.pump(Duration::from_secs(2).as_millis() as u64).await;
    assert_eq!(own.state().asked, asked, "it is over");
    let jobs = JOBS.get().expect("the jobs");
    assert!(screen.vdom.in_runtime(|| jobs.of(Some("p1")).is_some()));
}
