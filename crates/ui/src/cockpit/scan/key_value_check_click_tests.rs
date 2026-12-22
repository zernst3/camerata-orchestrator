//! #1005: an export refused because the saved inspection has no key-value record shows the
//! server's sentence with the action "Check this inspection for key values". The panels are
//! mounted over a stub server and clicked the way an operator clicks them: the check is posted,
//! the refusal goes away, and the export, tried again, passes. A check the server refuses keeps
//! the refusal and shows why.

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;

/// The refusal as the route words it (`KeyValueRecord::for_export`), made up for the test.
const REFUSAL: &str = "This inspection was saved by a build that did not record the key values \
     its secret search found, so no export of it can be checked for them yet.";

const CHECKED: &str = "This inspection was checked for key values with no model call.";

fn needs_check() -> ResponseTemplate {
    ResponseTemplate::new(422).set_body_json(json!({
        "ok": false,
        "gate": "key_values",
        "message": REFUSAL,
        "key_value_check": {
            "label": "Check this inspection for key values",
            "route": "/api/projects/proj-7/key-value-check",
        },
    }))
}

#[component]
fn Toasts() -> Element {
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let said: Vec<String> = toasts.read().iter().map(|t| t.message.clone()).collect();
    rsx! {
        for t in said {
            p { class: "toast", "{t}" }
        }
    }
}

#[component]
fn DeepHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    rsx! {
        DeepReportExportPanel { project_id: "proj-7".to_string(), soc2_enabled: false }
        Toasts {}
    }
}

#[component]
fn PackageHarness() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let dispositions = use_signal(std::collections::HashMap::<String, Disposition>::new);
    rsx! {
        AuditReportExportPanel { project_id: "proj-7".to_string(), dispositions }
        Toasts {}
    }
}

async fn deep_report_refused_once(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/deep-report"))
        .respond_with(needs_check())
        .up_to_n_times(1)
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/deep-report"))
        .respond_with(ResponseTemplate::new(200).set_body_string("# Deep report\n\nAll clear.\n"))
        .mount(server)
        .await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_refusal_offers_the_check_and_after_it_the_export_passes() {
    let server = MockServer::start().await;
    deep_report_refused_once(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-7/key-value-check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "message": CHECKED,
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(DeepHarness);
    ui.click("export-deep-report");
    let html = ui
        .until("the refusal with its action", |h| {
            h.contains(REFUSAL) && h.contains(">Check this inspection for key values<")
        })
        .await;
    assert!(!html.contains("deep-export-modal"), "no report opened");

    ui.click("key-value-check");
    let html = ui
        .until("the check's answer", |h| h.contains(CHECKED))
        .await;
    assert!(
        !html.contains(REFUSAL),
        "the refusal stayed after the check"
    );

    ui.click("export-deep-report");
    let html = ui
        .until("the report modal", |h| h.contains("deep-export-modal"))
        .await;
    assert!(html.contains("All clear."), "{html}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_check_keeps_the_refusal_and_says_why() {
    let server = MockServer::start().await;
    deep_report_refused_once(&server).await;
    let why = "The key-value check could not read acme/chain-donations: it is now at commit \
               1111111 and the inspection read 2222222. Nothing was written, and every export of \
               this inspection stays refused.";
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-7/key-value-check"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "ok": false,
            "gate": "key_value_check",
            "repo": "acme/chain-donations",
            "message": why,
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(DeepHarness);
    ui.click("export-deep-report");
    ui.until("the refusal with its action", |h| h.contains(REFUSAL))
        .await;
    ui.click("key-value-check");
    let html = ui.until("why the check refused", |h| h.contains(why)).await;
    assert!(html.contains(REFUSAL), "the export's refusal went away");
    assert!(
        html.contains(">Check this inspection for key values<"),
        "the action went away"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refusal_without_the_offer_is_a_toast_and_no_action() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/proj-7/deep-report"))
        .respond_with(ResponseTemplate::new(422).set_body_json(json!({
            "ok": false,
            "gate": "key_values",
            "message": "camerata-deep-report-INTERNAL.md was not written: line 3 holds the wallet private key the secret search found",
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(DeepHarness);
    ui.click("export-deep-report");
    let html = ui
        .until("the toast", |h| h.contains("class=\"toast\""))
        .await;
    assert!(
        !html.contains("Check this inspection for key values"),
        "a value that would ship is not a missing record: {html}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_triage_log_refusal_offers_the_check_in_the_package_panel() {
    let server = MockServer::start().await;
    let log = format!(
        "/api/projects/proj-7/{}",
        camerata_api_types::package_paths::TRIAGE_LOG_FILE
    );
    Mock::given(method("GET"))
        .and(path(log.clone()))
        .respond_with(needs_check())
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-7/key-value-check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "ok": true,
            "message": CHECKED,
        })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut ui = Mounted::mount_app(PackageHarness);
    ui.click("download-triage-log");
    ui.until("the refusal with its action", |h| {
        h.contains(REFUSAL) && h.contains(">Check this inspection for key values<")
    })
    .await;
    ui.click("key-value-check");
    let html = ui
        .until("the check's answer", |h| h.contains(CHECKED))
        .await;
    assert!(
        !html.contains(REFUSAL),
        "the refusal stayed after the check"
    );
}
