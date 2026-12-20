//! #1136: the chat router's pieces on a request that names no project. The real `/api/chat`
//! route handler decides, not a stub: a question with no project open may carry the static doc
//! and rules pieces, and any piece of project data is refused so the client lock is never dodged.

use super::*;

fn post_chat(body: &serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/chat")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// The error text of a refused response, or an empty string when the body has none.
async fn error_text(resp: Response) -> String {
    body_json(resp).await["error"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Send a project-less chat request whose system prompt carries `header` and return the status
/// and the error text.
async fn project_less(header: &str) -> (StatusCode, String) {
    let _env = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-real");
    // The API is a local address that refuses every call at once, so no model is ever reached.
    let _dead_api = crate::api_base::DeadApiGuard::set();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let system = format!("Fixed instructions.\n\nDirectory.\n{header}\npiece body\n");
    let resp = router(state)
        .oneshot(post_chat(
            &serde_json::json!({ "prompt": "What is Camerata?", "system": system }),
        ))
        .await
        .unwrap();
    let status = resp.status();
    (status, error_text(resp).await)
}

/// The home screen chat (no project open) sends doc and rules pieces under the router's header
/// `=== <id> (<description>) ===`. The route must accept them (it may then fail further on, at
/// the dead model API, but never with the "names no project" refusal).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_project_less_question_with_router_piece_headers_is_accepted_by_the_route() {
    for header in [
        "=== technical:1.0-overview (Technical reference, Overview) ===",
        "=== user-guide:3.2-chat (User guide, Chat) ===",
        "=== rules:security (Governance rules, domain security (4 rules)) ===",
    ] {
        let (status, error) = project_less(header).await;
        assert!(
            !error.contains("names no project"),
            "{header} was refused as project data: {status} {error}"
        );
    }
}

/// A project-less request that carries project data is still refused, whatever the header looks
/// like: the project sources, a made-up id and a doc id used as a lookalike prefix.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_project_less_request_with_project_data_is_still_refused_by_the_route() {
    for header in [
        "=== inspection:1.0-x (Inspection results) ===",
        "=== finding:focused (The focused finding) ===",
        "=== state:0.0-x (Development state) ===",
        "=== issues:0.0-x (Pulled issues) ===",
        "=== selected-rules:0.0-x (Selected rules) ===",
        "=== ruleset:0.0-x (Project ruleset) ===",
        "=== technical-evil:1.0-x (a lookalike prefix) ===",
        "=== rulesx:security (a lookalike prefix) ===",
        "=== LAYER 3c: ACTIVE PROJECT SCAN RESULTS ===",
        "=== STORY ===",
        "=== (no id) ===",
    ] {
        let (status, error) = project_less(header).await;
        assert_eq!(status, StatusCode::CONFLICT, "{header}");
        assert!(error.contains("names no project"), "{header}: {error}");
    }
}

// ── The chat context budget is bounded (16,000 to 400,000) ─────────────────────────────────

fn post_budget(tokens: serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/settings/chat-context-budget")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({ "tokens": tokens }).to_string(),
        ))
        .unwrap()
}

/// A number outside the range is refused with a sentence naming the range, and nothing is saved.
#[tokio::test]
async fn a_budget_outside_the_range_is_refused_with_a_sentence_naming_the_range() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    for bad in [0u64, 1, 100, 15_999, 400_001, 500_000, u64::MAX] {
        let resp = router(state.clone())
            .oneshot(post_budget(serde_json::json!(bad)))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::BAD_REQUEST, "{bad}");
        let error = error_text(resp).await;
        assert!(
            error.contains("16,000") && error.contains("400,000"),
            "{bad}: {error}"
        );
        assert_eq!(
            state.settings.chat_context_budget(),
            camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET,
            "{bad} was saved"
        );
    }
}

/// The two ends of the range and the blank (null) are accepted; the route answers the value in
/// effect.
#[tokio::test]
async fn the_ends_of_the_budget_range_and_a_blank_are_accepted() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    for (sent, in_effect) in [
        (serde_json::json!(16_000), 16_000),
        (serde_json::json!(400_000), 400_000),
        (
            serde_json::Value::Null,
            camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET,
        ),
    ] {
        let resp = router(state.clone())
            .oneshot(post_budget(sent.clone()))
            .await
            .unwrap();
        assert_eq!(resp.status(), StatusCode::OK, "{sent}");
        assert_eq!(
            body_json(resp).await["tokens"],
            serde_json::json!(in_effect)
        );
        assert_eq!(state.settings.chat_context_budget(), in_effect);
    }
}

/// The store never holds or reads a value outside the range, so the assembler never sees one.
#[test]
fn the_store_keeps_the_budget_inside_the_range() {
    let store = crate::settings::SettingsStore::new();
    let default = camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET;
    for bad in [0u64, 100, 15_999, 400_001, 10_000_000] {
        store.set_chat_context_budget(Some(bad));
        assert_eq!(store.chat_context_budget(), default, "{bad}");
    }
    store.set_chat_context_budget(Some(16_000));
    assert_eq!(store.chat_context_budget(), 16_000);
    store.set_chat_context_budget(Some(400_000));
    assert_eq!(store.chat_context_budget(), 400_000);
}
