//! #790, round 1 ruling (must-fix 1): the export panel on the page of an earlier inspection acts
//! on that inspection, not on the latest. The real panel, mounted beside no review screen (as the
//! review page mounts it), with an earlier inspection opened: its gate read and its export carry
//! the id, and the server's refusal is what the reviewer sees. The triage log and deep report
//! downloads carry it too.

use std::collections::HashMap;

use camerata_api_types::review_view::{ExportGateView, EARLIER_INSPECTION_READ_ONLY};
use dioxus::prelude::*;
use wiremock::matchers::{method, path, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{fetch_deep_report, fetch_triage_log, AuditReportExportPanel, EXPORT_CONTROL};
use crate::click_harness::Mounted;
use crate::cockpit::review_shell::OpenInspection;

const EARLIER: &str = "insp-early";

/// The panel with an earlier inspection opened, the way the review page opens one, and the
/// toasts it pushes drawn as text.
fn panel_on_the_earlier() -> Element {
    let toasts = use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let opened = use_signal(|| Some(EARLIER.to_string()));
    use_context_provider(|| OpenInspection(opened));
    let dispositions = use_signal(HashMap::new);
    rsx! {
        AuditReportExportPanel { project_id: "p1".to_string(), dispositions }
        for toast in toasts.read().iter() {
            p { class: "toast-text", "{toast.message}" }
        }
    }
}

/// The server: the gate lets the export through, and the export of the earlier inspection is
/// refused as the server refuses it. An export with no id would be the latest's package.
async fn server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/export-gate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ExportGateView::default()))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/product-export"))
        .and(query_param("inspection", EARLIER))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "ok": false, "code": "read_only", "message": EARLIER_INSPECTION_READ_ONLY
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/product-export"))
        .and(query_param_is_missing("inspection"))
        .respond_with(ResponseTemplate::new(500).set_body_json(serde_json::json!({
            "ok": false, "message": "This would have been the latest inspection's package."
        })))
        .mount(&server)
        .await;
    server
}

/// The `inspection` values of the requests made to `route` (blank: none).
async fn ids_sent(server: &MockServer, route: &str) -> Vec<String> {
    server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == route)
        .map(|r| {
            r.url
                .query_pairs()
                .find(|(k, _)| k == "inspection")
                .map(|(_, v)| v.to_string())
                .unwrap_or_default()
        })
        .collect()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_export_panel_on_an_earlier_inspection_exports_that_inspection_and_shows_the_refusal() {
    let server = server().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(panel_on_the_earlier);

    page.until("the export button", |h| h.contains(EXPORT_CONTROL))
        .await;
    page.pump(200).await;
    let gate_reads = ids_sent(&server, "/api/projects/p1/review/export-gate").await;
    assert!(!gate_reads.is_empty(), "the gate was read");
    assert!(
        gate_reads.iter().all(|id| id == EARLIER),
        "the gate read the latest: {gate_reads:?}"
    );

    page.click(EXPORT_CONTROL);
    let html = page
        .until("the refusal", |h| {
            h.contains(EARLIER_INSPECTION_READ_ONLY)
                || h.contains("the latest inspection's package")
        })
        .await;
    assert_eq!(
        ids_sent(&server, "/api/projects/p1/product-export").await,
        vec![EARLIER.to_string()],
        "the export was of the earlier inspection"
    );
    assert!(html.contains(EARLIER_INSPECTION_READ_ONLY), "{html}");
    // The whole answer stands under the button; the message that goes away only points to it.
    let kept = html
        .split("id=\"export-refusal\"")
        .nth(1)
        .unwrap_or_default();
    assert!(kept.contains(EARLIER_INSPECTION_READ_ONLY), "{html}");
    let toast = html.split("toast-text").nth(1).unwrap_or_default();
    assert!(
        toast.contains(camerata_ui_core::export_panel::REFUSED_TOAST),
        "{html}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_triage_log_and_the_deep_report_ask_for_the_opened_inspection() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/triage-log.csv"))
        .and(query_param("inspection", EARLIER))
        .respond_with(ResponseTemplate::new(200).set_body_string("the earlier log"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/triage-log.csv"))
        .and(query_param_is_missing("inspection"))
        .respond_with(ResponseTemplate::new(200).set_body_string("the latest log"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/deep-report"))
        .and(query_param("inspection", EARLIER))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "ok": false, "code": "not_kept", "message": "kept for the latest only"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/deep-report"))
        .and(query_param_is_missing("inspection"))
        .respond_with(ResponseTemplate::new(200).set_body_string("# the latest deep report"))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    assert_eq!(
        fetch_triage_log("p1", Some(EARLIER)).await.as_deref(),
        Ok("the earlier log")
    );
    assert_eq!(
        fetch_triage_log("p1", None).await.as_deref(),
        Ok("the latest log")
    );
    assert!(fetch_deep_report("p1", Some(EARLIER)).await.is_err());
    assert_eq!(
        fetch_deep_report("p1", None).await.as_deref(),
        Ok("# the latest deep report")
    );
}

/// The panel beside a review screen, with the counter every write bumps to have the gate read
/// again.
fn panel_with_a_refresh() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    use_context_provider(|| crate::cockpit::tree::ShellRefresh(refresh));
    let dispositions = use_signal(HashMap::new);
    rsx! {
        AuditReportExportPanel { project_id: "p1".to_string(), dispositions }
    }
}

/// #559: a client export can find holds the gate did not have when the panel read it. The refusal
/// has the gate read again, so the panel shows the held rows and not the button that was refused.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_export_has_the_gate_read_again_and_the_panel_shows_the_new_hold() {
    use camerata_api_types::review_view::{HeldRow, HoldReason};
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/export-gate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ExportGateView::default()))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    let mut after = ExportGateView::default();
    after.held.push(HeldRow {
        key: "k1".to_string(),
        path: "src/db.ts".to_string(),
        line: 4,
        rule_id: "AI-RULE-1".to_string(),
        reason: HoldReason::EvidenceUnverified,
        detail: String::new(),
        node_id: String::new(),
        stopped: None,
    });
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/review/export-gate"))
        .respond_with(ResponseTemplate::new(200).set_body_json(after))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/product-export"))
        .respond_with(ResponseTemplate::new(422).set_body_json(serde_json::json!({
            "ok": false, "message": "the evidence re-check held 1 finding(s) for review: src/db.ts."
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount_app(panel_with_a_refresh);
    page.until("the export button", |h| h.contains(EXPORT_CONTROL))
        .await;
    page.pump(200).await;
    page.click(EXPORT_CONTROL);
    page.until("the held line", |h| {
        h.contains("Export blocked: 1 held row needs a decision")
    })
    .await;
}
