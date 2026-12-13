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

// ── the pre-flight and Rescan changes (the PO's ruling on #816) ──────────────────────────────────

thread_local! {
    /// How many times the pre-flight's Start sent the inspection.
    static STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The cockpit contexts the refusal's Show needs.
fn cockpit_contexts() -> (Signal<CockpitView>, RuleFileFocus) {
    let view = use_signal(|| CockpitView::Onboard);
    use_context_provider(|| view);
    let focus = RuleFileFocus(use_signal(|| Option::<RuleFileProblemView>::None));
    use_context_provider(|| focus);
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    (view, focus)
}

#[component]
fn RefusedPreflight() -> Element {
    let (view, _) = cockpit_contexts();
    rsx! {
        if view() == CockpitView::Rules {
            RulesView {}
        } else {
            PreflightPanel {
                state: PreflightState::Refused { message: refusal(), rule_file: Some(problem()) },
                on_start: move |()| STARTS.with(|s| s.set(s.get() + 1)),
                on_back: move |()| {},
            }
        }
    }
}

/// Start is off while the library is broken, says why on hover and on focus (its title and its
/// description are the refusal), sends nothing when pressed, and the refusal's Show opens the
/// Rules screen at the file.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_preflight_turns_start_off_with_the_reason_and_show_opens_the_file() {
    let server = wiremock::MockServer::start().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    STARTS.with(|s| s.set(0));
    let mut page = Mounted::mount(RefusedPreflight);
    let html = page
        .until("the refusal with Show", |h| {
            h.contains(PREFLIGHT_REFUSAL_ID)
                && h.contains("preflight-rule-library-refusal-show-rule-file")
        })
        .await;
    assert!(html.contains(&escaped(&refusal())), "{html}");
    assert!(
        html.contains("aria-disabled=\"true\""),
        "Start is off: {html}"
    );
    assert!(
        html.contains(&format!("title=\"{}\"", escaped(&refusal()))),
        "the hover text is the refusal: {html}"
    );
    assert!(
        html.contains(&format!("aria-describedby=\"{PREFLIGHT_REFUSAL_ID}-text\"")),
        "the focus description is the refusal: {html}"
    );
    assert!(!html.contains("could not be made"), "{html}");

    page.click(CTRL_PREFLIGHT_START);
    page.pump(50).await;
    assert_eq!(
        STARTS.with(|s| s.get()),
        0,
        "a disabled Start sends nothing"
    );

    page.click(CTRL_SHOW_RULE_FILE_INLINE);
    let html = page
        .until("the Rules screen at the file", |h| {
            h.contains(RULE_FILE_BAND_ID)
        })
        .await;
    assert!(html.contains(FILE), "{html}");
    assert!(html.contains(&escaped(PROBLEM)), "{html}");
}

/// A pre-flight that failed for another reason keeps Start on, as before.
#[test]
fn a_pre_flight_that_failed_for_another_reason_keeps_start_on() {
    assert!(PreflightState::Failed("the server could not be reached".to_string()).start_allowed());
    assert!(!PreflightState::Refused {
        message: refusal(),
        rule_file: None
    }
    .start_allowed());
}

#[component]
fn RescanRefused() -> Element {
    let (view, _) = cockpit_contexts();
    rsx! {
        if view() == CockpitView::Rules {
            RulesView {}
        } else {
            crate::source_ui::RescanChangesButton {
                project_id: "p1".to_string(),
                repo: "acme/app".to_string(),
            }
        }
    }
}

/// Rescan changes refuses with the pre-flight's sentence and the same Show, inline (a toast has no
/// link), and Show opens the Rules screen at the file.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rescan_changes_refuses_with_the_same_sentence_and_show() {
    use wiremock::matchers::{method, path};
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(method("POST"))
        .and(path("/api/projects/p1/repos/acme%2Fapp/rescan-changes"))
        .respond_with(
            wiremock::ResponseTemplate::new(409).set_body_json(serde_json::json!({
                "ok": false,
                "code": crate::source_ui::RULE_LIBRARY_REFUSAL_CODE,
                "message": refusal(),
                "rule_file": { "path": FILE, "problem": PROBLEM },
            })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(RescanRefused);
    page.until("the button", |h| h.contains("Rescan changes"))
        .await;
    page.click(crate::source_ui::CTRL_RESCAN_CHANGES);
    let html = page
        .until("the refusal with Show", |h| {
            h.contains("rescan-rule-library-refusal-show-rule-file")
        })
        .await;
    assert!(html.contains(&escaped(&refusal())), "{html}");

    page.click(CTRL_SHOW_RULE_FILE_INLINE);
    let html = page
        .until("the Rules screen at the file", |h| {
            h.contains(RULE_FILE_BAND_ID)
        })
        .await;
    assert!(html.contains(FILE), "{html}");
}

/// The unit's own Development panel: the same refusal and Show under its "Rescan changes for
/// {repo}" button, with a real `FindingsSourceSection` and a real click.
#[component]
fn UnitRetestRefused() -> Element {
    let (view, _) = cockpit_contexts();
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        if view() == CockpitView::Rules {
            RulesView {}
        } else {
            crate::cockpit::remediation::FindingsSourceSection {
                source: crate::cockpit::remediation::FindingsSourceView::default(),
                retests: Vec::new(),
                repo: "acme/app".to_string(),
                story_id: "story-1".to_string(),
                project_id: Some("p1".to_string()),
                uow_refresh,
            }
        }
    }
}

/// The unit retest's Rescan changes refuses with the same sentence and the same Show, inline, and
/// Show opens the Rules screen at the file.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_unit_retest_refuses_with_the_same_sentence_and_show() {
    use wiremock::matchers::{method, path};
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(method("POST"))
        .and(path("/api/projects/p1/repos/acme%2Fapp/rescan-changes"))
        .respond_with(
            wiremock::ResponseTemplate::new(409).set_body_json(serde_json::json!({
                "ok": false,
                "code": crate::source_ui::RULE_LIBRARY_REFUSAL_CODE,
                "message": refusal(),
                "rule_file": { "path": FILE, "problem": PROBLEM },
            })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(UnitRetestRefused);
    page.until("the retest button", |h| {
        h.contains("Rescan changes for acme/app")
    })
    .await;
    page.click(crate::source_ui::CTRL_RESCAN_CHANGES);
    let html = page
        .until("the refusal with Show", |h| {
            h.contains("retest-rule-library-refusal-show-rule-file")
        })
        .await;
    assert!(html.contains(&escaped(&refusal())), "{html}");

    page.click(CTRL_SHOW_RULE_FILE_INLINE);
    let html = page
        .until("the Rules screen at the file", |h| {
            h.contains(RULE_FILE_BAND_ID)
        })
        .await;
    assert!(html.contains(FILE), "{html}");
}
