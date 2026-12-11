//! Real-click tests for the two triage commits on a client engagement (#785, round 3): Ignore
//! (a baseline pull request) and Tech debt (a ticket). The real results screen is mounted over a
//! stub server holding a saved draft with the decisions already made, Process is clicked, and
//! the assertions read what the operator is told and the requests that went out. A refusal must
//! read as the owner's notice, never as a missing token permission, and it shows directly under
//! Process with the link button, not as a toast (#814).

use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, escaped, posts, refusal_body, Mounted, ToastList,
};
use crate::delivery_notice::{CTRL_PROCESS_TRIAGE, NOTICE};

/// The saved draft the stub serves (the tests run one at a time).
static DRAFT: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);

fn scan() -> Value {
    json!({
        "repos": ["me/api"], "files_scanned": 1, "gated": false, "proposed_rules": [],
        "findings": [{
            "repo": "me/api", "path": "src/a.rs", "line": 3, "rule_id": "R-1",
            "severity": "high", "snippet": "x", "detail": "d", "site_key": "k1"
        }],
    })
}

/// A draft in which the one finding is decided as `state`.
fn set_draft(state: &str) {
    let scan = scan();
    *DRAFT.lock().expect("draft") = json!({
        "scan": scan, "audit": scan,
        "dispositions": { "k1": { "state": state, "reason": "accepted", "bucket": "Later" } },
    });
}

fn screen() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView = serde_json::from_value(scan()).expect("the scan");
    rsx! {
        ScanResults { report }
        ToastList {}
    }
}

fn draft_get(_: &wiremock::Request) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(DRAFT.lock().expect("draft").clone())
}

async fn stub() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(draft_get)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(&server)
        .await;
    for route in ["/api/onboard/ignore", "/api/onboard/ticket"] {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(409).set_body_json(refusal_body()))
            .mount(&server)
            .await;
    }
    server
}

async fn process_and_read(server: &MockServer) -> (String, Vec<String>) {
    let mut page = Mounted::mount(screen);
    page.until("the Process button", |h| h.contains("Process ignored"))
        .await;
    page.pump(300).await;
    page.click(CTRL_PROCESS_TRIAGE);
    let html = page
        .until("the notice", |h| {
            h.contains(&escaped(NOTICE)) || h.contains("failed (needs GitHub")
        })
        .await;
    // #814: under Process, with the link button, once (not also a toast).
    assert_notice_under(&mut page, server, CTRL_PROCESS_TRIAGE).await;
    let sent = posts(server)
        .await
        .into_iter()
        .map(|(p, _)| p)
        .filter(|p| p.contains("/onboard/") && !p.ends_with("/draft") && !p.ends_with("/preflight"))
        .collect();
    (html, sent)
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn ignore_on_a_client_engagement_shows_the_notice_and_sends_one_request() {
    set_draft("Ignored");
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (html, sent) = process_and_read(&server).await;
    assert!(html.contains(&escaped(NOTICE)), "{html}");
    assert!(!html.contains("needs GitHub Issues write"), "{html}");
    assert_eq!(sent, vec!["/api/onboard/ignore".to_string()]);
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn tech_debt_on_a_client_engagement_shows_the_notice_and_sends_one_request() {
    set_draft("TechDebt");
    let server = stub().await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let (html, sent) = process_and_read(&server).await;
    assert!(html.contains(&escaped(NOTICE)), "{html}");
    assert!(!html.contains("needs GitHub Issues write"), "{html}");
    assert_eq!(sent, vec!["/api/onboard/ticket".to_string()]);
}
