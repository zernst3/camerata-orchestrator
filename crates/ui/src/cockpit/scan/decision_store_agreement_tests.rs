//! The Queue and the decision store agree: after Review has written to the store, and while the
//! store does not answer.
//!
//! Review writes its decisions straight to the store. The Queue keeps a copy it read when the
//! results opened, so without a second read a row decided in Review was offered as Unresolved and
//! a group action wrote a second decision over the first. The real screen (`ScanResults`) runs
//! here over a stub server whose store changes while Review is open.

use super::*;
use crate::click_harness::Mounted;
use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const DECISIONS: &str = "/api/projects/p1/decisions";

fn key_of(line: usize) -> String {
    format!("acme/api\0src/a.rs\0{line:016x}\x000")
}

fn row(line: usize) -> serde_json::Value {
    serde_json::json!({
        "repo": "acme/api", "path": "src/a.rs", "line": line, "rule_id": "R-A",
        "severity": "medium", "snippet": format!("code at {line}"), "detail": "d",
        "status": "active", "kind": "defect", "site_key": key_of(line),
    })
}

fn scan_with(findings: &[serde_json::Value]) -> serde_json::Value {
    serde_json::json!({
        "repos": ["acme/api"], "files_scanned": 1, "findings": findings,
        "proposed_rules": [], "gated": false
    })
}

fn results() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    use_context_provider(|| Signal::new(None::<ScanReportView>));
    use_context_provider(|| Signal::new(CockpitView::Stories));
    use_context_provider(|| Signal::new(None::<String>));
    use_context_provider(|| Signal::new(0_usize) as crate::loading::LoadingCount);
    let report: ScanReportView =
        serde_json::from_value(scan_with(&[])).expect("the scan the draft belongs to");
    rsx! { ScanResults { report } }
}

fn false_positive(line: usize) -> Decision {
    Decision {
        ruling_scope: None,
        id: "dec-000001".to_string(),
        key: key_of(line),
        state: DecisionState::FalsePositive,
        reason: "not a token, a test id".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: "2026-12-11T00:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

async fn store_holds(server: &MockServer, decisions: &[Decision]) -> wiremock::MockGuard {
    Mock::given(method("GET"))
        .and(path(DECISIONS))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "decisions": decisions, "standings": [], "migrated_from_draft": true,
            "latest_run_id": "insp-1"
        })))
        .mount_as_scoped(server)
        .await
}

/// What every test's screen reads besides the decision store. `pending` is what the saved draft
/// says the store does not hold yet.
async fn stub(pending: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    answer(
        &server,
        "GET",
        "/api/onboard/draft",
        serde_json::json!({
            "scan": scan_with(&[]), "audit": scan_with(&[row(3), row(7)]), "dispositions": pending
        }),
    )
    .await;
    answer(
        &server,
        "POST",
        "/api/onboard/draft",
        serde_json::json!({ "ok": true }),
    )
    .await;
    answer(
        &server,
        "GET",
        "/api/projects/active",
        serde_json::json!({ "id": "p1", "name": "Acme", "client_name": "" }),
    )
    .await;
    server
}

async fn answer(server: &MockServer, verb: &str, at: &str, body: serde_json::Value) {
    Mock::given(method(verb))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_made_in_review_is_decided_in_the_queue_too() {
    let server = stub(serde_json::json!({})).await;
    let nothing_decided = store_holds(&server, &[]).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut screen = Mounted::mount_app(results);
    screen
        .until("the Queue with two undecided rows", |html| {
            html.contains("Undecided 2 of 2")
        })
        .await;

    // Review is open, and one row is decided there: the store holds it.
    screen.click("review-open");
    screen
        .until("Review", |html| !html.contains("Undecided 2 of 2"))
        .await;
    drop(nothing_decided);
    let _one_decided = store_holds(&server, &[false_positive(3)]).await;

    screen.click("kind-tab-Queue");
    let html = screen
        .until("the Queue counts the decision made in Review", |html| {
            html.contains("Undecided 1 of 2")
        })
        .await;
    assert!(html.contains("FP 1"), "{html}");
}

/// The server is gone while the reviewer decides: the screen says the decision is not stored, and
/// sends it again until the store takes it.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn a_decision_the_store_does_not_answer_is_said_and_sent_again() {
    let confirmed = Disposition {
        state: TriageState::Confirmed,
        ..Disposition::default()
    };
    let server = stub(serde_json::json!({ key_of(3): confirmed })).await;
    let _store = store_holds(&server, &[]).await;
    let out = Mock::given(method("POST"))
        .and(path(DECISIONS))
        .respond_with(ResponseTemplate::new(502))
        .mount_as_scoped(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());

    let mut screen = Mounted::mount_app(results);
    let not_stored = &UNSENT_DECISIONS[..40];
    screen
        .until("the unsent banner", |html| html.contains(not_stored))
        .await;

    drop(out);
    let taken = serde_json::json!({
        "decision": false_positive(3), "replaced": 0, "inherited_count": 0
    });
    answer(&server, "POST", DECISIONS, taken).await;
    screen
        .until("the banner leaves once the store took it", |html| {
            !html.contains(not_stored)
        })
        .await;
    let posts = server.received_requests().await.unwrap_or_default();
    let posts = posts
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == DECISIONS);
    assert!(posts.count() >= 2, "sent again after the first was lost");
}
