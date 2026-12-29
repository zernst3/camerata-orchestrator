//! The buttons with which a person decides on a stopped run and on what the project remembers,
//! pressed on the real components against a mock server: each sends its own word and no other.

use super::*;
use crate::click_harness::Mounted;
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn stopped_run() -> crate::routines::EscalationView {
    serde_json::from_value(serde_json::json!({
        "id": "esc-1", "routine_id": "r1", "routine_name": "dev", "subject_kind": "uow",
        "reason": "TEST-TAMPER-1", "stopped_for": "The agent edited a test assertion.",
        "status": "open", "created": "2026-12-20T00:00:00Z"
    }))
    .expect("an escalation")
}

fn panel() -> Element {
    let mut resolved = use_signal(|| 0);
    rsx! {
        p { "resolved {resolved} times" }
        UowReviewPanel { esc: stopped_run(), on_resolved: move |()| resolved += 1 }
    }
}

/// What the page sent that changes something: the method, the path and the body.
async fn sent(server: &MockServer) -> Vec<(String, String, serde_json::Value)> {
    let all = server.received_requests().await.unwrap_or_default();
    all.iter()
        .filter(|r| r.method.as_str() != "GET")
        .map(|r| {
            let body = serde_json::from_slice(&r.body).unwrap_or_default();
            (r.method.to_string(), r.url.path().to_string(), body)
        })
        .collect()
}

/// Approve goes on, Reject throws the change away and Amend carries the correction. One in the
/// place of another would resume a run that the reviewer stopped.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn each_answer_to_a_stopped_run_sends_its_own_decision() {
    // The buttons after "Ask", in the order they stand.
    for (button, typed, answer, action) in [
        (1, "", "Approved: proceed with the change as-is.", "approve"),
        (2, "Keep the old value.", "Keep the old value.", "amend"),
        (3, "", "Rejected: discard this change and stop.", "reject"),
        (3, "Not this way.", "Not this way.", "reject"),
    ] {
        let server = MockServer::start().await;
        let mut resolved = serde_json::json!({
            "id": "esc-1", "routine_id": "r1", "routine_name": "dev", "subject_kind": "uow",
            "reason": "TEST-TAMPER-1", "stopped_for": "x", "status": "resolved",
            "created": "2026-12-20T00:00:00Z"
        });
        resolved["human_answer"] = answer.into();
        Mock::given(method("POST"))
            .respond_with(ResponseTemplate::new(200).set_body_json(resolved))
            .mount(&server)
            .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount_app(panel);
        page.pump(20).await;
        // The first field is the talk with the lead engineer, the second the decision.
        page.send_nth("input", 1, typed);
        page.pump(20).await;
        page.send_nth("click", button, "");
        page.until("the decision was taken", |html| {
            html.contains("resolved 1 times")
        })
        .await;
        assert_eq!(
            sent(&server).await,
            vec![(
                "POST".to_string(),
                "/api/escalations/esc-1/answer".to_string(),
                serde_json::json!({ "answer": answer, "action": action }),
            )]
        );
    }
}

fn memory() -> Element {
    use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
    let refresh = use_signal(|| 0u32);
    let project: ProjectView = serde_json::from_value(serde_json::json!({
        "id": "p-1", "name": "Acme",
        "memory": [
            { "id": "m-old", "kind": "pattern", "text": "Use one client.", "status": "approved" },
            { "id": "m-new", "kind": "decision", "text": "Keep dates in UTC.", "status": "proposed" }
        ]
    }))
    .expect("a project");
    rsx! {
        p { "read {refresh} times" }
        MemoryEditor { project, refresh }
    }
}

/// A proposed entry can be approved or deleted, an approved one archived or deleted, and each
/// button names the entry it stands beside.
#[tokio::test(flavor = "current_thread")]
#[serial_test::serial(process_env)]
async fn each_memory_button_changes_its_own_entry() {
    // In the order they are drawn: Add, then for each entry its row, Delete and the other button.
    // The proposed entry stands first.
    for (button, wanted, status) in [
        (3, "POST /api/projects/p-1/memory/m-new", Some("approved")),
        (2, "DELETE /api/projects/p-1/memory/m-new", None),
        (6, "POST /api/projects/p-1/memory/m-old", Some("archived")),
        (5, "DELETE /api/projects/p-1/memory/m-old", None),
    ] {
        let server = MockServer::start().await;
        for verb in ["POST", "DELETE"] {
            Mock::given(method(verb))
                .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
                .mount(&server)
                .await;
        }
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount_app(memory);
        page.pump(20).await;
        page.send_nth("click", button, "");
        page.until("the entries are read again", |html| {
            html.contains("read 1 times")
        })
        .await;
        let sent = sent(&server).await;
        let said: Vec<_> = sent
            .iter()
            .map(|(verb, path, body)| (format!("{verb} {path}"), body["status"].as_str()))
            .collect();
        assert_eq!(said, vec![(wanted.to_string(), status)]);
    }
}
