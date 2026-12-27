//! #1635, the real components with real clicks over a stub server: when the code is the same and
//! the rules are not, **Rescan changes** shows the server's sentence, the changed rules that have
//! findings and **Run a full inspection**, which opens the Inspection tab and starts nothing.

use dioxus::prelude::*;
use wiremock::matchers::{method, path};

use super::{FindingsSourceSection, FindingsSourceView};
use crate::cockpit::CockpitView;
use crate::delivery_notice::click_support::{posts, Mounted, ToastList};
use crate::source_ui::{RescanChangesButton, CTRL_RESCAN_CHANGES, CTRL_RUN_FULL_INSPECTION};

const ROUTE: &str = "/api/projects/p1/repos/acme%2Fapp/rescan-changes";
/// The sentence as the server sends it, without its apostrophe, which the page may escape.
const REST: &str =
    "changed since the last inspection, but 2 rules have. Run a full inspection to use them.";

fn cockpit() -> Signal<CockpitView> {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(CockpitView::Workspace))
}

#[component]
fn WorkspaceCard() -> Element {
    let view = cockpit();
    rsx! {
        if view() == CockpitView::Onboard {
            p { "THE INSPECTION TAB" }
        } else {
            RescanChangesButton { project_id: "p1".to_string(), repo: "acme/app".to_string() }
        }
        ToastList {}
    }
}

#[component]
fn UnitRetest() -> Element {
    let view = cockpit();
    let uow_refresh = use_signal(|| 0u32);
    rsx! {
        if view() == CockpitView::Onboard {
            p { "THE INSPECTION TAB" }
        } else {
            FindingsSourceSection {
                source: FindingsSourceView::default(),
                retests: Vec::new(),
                repo: "acme/app".to_string(),
                project_id: Some("p1".to_string()),
                uow_refresh,
            }
        }
        ToastList {}
    }
}

fn rules(message: &str) -> serde_json::Value {
    serde_json::json!({
        "compared": true, "changed": 2, "message": message,
        "with_findings": [
            { "rule_id": "MADE-UP-1", "title": "A made up rule", "findings": 3 },
        ],
    })
}

fn only_the_rules() -> serde_json::Value {
    serde_json::json!({
        "ok": true, "nothing_changed": false,
        "rules": rules(&format!("The code hasn't {REST}")),
    })
}

async fn stub(answer: serde_json::Value) -> (wiremock::MockServer, camerata_test_env::EnvGuard) {
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(answer))
        .mount(&server)
        .await;
    let env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    (server, env)
}

/// Press **Rescan changes** and read the answer, then **Run a full inspection**.
async fn reads_the_answer_and_opens_the_inspection_tab(view: fn() -> Element) {
    let (server, _env) = stub(only_the_rules()).await;
    let mut page = Mounted::mount(view);
    let html = page
        .until("the button", |h| h.contains("Rescan changes"))
        .await;
    // The button says before the press that it may read more, or start nothing.
    for part in ["may read every file again", "starts nothing"] {
        assert!(html.contains(part), "{part}: {html}");
    }
    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the answer about the rules", |h| h.contains(REST))
        .await;
    assert!(
        html.contains("Changed rules with findings in the last inspection:"),
        "{html}"
    );
    assert!(
        html.contains("MADE-UP-1: A made up rule (3 findings)"),
        "{html}"
    );
    assert!(!html.contains("Nothing changed"), "{html}");
    assert!(!html.contains("Nothing has changed"), "{html}");
    assert!(html.contains("Run a full inspection</button>"), "{html}");

    page.click(CTRL_RUN_FULL_INSPECTION);
    page.until("the Inspection tab", |h| h.contains("THE INSPECTION TAB"))
        .await;
    let sent = posts(&server).await;
    assert_eq!(
        sent.len(),
        1,
        "the rescan only: nothing starts by itself: {sent:?}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_card_names_the_changed_rules_and_offers_a_full_inspection() {
    reads_the_answer_and_opens_the_inspection_tab(WorkspaceCard).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_unit_retest_names_the_changed_rules_and_offers_a_full_inspection() {
    reads_the_answer_and_opens_the_inspection_tab(UnitRetest).await;
}

/// Rules that could not be compared: the reason is shown, with no list and no "Nothing changed".
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn rules_that_could_not_be_compared_are_said() {
    let (_server, _env) = stub(serde_json::json!({
        "ok": true, "nothing_changed": false,
        "rules": { "compared": false, "changed": 0, "with_findings": [],
                   "message": "The rules it ran with cannot be compared: it has no saved run." },
    }))
    .await;
    let mut page = Mounted::mount(WorkspaceCard);
    page.until("the button", |h| h.contains("Rescan changes"))
        .await;
    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the reason", |h| h.contains("it has no saved run."))
        .await;
    assert!(!html.contains("Changed rules with findings"), "{html}");
    assert!(!html.contains("Nothing changed"), "{html}");
    assert!(html.contains("Run a full inspection</button>"), "{html}");
}

/// Changed code and changed rules: the rescan starts as before and the answer says the rules
/// changed too.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_started_rescan_says_the_rules_changed_too() {
    let said =
        "2 rules have also changed since the last inspection. Every file is inspected again.";
    let (_server, _env) = stub(serde_json::json!({
        "ok": true, "job_id": "job-1", "notes": [], "changed_files": 6,
        "from_sha": "3f2a9c14e0b7aaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "to_sha": "9b7e21c0000bbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
        "commits_newer": 14, "importers": null, "rules": rules(said),
    }))
    .await;
    let mut page = Mounted::mount(WorkspaceCard);
    page.until("the button", |h| h.contains("Rescan changes"))
        .await;
    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the started rescan and the rules", |h| {
            h.contains("Delta retest of changes since 3f2a9c1") && h.contains(said)
        })
        .await;
    assert!(html.contains("THE INSPECTION TAB"), "{html}");
}

/// Nothing changed in the code or the rules: the toast, as before, and no offer.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn an_answer_with_nothing_changed_is_as_before() {
    let (_server, _env) =
        stub(serde_json::json!({ "ok": true, "nothing_changed": true, "rules": null })).await;
    let mut page = Mounted::mount(WorkspaceCard);
    page.until("the button", |h| h.contains("Rescan changes"))
        .await;
    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("nothing changed", |h| {
            h.contains("Nothing changed since the inspected commit.")
        })
        .await;
    assert!(!html.contains("Run a full inspection"), "{html}");
}

/// Two presses before the button is drawn as busy: one request and one answer.
async fn a_double_press_asks_once(view: fn() -> Element) {
    let (server, _env) = stub(only_the_rules()).await;
    let mut page = Mounted::mount(view);
    page.until("the button", |h| h.contains("Rescan changes"))
        .await;
    page.click(CTRL_RESCAN_CHANGES);
    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the answer about the rules", |h| h.contains(REST))
        .await;
    assert_eq!(html.matches(REST).count(), 1, "{html}");
    let sent = posts(&server).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_double_press_on_the_card_asks_once() {
    a_double_press_asks_once(WorkspaceCard).await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_double_press_on_a_unit_asks_once() {
    a_double_press_asks_once(UnitRetest).await;
}

/// A second answer takes the first one's place, and a list that was cut says so.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_next_answer_replaces_the_last_one() {
    let (server, _env) = stub(only_the_rules()).await;
    let mut page = Mounted::mount(WorkspaceCard);
    page.until("the button", |h| h.contains("Rescan changes"))
        .await;
    page.click(CTRL_RESCAN_CHANGES);
    page.until("the first answer", |h| h.contains(REST)).await;
    server.reset().await;
    let mut second = rules("Now 40 rules have changed.");
    second["more_with_findings"] = serde_json::json!(30);
    wiremock::Mock::given(method("POST"))
        .and(path(ROUTE))
        .respond_with(
            wiremock::ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true, "nothing_changed": false, "rules": second,
            })),
        )
        .mount(&server)
        .await;
    page.click(CTRL_RESCAN_CHANGES);
    let html = page
        .until("the second answer", |h| {
            h.contains("Now 40 rules have changed.")
        })
        .await;
    assert!(!html.contains(REST), "{html}");
    assert!(
        html.contains("30 more changed rules have findings."),
        "{html}"
    );
}
