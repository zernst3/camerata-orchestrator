//! A draft save the server refuses is said on screen, in one line with the reason, and never
//! dropped silently (#1579). Mounts the real results view against a fake BFF.

use super::*;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn scan_with(findings: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "repos": ["me/api"], "files_scanned": 1, "findings": findings,
        "proposed_rules": [], "gated": false
    })
}

fn findings() -> serde_json::Value {
    serde_json::json!([
        { "repo": "me/api", "path": "src/a.rs", "line": 9, "rule_id": "R-B",
          "severity": "high", "snippet": "a", "detail": "d", "status": "active",
          "kind": "defect" },
    ])
}

fn results() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView = serde_json::from_value(scan_with(&serde_json::json!([])))
        .expect("the scan the draft belongs to");
    rsx! { ScanResults { report } }
}

async fn pump(vdom: &mut VirtualDom, ms: u64) {
    let until = tokio::time::Instant::now() + Duration::from_millis(ms);
    while tokio::time::Instant::now() < until {
        let _ = tokio::time::timeout(Duration::from_millis(10), vdom.wait_for_work()).await;
        let _ = vdom.render_immediate_to_vec();
    }
}

/// The results screen over a fake server whose draft save answers `save`. Returns the screen.
async fn screen_with_save_answer(save: ResponseTemplate) -> String {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "scan": scan_with(&serde_json::json!([])),
            "audit": scan_with(&findings()),
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(save)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p1", "name": "Acme", "client_name": ""
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p1/decisions"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "decisions": [], "standings": [], "migrated_from_draft": true,
            "latest_run_id": "insp-1"
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut vdom = VirtualDom::new(results);
    vdom.rebuild_in_place();
    pump(&mut vdom, 800).await;
    dioxus_ssr::render(&vdom)
}

const REFUSAL: &str =
    "The review draft is 101 MB, over the limit of 96 MB for one save. It was not saved.";

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_draft_save_is_said_on_screen_with_the_servers_reason() {
    let html = screen_with_save_answer(ResponseTemplate::new(413).set_body_json(
        serde_json::json!({ "ok": false, "code": "body_too_large", "message": REFUSAL }),
    ))
    .await;
    assert!(
        html.contains(&format!("Draft not saved: {REFUSAL}")),
        "the refusal is on screen: {html}"
    );
    assert!(
        !html.contains("Auto-saved at"),
        "a failed save is not shown as saved: {html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refusal_with_no_message_names_the_status() {
    let html = screen_with_save_answer(
        ResponseTemplate::new(413).set_body_string("length limit exceeded"),
    )
    .await;
    assert!(
        html.contains("Draft not saved: the server answered 413 Payload Too Large."),
        "{html}"
    );
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_saved_draft_shows_the_check_and_no_error() {
    let html = screen_with_save_answer(
        ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
    )
    .await;
    assert!(html.contains("Auto-saved at"), "{html}");
    assert!(!html.contains("Draft not saved"), "{html}");
}
