//! #816: an inspection start refused because the rule library did not load in full. The real
//! failure banner is mounted with the refusal a job carries, its **Show** is clicked with the real
//! event, and the real Rules screen then shows the file and its problem. A refusal that names only
//! the library folder, and any other failure, offer no Show.

use dioxus::prelude::*;

use super::*;
use crate::delivery_notice::click_support::{escaped, Mounted};

const FILE: &str = "/corpus/made-up/made-up-raised-1.toml";
const PROBLEM: &str = "it is not valid TOML: invalid basic string (at line 2, column 9)";

fn refusal() -> String {
    format!("{RULE_LIBRARY_REFUSAL_PREFIX} {FILE}: {PROBLEM}. Fix it and start again.")
}

fn problem() -> RuleFileProblemView {
    RuleFileProblemView {
        path: FILE.to_string(),
        problem: PROBLEM.to_string(),
    }
}

/// The cockpit's two screens this flow crosses: the Inspection screen's failure banner and the
/// Rules screen, switched by the cockpit's own view signal, with the contexts the cockpit gives.
#[component]
fn Cockpit() -> Element {
    let view = use_signal(|| CockpitView::Onboard);
    use_context_provider(|| view);
    let focus = RuleFileFocus(use_signal(|| Option::<RuleFileProblemView>::None));
    use_context_provider(|| focus);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! {
        if view() == CockpitView::Rules {
            RulesView {}
        } else {
            ScanJobFailedBanner { message: Some(refusal()), rule_file: Some(problem()) }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn show_opens_the_rules_screen_at_the_file_that_did_not_load() {
    // The Rules screen reads the project from the server; this one knows nothing.
    let server = wiremock::MockServer::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(Cockpit);
    let html = page
        .until("the refusal with Show", |h| h.contains("show-rule-file"))
        .await;
    assert!(html.contains(&escaped(&refusal())), "{html}");
    assert!(html.contains("Inspection not started"), "{html}");

    page.click("show-rule-file");
    let html = page
        .until("the Rules screen at the file", |h| {
            h.contains(RULE_FILE_BAND_ID) && h.contains(">Rules<")
        })
        .await;
    assert!(html.contains(FILE), "the file is named: {html}");
    assert!(
        html.contains(&escaped(PROBLEM)),
        "its problem is named: {html}"
    );
    assert!(
        !html.contains("show-rule-file"),
        "the banner is left behind: {html}"
    );

    // Close puts the Rules screen back as it was.
    page.click("close-rule-file");
    let html = page
        .until("the band closed", |h| !h.contains(RULE_FILE_BAND_ID))
        .await;
    assert!(html.contains(">Rules<"), "{html}");
}

#[component]
fn FolderRefusal() -> Element {
    rsx! {
        ScanJobFailedBanner {
            message: Some(format!(
                "{RULE_LIBRARY_REFUSAL_PREFIX} /corpus: the folder does not exist. Fix it and start again."
            )),
            rule_file: None,
        }
    }
}

#[component]
fn OtherFailureWithAStaleFile() -> Element {
    rsx! {
        ScanJobFailedBanner {
            message: Some("The scan failed for an unspecified reason.".to_string()),
            rule_file: Some(problem()),
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn no_show_when_the_folder_is_the_problem_or_the_failure_is_another() {
    let mut page = Mounted::mount(FolderRefusal);
    page.pump(50).await;
    let html = page.html();
    assert!(html.contains("the folder does not exist"), "{html}");
    assert!(html.contains("Inspection not started"), "{html}");
    assert!(!html.contains("show-rule-file"), "no file to show: {html}");

    let mut page = Mounted::mount(OtherFailureWithAStaleFile);
    page.pump(50).await;
    let html = page.html();
    assert!(
        !html.contains("show-rule-file"),
        "a kept file never shows: {html}"
    );
    assert!(!html.contains("Inspection not started"), "{html}");
}

/// The screen and the server agree on how the refusal begins and on the job's wire shape.
#[test]
fn the_refusal_and_its_file_read_as_the_server_sends_them() {
    assert_eq!(
        RULE_LIBRARY_REFUSAL_PREFIX,
        camerata_server::RULE_LIBRARY_REFUSAL_PREFIX
    );
    let job = camerata_server::jobs::JobState {
        status: "failed".to_string(),
        message: Some(refusal()),
        rule_file: Some(camerata_server::RuleFileProblem {
            path: FILE.to_string(),
            problem: PROBLEM.to_string(),
        }),
        ..Default::default()
    };
    let view: JobStateView = serde_json::from_value(serde_json::to_value(&job).unwrap()).unwrap();
    assert_eq!(view.rule_file, Some(problem()));
    assert_eq!(
        job_failure_kind(&view.message.unwrap()),
        JobFailureKind::RuleLibrary
    );
}

/// A start (or a resume) forgets the last refusal everywhere it showed: the banner's message and
/// file, and the Rules screen's band for that file.
/// A const, so the control's mark is a dynamic attribute the click support records.
const START_AGAIN: &str = "start-again";

#[component]
fn LaterStart() -> Element {
    let message = use_signal(|| Some(refusal()));
    let file = use_signal(|| Some(problem()));
    let focus = RuleFileFocus(use_signal(|| Some(problem())));
    rsx! {
        if focus.0().is_some() {
            p { id: "band-open", "band" }
        }
        if message().is_some() || file().is_some() {
            p { id: "banner-open", "banner" }
        }
        button {
            "data-control": START_AGAIN,
            onclick: move |_| forget_job_failure(message, file, Some(focus)),
            "Start inspection"
        }
    }
}

#[tokio::test(flavor = "current_thread")]
async fn a_later_start_clears_the_rules_band_with_the_banner() {
    let mut page = Mounted::mount(LaterStart);
    page.until("the band and the banner", |h| {
        h.contains("band-open") && h.contains("banner-open") && h.contains("start-again")
    })
    .await;
    page.click("start-again");
    let html = page
        .until("both cleared", |h| {
            !h.contains("band-open") && !h.contains("banner-open")
        })
        .await;
    assert!(html.contains("start-again"), "{html}");
}
