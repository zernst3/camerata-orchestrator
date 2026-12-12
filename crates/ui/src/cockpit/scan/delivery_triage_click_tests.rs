//! Real-click tests for the two triage commits on a client engagement (#785, round 3): Ignore
//! (a baseline pull request) and Tech debt (a ticket). The real results screen is mounted over a
//! stub server holding a saved draft with the decisions already made, Process is clicked, and
//! the assertions read what the operator is told and the requests that went out. A refusal must
//! read as the owner's notice, never as a missing token permission, and it shows directly under
//! Process with the link button, not as a toast (#814).

use serde_json::{json, Value};
use wiremock::matchers::{body_partial_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::*;
use crate::delivery_notice::click_support::{
    assert_notice_under, escaped, posts, refusal_body, Mounted, ToastList,
};
use crate::delivery_notice::{CTRL_PROCESS_TRIAGE, NOTICE};

/// The saved draft the stub serves (the tests run one at a time).
static DRAFT: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);

/// The scan the stub serves. The first repository is the client's; any further repository is
/// another one listed on the same project.
static REPOS: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());

fn scan() -> Value {
    let mut repos = REPOS.lock().expect("repos").clone();
    if repos.is_empty() {
        repos.push("me/api");
    }
    let findings: Vec<Value> = repos
        .iter()
        .enumerate()
        .map(|(i, repo)| {
            json!({
                "repo": repo, "path": "src/a.rs", "line": 3, "rule_id": "R-1",
                "severity": "high", "snippet": "x", "detail": "d", "site_key": format!("k{}", i + 1)
            })
        })
        .collect();
    json!({
        "repos": repos, "files_scanned": 1, "gated": false, "proposed_rules": [],
        "findings": findings,
    })
}

/// A draft in which every finding (one per repository in `repos`) is decided as `state`.
fn set_draft_on(repos: &[&'static str], state: &str) {
    *REPOS.lock().expect("repos") = repos.to_vec();
    let scan = scan();
    let dispositions: serde_json::Map<String, Value> = (1..=repos.len())
        .map(|i| {
            (
                format!("k{i}"),
                json!({ "state": state, "reason": "accepted", "bucket": "Later" }),
            )
        })
        .collect();
    *DRAFT.lock().expect("draft") = json!({
        "scan": scan, "audit": scan, "dispositions": dispositions,
    });
}

/// A draft in which the one finding is decided as `state`.
fn set_draft(state: &str) {
    set_draft_on(&["me/api"], state);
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
    stub_on(&server).await;
    server
}

/// The draft routes and the client's repository refused on both commit routes. Mounted first,
/// so a mock mounted after it for another repository's body is matched only when this one
/// does not apply.
async fn stub_draft(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(draft_get)
        .mount(server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "ok": true })))
        .mount(server)
        .await;
}

async fn stub_on(server: &MockServer) {
    stub_draft(server).await;
    for route in ["/api/onboard/ignore", "/api/onboard/ticket"] {
        Mock::given(method("POST"))
            .and(path(route))
            .respond_with(ResponseTemplate::new(409).set_body_json(refusal_body()))
            .mount(server)
            .await;
    }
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

/// Review round 1 (#814): an internal project lists the client's repository next to its own.
/// Process is refused on the client's repository and fails for a real reason (here a server
/// error, as a missing token is) on the own one. The notice shows under Process and the real
/// failure is still reported; the refusal must not hide it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_refused_repository_does_not_hide_a_real_failure_on_another_repository() {
    set_draft_on(&["acme/client-api", "me/own-api"], "Ignored");
    let server = MockServer::start().await;
    stub_draft(&server).await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ignore"))
        .and(body_partial_json(json!({ "repo": "acme/client-api" })))
        .respond_with(ResponseTemplate::new(409).set_body_json(refusal_body()))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/onboard/ignore"))
        .and(body_partial_json(json!({ "repo": "me/own-api" })))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let mut page = Mounted::mount(screen);
    page.until("the Process button", |h| h.contains("Process ignored"))
        .await;
    page.pump(300).await;
    page.click(CTRL_PROCESS_TRIAGE);
    let html = page
        .until("the notice and the failure", |h| {
            h.contains(&escaped(NOTICE)) && h.contains("failed (needs GitHub")
        })
        .await;
    assert!(
        html.contains("Processed 0; 1 failed (needs GitHub Issues write)."),
        "{html}"
    );
    assert_notice_under(&mut page, &server, CTRL_PROCESS_TRIAGE).await;
    let mut sent: Vec<String> = posts(&server)
        .await
        .into_iter()
        .filter(|(p, _)| p == "/api/onboard/ignore")
        .map(|(_, b)| b["repo"].as_str().unwrap_or_default().to_string())
        .collect();
    sent.sort();
    assert_eq!(
        sent,
        vec!["acme/client-api".to_string(), "me/own-api".to_string()]
    );
}
