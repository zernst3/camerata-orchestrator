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

/// Every request the stub saw, in arrival order, with when it arrived (#1183 part 1: diagnostics).
/// A failed "one request" assertion then says which request came and when, instead of only that
/// the list was wrong. It records only: it never answers, never changes what a test asserts.
static SEEN: std::sync::Mutex<Vec<(std::time::Instant, String, String)>> =
    std::sync::Mutex::new(Vec::new());

/// When the screen was mounted (the zero of the times in the dump).
static MOUNTED_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// A matcher that notes the request and never matches, so the real mocks mounted after it still
/// answer. Mounted first, it sees every request, whichever mock answers it.
struct Recorder;

impl wiremock::Match for Recorder {
    fn matches(&self, request: &wiremock::Request) -> bool {
        SEEN.lock().expect("seen").push((
            std::time::Instant::now(),
            request.method.to_string(),
            request.url.path().to_string(),
        ));
        false
    }
}

/// Start recording on `server`. Call before any other mock is mounted.
async fn record(server: &MockServer) {
    SEEN.lock().expect("seen").clear();
    *MOUNTED_AT.lock().expect("mounted") = None;
    Mock::given(Recorder)
        .respond_with(ResponseTemplate::new(404))
        .mount(server)
        .await;
}

/// The screen is being mounted now: the times in the dump count from here.
fn mark_mounted() {
    *MOUNTED_AT.lock().expect("mounted") = Some(std::time::Instant::now());
}

/// One line per request seen: milliseconds since mount, method and path.
fn dump_requests(
    seen: &[(std::time::Instant, String, String)],
    mounted: Option<std::time::Instant>,
) -> String {
    let Some(zero) = mounted else {
        return "the screen was never mounted".to_string();
    };
    if seen.is_empty() {
        return "no request was seen".to_string();
    }
    seen.iter()
        .map(|(at, method, path)| {
            let ms = at.saturating_duration_since(zero).as_millis();
            format!("  +{ms:>5} ms  {method} {path}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The requests seen so far, as [`dump_requests`] prints them, for an assertion's message.
fn requests_seen() -> String {
    let seen = SEEN.lock().expect("seen").clone();
    let mounted = *MOUNTED_AT.lock().expect("mounted");
    format!(
        "requests seen, from mount:\n{}",
        dump_requests(&seen, mounted)
    )
}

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
    record(server).await;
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
    mark_mounted();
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
    assert_eq!(
        sent,
        vec!["/api/onboard/ignore".to_string()],
        "{}",
        requests_seen()
    );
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
    assert_eq!(
        sent,
        vec!["/api/onboard/ticket".to_string()],
        "{}",
        requests_seen()
    );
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
    mark_mounted();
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
        vec!["acme/client-api".to_string(), "me/own-api".to_string()],
        "{}",
        requests_seen()
    );
}

/// The dump names every request with its time since mount, in order, and says so when there is
/// nothing to show.
#[test]
fn the_request_dump_lists_each_request_with_its_time_since_mount() {
    let zero = std::time::Instant::now();
    let at = |ms: u64| zero + std::time::Duration::from_millis(ms);
    let seen = vec![
        (at(12), "GET".to_string(), "/api/onboard/draft".to_string()),
        (
            at(171),
            "POST".to_string(),
            "/api/onboard/finding-context/batch".to_string(),
        ),
        (
            at(480),
            "POST".to_string(),
            "/api/onboard/ignore".to_string(),
        ),
    ];
    let dump = dump_requests(&seen, Some(zero));
    let lines: Vec<&str> = dump.lines().collect();
    assert_eq!(lines.len(), 3, "{dump}");
    assert!(lines[0].contains("+   12 ms") && lines[0].ends_with("GET /api/onboard/draft"));
    assert!(lines[1].contains("+  171 ms") && lines[1].ends_with("finding-context/batch"));
    assert!(lines[2].contains("+  480 ms") && lines[2].ends_with("POST /api/onboard/ignore"));
    assert_eq!(dump_requests(&[], Some(zero)), "no request was seen");
    assert_eq!(dump_requests(&seen, None), "the screen was never mounted");
}
