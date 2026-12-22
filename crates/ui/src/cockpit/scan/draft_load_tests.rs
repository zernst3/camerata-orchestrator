//! Loading the saved onboarding draft never turns a part it cannot read into "nothing saved":
//! the operator is told, in words, and the draft stays as it is on disk.

use super::*;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn scan() -> serde_json::Value {
    serde_json::json!({
        "repos": ["me/api"], "files_scanned": 1, "findings": [],
        "proposed_rules": [], "gated": false
    })
}

async fn serve(status: u16, body: serde_json::Value) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/onboard/draft"))
        .respond_with(ResponseTemplate::new(status).set_body_json(body))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_malformed_audit_is_an_error_naming_the_saved_review_not_no_draft() {
    // The audit holds `findings` as a number: it cannot be read as a report.
    let server = serve(
        200,
        serde_json::json!({ "scan": scan(), "audit": { "repos": ["me/api"], "findings": 7 } }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let result = load_onboarding_draft().await;
    let Err(error) = result else {
        panic!("a draft whose audit cannot be read must not load as Ok");
    };
    assert!(
        error.unparseable_draft,
        "a draft exists that cannot be read"
    );
    let message = error.message;
    assert!(
        message.starts_with("The saved review in your onboarding draft could not be read"),
        "{message}"
    );
    assert!(message.contains("nothing was deleted"), "{message}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_servers_own_refusal_is_shown_when_the_draft_file_was_unreadable() {
    let server = serve(
        409,
        serde_json::json!({ "ok": false, "code": "draft_unreadable",
            "message": "The saved onboarding draft file could not be read, so no earlier review was restored. The file was kept untouched at /x/onboarding-draft.json.unreadable. Nothing was deleted." }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let error = load_onboarding_draft().await.err().expect("refused");
    assert!(
        !error.unparseable_draft,
        "a refused read is told once; saving goes on"
    );
    let message = error.message;
    assert!(
        message.contains("kept untouched at /x/onboarding-draft.json.unreadable"),
        "{message}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_draft_with_a_readable_audit_loads_it_and_a_null_audit_stays_none() {
    let with = serve(
        200,
        serde_json::json!({ "scan": scan(), "audit": { "repos": ["me/api"], "files_scanned": 1,
            "findings": [], "proposed_rules": [], "gated": false } }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", with.uri());
    let draft = load_onboarding_draft().await.unwrap().expect("a draft");
    assert!(draft.audit.is_some());
    drop(_env);

    let without = serve(200, serde_json::json!({ "scan": scan(), "audit": null })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", without.uri());
    let draft = load_onboarding_draft().await.unwrap().expect("a draft");
    assert!(draft.audit.is_none());
}

/// #1556: the draft the server answers for a project with a finished inspection and no draft
/// names the inspection, and such a draft opens straight onto it; a draft the operator's own scan
/// began still asks "Continue where you left off".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_draft_opened_from_a_saved_inspection_does_not_ask_to_continue() {
    let server = serve(
        200,
        serde_json::json!({ "scan": scan(), "audit": scan(), "audit_adopted": true,
            "from_inspection": "insp-p-1" }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let draft = load_onboarding_draft().await.unwrap().expect("a draft");
    assert_eq!(draft.from_inspection.as_deref(), Some("insp-p-1"));
    assert!(!draft.asks_to_continue());
    drop(_env);

    let mine = serve(200, serde_json::json!({ "scan": scan(), "audit": null })).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", mine.uri());
    let draft = load_onboarding_draft().await.unwrap().expect("a draft");
    assert_eq!(draft.from_inspection, None);
    assert!(draft.asks_to_continue());
}

#[test]
fn the_saved_draft_keeps_the_inspection_mark_and_leaves_it_out_when_there_is_none() {
    let mut draft: OnboardingDraft =
        serde_json::from_value(serde_json::json!({ "scan": scan() })).expect("a draft");
    let saved = serde_json::to_value(&draft).unwrap();
    assert!(
        saved.get("from_inspection").is_none(),
        "an operator's draft is saved as before: {saved}"
    );
    draft.from_inspection = Some("insp-p-1".to_string());
    let saved = serde_json::to_value(&draft).unwrap();
    assert_eq!(saved["from_inspection"], "insp-p-1");
}
