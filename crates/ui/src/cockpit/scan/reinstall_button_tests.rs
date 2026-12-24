//! #1115: the "Reinstall <tool>" button beside every changed-install refusal (#709). Each test
//! mounts the real component of one place the refusal shows (the failure banner of an inspection
//! that did not start, the failed tools part, a coverage note, the PDF export), clicks the button
//! with a real click event and answers from a stub server: the place then shows the server's
//! sentence, or its refusal. A failure that is not a changed install offers no button.

use std::collections::HashMap;

use camerata_api_types::review_view::ExportGateView;
use camerata_api_types::tool_reinstall::{added_sentence, changed_sentence, missing_sentence};
use dioxus::prelude::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::click_harness::Mounted;

const RUFF_DONE: &str = "ruff was installed again. The changed copy is kept at \
                         changed/ruff-20261212T101500Z; you may delete it.";

/// The start refusal the app shows for a changed ruff, as the server writes it.
fn start_refusal() -> String {
    format!(
        "this inspection did not start: ruff 0.17.5 could not be provisioned: {}. Nothing was \
         sent to a model.",
        added_sentence("ruff", "pinned/ruff-0.17.5/ruff-plugin.so").trim_end_matches('.')
    )
}

/// A stub server whose reinstall of `tool` answers `status` with `body`.
async fn server_answering(tool: &str, status: u16, body: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    crate::click_harness::no_draft_saved(&server).await;
    Mock::given(method("POST"))
        .and(path(format!("/api/tools/{tool}/reinstall")))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/export-gate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ExportGateView::default()))
        .mount(&server)
        .await;
    server
}

/// The reinstall requests the stub server got, by tool.
async fn reinstalls(server: &MockServer) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path().starts_with("/api/tools/"))
        .map(|r| r.url.path().to_string())
        .collect()
}

fn failed_start_banner() -> Element {
    rsx! { ScanJobFailedBanner { message: Some(start_refusal()) } }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_failed_start_offers_reinstall_and_shows_the_sentence() {
    let server = server_answering("ruff", 200, serde_json::json!({ "sentence": RUFF_DONE })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(failed_start_banner);
    let html = page
        .until("the button", |h| h.contains("Reinstall ruff"))
        .await;
    assert!(html.contains(CTRL_REINSTALL_TOOL), "{html}");

    page.click(CTRL_REINSTALL_TOOL);
    let html = page.until("the sentence", |h| h.contains(RUFF_DONE)).await;
    assert_eq!(reinstalls(&server).await, vec!["/api/tools/ruff/reinstall"]);
    assert!(html.contains(&start_refusal()), "the refusal stays: {html}");
}

fn offline_banner() -> Element {
    rsx! { ScanJobFailedBanner { message: Some(start_refusal()) } }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn offline_the_button_shows_the_offline_refusal() {
    let offline = "ruff is not installed in /tmp/acme-tooling and Camerata is offline \
                   (CAMERATA_OFFLINE=1), so nothing was downloaded.";
    let server = server_answering("ruff", 409, serde_json::json!({ "error": offline })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(offline_banner);
    page.until("the button", |h| h.contains("Reinstall ruff"))
        .await;
    page.click(CTRL_REINSTALL_TOOL);
    let html = page.until("the refusal", |h| h.contains(offline)).await;
    assert!(!html.contains("was installed again"), "{html}");
}

#[test]
fn a_failure_that_is_not_a_changed_install_offers_no_reinstall() {
    fn other() -> Element {
        rsx! {
            ScanJobFailedBanner {
                message: Some(
                    "this inspection did not start: ruff 0.17.5 could not be provisioned: the \
                     download failed. Nothing was sent to a model."
                        .to_string(),
                ),
            }
            IncompletePassesBanner {
                failed_passes: vec![FailedPassView {
                    repo: "acme/api".to_string(),
                    pass: "the ruff preview pass".to_string(),
                    reason: "the ruff preview pass failed: the tool timed out".to_string(),
                    class: "content".to_string(),
                    ..FailedPassView::default()
                }],
                compact: false,
            }
        }
    }
    let mut vdom = VirtualDom::new(other);
    vdom.rebuild_in_place();
    let html = dioxus_ssr::render(&vdom);
    assert!(!html.contains("Reinstall"), "{html}");
}

fn failed_tools_part() -> Element {
    let reason = format!(
        "commodity taint pass failed: {}",
        changed_sentence("semgrep", "pinned/semgrep-1.185.0/venv/bin/semgrep")
    );
    rsx! {
        IncompletePassesBanner {
            failed_passes: vec![
                FailedPassView {
                    repo: "acme/api".to_string(),
                    pass: "commodity taint pass".to_string(),
                    reason: reason.clone(),
                    class: "content".to_string(),
                    ..FailedPassView::default()
                },
                FailedPassView {
                    repo: "acme/web".to_string(),
                    pass: "commodity taint pass".to_string(),
                    reason,
                    class: "content".to_string(),
                    ..FailedPassView::default()
                },
            ],
            compact: false,
            run_id: Some("run-91".to_string()),
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_failed_tools_part_offers_reinstall_once_per_tool() {
    let done = "semgrep was installed again. The changed copy is kept at \
                changed/semgrep-20261212T101500Z; you may delete it.";
    let server = server_answering("semgrep", 200, serde_json::json!({ "sentence": done })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(failed_tools_part);
    let html = page
        .until("the button", |h| h.contains("Reinstall semgrep"))
        .await;
    assert_eq!(
        html.matches("Reinstall semgrep").count(),
        1,
        "one button for the tool, not one per part: {html}"
    );
    assert!(html.contains("Run what remains"), "{html}");

    page.click(CTRL_REINSTALL_TOOL);
    page.until("the sentence", |h| h.contains(done)).await;
    assert_eq!(
        reinstalls(&server).await,
        vec!["/api/tools/semgrep/reinstall"]
    );
}

thread_local! {
    static REPORT: std::cell::RefCell<serde_json::Value> =
        const { std::cell::RefCell::new(serde_json::Value::Null) };
}

fn results_with_osv_note() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(REPORT.with(|r| r.borrow().clone())).expect("the scan");
    rsx! { ScanResults { report } }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn the_dependency_audit_note_offers_reinstall() {
    let note = |repo: &str| {
        serde_json::to_value(camerata_server::onboard::CoverageNote {
            tool: "osv-scanner".to_string(),
            message: missing_sentence("osv-scanner", "pinned/osv-scanner-2.3.0/osv-scanner"),
            repo: Some(repo.to_string()),
            tool_failed: true,
        })
        .unwrap()
    };
    REPORT.with(|r| {
        *r.borrow_mut() = serde_json::json!({
            "repos": ["acme/api", "acme/web"], "files_scanned": 4, "findings": [],
            "proposed_rules": [], "gated": false,
            "coverage_notes": [note("acme/api"), note("acme/web")],
        })
    });
    let done = "osv-scanner was installed again. The changed copy is kept at \
                changed/osv-scanner-20261212T101500Z; you may delete it.";
    let server =
        server_answering("osv-scanner", 200, serde_json::json!({ "sentence": done })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(results_with_osv_note);
    let html = page
        .until("the button", |h| h.contains("Reinstall osv-scanner"))
        .await;
    assert_eq!(html.matches("Reinstall osv-scanner").count(), 1, "{html}");
    page.click(CTRL_REINSTALL_TOOL);
    page.until("the sentence", |h| h.contains(done)).await;
    assert_eq!(
        reinstalls(&server).await,
        vec!["/api/tools/osv-scanner/reinstall"]
    );
}

fn export_panel() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let dispositions = use_signal(HashMap::new);
    rsx! {
        AuditReportExportPanel { project_id: "p1".to_string(), dispositions }
        for toast in toasts.read().iter() {
            p { class: "toast-text", "{toast.message}" }
        }
    }
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_pdf_export_offers_reinstall() {
    let refusal = changed_sentence("typst", "pinned/typst-0.14.2/typst");
    let done = "typst was installed again. The changed copy is kept at \
                changed/typst-20261212T101500Z; you may delete it.";
    let server = server_answering("typst", 200, serde_json::json!({ "sentence": done })).await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/product-export"))
        .respond_with(
            ResponseTemplate::new(500)
                .set_body_json(serde_json::json!({ "ok": false, "message": refusal })),
        )
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(export_panel);
    page.until("the export button", |h| h.contains(EXPORT_CONTROL))
        .await;
    page.pump(200).await;
    assert!(!dioxus_ssr::render(&page.vdom).contains("Reinstall typst"));

    page.click(EXPORT_CONTROL);
    page.until("the button", |h| h.contains("Reinstall typst"))
        .await;
    page.click(CTRL_REINSTALL_TOOL);
    page.until("the sentence", |h| h.contains(done)).await;
    assert_eq!(
        reinstalls(&server).await,
        vec!["/api/tools/typst/reinstall"]
    );
}
