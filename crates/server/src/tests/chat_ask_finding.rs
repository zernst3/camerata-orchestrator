//! #454: the chat that explains a finding. The chat follows the project's own backend (the rule
//! the inspection follows), reads its model from the project's Chat model role, and refuses a
//! question over the per-question input limit before any model is called.

use super::*;

fn post_chat(body: &serde_json::Value) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri("/api/chat")
        .header("content-type", "application/json")
        .body(Body::from(body.to_string()))
        .unwrap()
}

// ── The client project rule: the chat uses the project's backend, as the inspection does ──

/// The inspection of a project runs on the project's own Backend setting
/// (`llm_for_project`). The chat about that project's findings follows the SAME rule: a client
/// engagement whose project is on the API may chat even while the app-level Chat backend is
/// `cli`, and one whose project is on `cli` is refused even while the Chat backend is API.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_chat_follows_the_projects_backend_like_the_inspection() {
    let _env = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-real");
    // The API is a local address that refuses every call at once, naming it (#887).
    let _dead_api = crate::api_base::DeadApiGuard::set();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let p = state.projects.create("Acme client", vec![]).unwrap();
    assert!(p.client_engagement);

    // The project on the API, the app's Chat backend on cli: the inspection would run, and so
    // does the chat.
    state
        .settings
        .set_chat_backend(crate::project::ProjectBackend::Cli);
    let p = state
        .projects
        .set_backend(&p.id, crate::project::ProjectBackend::Api)
        .unwrap();
    assert!(
        state.llm_for_project(Some(&p)).is_ok(),
        "the inspection's rule allows it"
    );
    assert!(
        state.chat_llm_for(Some(&p)).is_ok(),
        "the chat follows the project's backend, not the Chat backend setting"
    );

    // The project on cli, the app's Chat backend on API: the inspection is refused, and so is
    // the chat, over HTTP too, before any model is called.
    state
        .settings
        .set_chat_backend(crate::project::ProjectBackend::Api);
    let p = state
        .projects
        .set_backend(&p.id, crate::project::ProjectBackend::Cli)
        .unwrap();
    let inspection = state
        .llm_for_project(Some(&p))
        .expect_err("the inspection's rule refuses cli on client work");
    let chat = state
        .chat_llm_for(Some(&p))
        .expect_err("the chat is refused the same way");
    assert_eq!(chat, inspection, "one rule, one message");
    let resp = router(state.clone())
        .oneshot(post_chat(
            &serde_json::json!({ "prompt": "hi", "project_id": p.id }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    assert!(body_json(resp).await["error"]
        .as_str()
        .unwrap()
        .contains("`cli` backend"));
}

// ── The chat model as a per-project role ──────────────────────────────────────────────────

#[test]
fn the_chat_model_precedence_puts_the_project_role_between_the_request_and_the_app() {
    assert_eq!(
        resolve_chat_model_for_project(Some("req"), Some("project"), Some("app")),
        "req"
    );
    assert_eq!(
        resolve_chat_model_for_project(Some("  "), Some("project"), Some("app")),
        "project"
    );
    assert_eq!(
        resolve_chat_model_for_project(None, Some(""), Some("app")),
        "app"
    );
    assert_eq!(
        resolve_chat_model_for_project(None, Some("default"), None),
        crate::llm::DEFAULT_MODEL
    );
    // A project that chose the router holds no model: the word is never sent to a backend.
    assert_eq!(
        resolve_chat_model_for_project(None, Some("router"), Some("app")),
        "app"
    );
}

/// The step-models route sets the project's Chat model role (`step: "chat"`) the way it sets the
/// engine's other review roles, and a blank model clears it.
#[tokio::test]
async fn the_step_models_route_sets_and_clears_the_chat_model_role() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let p = state.projects.create("Acme", vec![]).unwrap();
    let set = |model: &str| {
        Request::builder()
            .method("POST")
            .uri(format!("/api/projects/{}/step-models", p.id))
            .header("content-type", "application/json")
            .body(Body::from(
                serde_json::json!({ "step": "chat", "model": model }).to_string(),
            ))
            .unwrap()
    };
    let resp = router(state.clone())
        .oneshot(set("claude-opus-5-5"))
        .await
        .unwrap();
    assert_eq!(body_json(resp).await["ok"], serde_json::json!(true));
    let after = state.projects.get(&p.id).unwrap();
    assert_eq!(after.review.chat_model, "claude-opus-5-5");
    assert_eq!(
        after.review.group_review_model, p.review.group_review_model,
        "the other roles are untouched"
    );
    let resp = router(state.clone()).oneshot(set("  ")).await.unwrap();
    assert_eq!(body_json(resp).await["ok"], serde_json::json!(true));
    assert_eq!(state.projects.get(&p.id).unwrap().review.chat_model, "");
}

/// The chat reads its model from the project's Chat model role when the request carries none:
/// a client engagement whose role names a non-Anthropic model is refused NAMING that model,
/// which only happens if the role was read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_chat_reads_its_model_from_the_projects_chat_model_role() {
    let _env = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-real");
    // The API is a local address that refuses every call at once, naming it (#887).
    let _dead_api = crate::api_base::DeadApiGuard::set();
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let p = state.projects.create("Acme client", vec![]).unwrap();
    state
        .projects
        .set_backend(&p.id, crate::project::ProjectBackend::Api)
        .unwrap();
    let mut review = state.projects.get(&p.id).unwrap().review;
    review.chat_model = "acme-vendor/chat-x".to_string();
    state
        .projects
        .set_review_settings(&p.id, review)
        .unwrap()
        .unwrap();
    // The app-level chat model is a Claude model: if the role were not read, it would pass.
    state
        .settings
        .set_chat_model(Some("claude-opus-5-5".to_string()));
    let resp = router(state.clone())
        .oneshot(post_chat(
            &serde_json::json!({ "prompt": "hi", "model": "", "project_id": p.id }),
        ))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::CONFLICT);
    let why = body_json(resp).await["error"].as_str().unwrap().to_string();
    assert!(why.contains("acme-vendor/chat-x"), "{why}");
}

// ── The per-question input limit ─────────────────────────────────────────────────────────

#[test]
fn the_input_limit_has_a_default_and_is_stored_like_the_other_chat_settings() {
    let store = crate::settings::SettingsStore::new();
    assert_eq!(
        store.chat_input_token_cap(),
        crate::settings::DEFAULT_CHAT_INPUT_TOKEN_CAP
    );
    // The default sits above the guides every question carries (about 4 bytes a token).
    let guides = include_str!("../../../../docs/TECHNICAL.md").len()
        + include_str!("../../../../docs/USER_GUIDE.md").len();
    assert!(
        crate::settings::DEFAULT_CHAT_INPUT_TOKEN_CAP > (guides / 4) as u64,
        "the default must not refuse every question"
    );
    store.set_chat_input_token_cap(Some(1_000));
    assert_eq!(store.chat_input_token_cap(), 1_000);
    store.set_chat_input_token_cap(Some(0));
    assert_eq!(
        store.chat_input_token_cap(),
        crate::settings::DEFAULT_CHAT_INPUT_TOKEN_CAP,
        "0 clears back to the default"
    );
}

#[test]
fn the_refusal_says_how_far_over_and_what_to_do() {
    assert_eq!(chat_input_cap_refusal(1_000, 1_000), None);
    let why = chat_input_cap_refusal(1_500_250, 1_000_000).expect("over");
    assert!(why.contains("about 1,500,250 tokens"), "{why}");
    assert!(why.contains("500,250 over"), "{why}");
    assert!(
        why.contains("limit of 1,000,000 tokens per question"),
        "{why}"
    );
    assert!(why.contains("nothing was sent"), "{why}");
    assert!(why.contains("Start a new chat"), "{why}");
    assert!(why.contains("Settings (Chat input limit)"), "{why}");
    assert!(!why.contains('\u{2014}'), "no em dash: {why}");
}

/// Over the limit the chat refuses BEFORE any model is called (no provider is configured in
/// this test, so reaching one would fail differently), with 413 and the plain message.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_question_over_the_input_limit_is_refused_before_the_model() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state
        .settings
        .set_chat_backend(crate::project::ProjectBackend::Cli);
    // The limit, set over the route the Settings field uses.
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/settings/chat-input-cap")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"tokens":100}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(body_json(resp).await["tokens"], serde_json::json!(100));
    let resp = router(state.clone())
        .oneshot(post_chat(&serde_json::json!({
            "prompt": "x".repeat(1_000),
            "system": "=== technical:1.0-overview (Technical reference, Overview) ===\n",
        })))
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let why = body_json(resp).await["error"].as_str().unwrap().to_string();
    assert!(why.contains("over the chat's limit of 100 tokens"), "{why}");
    // The settings read answers the limit and its default for the field.
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .uri("/api/settings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let s = body_json(resp).await;
    assert_eq!(s["chat_input_token_cap"], serde_json::json!(100));
    assert_eq!(
        s["chat_input_token_cap_default"],
        serde_json::json!(crate::settings::DEFAULT_CHAT_INPUT_TOKEN_CAP)
    );
}

// ── The chat context budget and the router model (#1136) ────────────────────────────────

#[test]
fn the_context_budget_and_router_model_have_defaults_and_are_stored() {
    let store = crate::settings::SettingsStore::new();
    assert_eq!(
        store.chat_context_budget(),
        camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET
    );
    assert_eq!(
        store.chat_router_model(),
        camerata_ui_core::chat_router::DEFAULT_ROUTER_MODEL
    );
    store.set_chat_context_budget(Some(20_000));
    assert_eq!(store.chat_context_budget(), 20_000);
    store.set_chat_context_budget(Some(0));
    assert_eq!(
        store.chat_context_budget(),
        camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET
    );
    store.set_chat_router_model(Some("claude-sonnet-5-5".to_string()));
    assert_eq!(store.chat_router_model(), "claude-sonnet-5-5");
    store.set_chat_router_model(Some("default".to_string()));
    assert_eq!(
        store.chat_router_model(),
        camerata_ui_core::chat_router::DEFAULT_ROUTER_MODEL
    );
}

#[tokio::test]
async fn the_settings_route_reports_and_saves_the_budget_and_router_model() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/settings/chat-context-budget")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"tokens": 30000}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = router(state.clone())
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/settings/chat-router-model")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"model": "claude-sonnet-5-5"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let resp = router(state)
        .oneshot(
            Request::builder()
                .uri("/api/settings")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let s = body_json(resp).await;
    assert_eq!(s["chat_context_budget"], serde_json::json!(30_000));
    assert_eq!(
        s["chat_router_model"],
        serde_json::json!("claude-sonnet-5-5")
    );
    assert_eq!(
        s["chat_context_budget_default"],
        serde_json::json!(camerata_ui_core::chat_router::DEFAULT_CHAT_CONTEXT_BUDGET)
    );
}
