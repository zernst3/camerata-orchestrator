use super::*;
use camerata_ui::app_folder::AppFolder;

// ── in-chatbox model selector: it must NEVER render empty/invisible ────────
// (this selector has regressed away repeatedly; these guard the option-building logic).

// `CAMERATA_BFF_URL` is a process-global env var. Every Tier-2 test below sets it (to a
// mock-server URI) then removes it. `cargo test` runs tests on parallel threads, so two such
// tests overlapping would clobber each other's override and point a helper at the wrong server.
// Every such test carries `#[serial_test::serial(process_env)]`, which serializes them crate-wide
// (and, unlike a std mutex guard, is safe to hold across the test's `.await`s).

// ── Tier-2 UI test: a network helper against a MOCK BFF (wiremock) ──────────
// Verifies add_chat_learning's request CONTRACT: it GETs the active project, then POSTs the
// reply text to that project's /memory with the right body. Points the helper at a fake server
// via the CAMERATA_BFF_URL seam. (The env override is process-global; this is the only test that
// reads bff_base(), so it can't race another helper.)
#[tokio::test]
#[serial_test::serial(process_env)]
async fn add_chat_learning_resolves_active_then_posts_the_reply() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "id": "proj-7", "name": "Acme" })),
        )
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/projects/proj-7/memory"))
        .and(body_json(
            serde_json::json!({ "kind": "decision", "text": "A durable learning." }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::add_chat_learning("A durable learning.").await;

    assert!(ok, "resolves the active project, then posts the learning");
    // `.expect(1)` on the POST mock asserts (on server drop) it was hit once with the exact
    // path + body — i.e. the helper sent {kind, text} to /api/projects/proj-7/memory.
}

// ── Tier-2: send_chat POSTs the right body to /api/chat ───────────────────
// The request CONTRACT for the chat turn is load-bearing: a wrong field name (prompt / model /
// system / history) silently breaks grounding or model selection. body_json asserts every field.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_chat_posts_prompt_model_system_and_history() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .and(body_json(serde_json::json!({
            "prompt": "What is CAM-1 blocked on?",
            "model": "claude-opus-5",
            "system": "SYS PROMPT",
            "project_id": "p-1",
            "history": [
                { "role": "user", "content": "hi" },
                { "role": "assistant", "content": "hello" },
            ],
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            serde_json::json!({ "text": "It is blocked on the gate.", "backend": "cli" }),
        ))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let history = vec![
        super::ChatHistoryTurn {
            role: "user",
            content: "hi".to_string(),
            summary: None,
            project: None,
            sent: SentPieces::default(),
        },
        super::ChatHistoryTurn {
            role: "assistant",
            content: "hello".to_string(),
            summary: None,
            project: None,
            sent: SentPieces::default(),
        },
    ];
    let res = super::send_chat(
        &AppFolder::default(),
        ChatAsk {
            prompt: "What is CAM-1 blocked on?",
            model: "claude-opus-5",
            system: "SYS PROMPT",
            project_id: Some("p-1"),
            history,
            ..ChatAsk::default()
        },
    )
    .await;

    let resp = res.expect("2xx with a valid ChatResp body parses");
    assert_eq!(resp.text, "It is blocked on the gate.");
    assert_eq!(resp.backend, "cli");
}

// send_chat must surface a non-2xx body verbatim (the difference between the user seeing the
// real `claude` CLI error and a generic "no response"). Asserts both the status and the body
// text make it into the Err string.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_chat_surfaces_backend_error_body() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/chat"))
        .respond_with(
            ResponseTemplate::new(500).set_body_string("claude CLI exited 1: rate limited"),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let res = super::send_chat(
        &AppFolder::default(),
        ChatAsk {
            prompt: "hi",
            model: "m",
            system: "s",
            ..ChatAsk::default()
        },
    )
    .await;

    let err = res.expect_err("a 500 must be an Err");
    assert!(
        err.contains("500"),
        "error must include the status; got: {err}"
    );
    assert!(
        err.contains("claude CLI exited 1: rate limited"),
        "error must preserve the backend body verbatim; got: {err}"
    );
}

// ── Tier-2: save_app_chat_model POSTs {model} to /api/settings/chat-model ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_app_chat_model_posts_model_body() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .and(body_json(serde_json::json!({ "model": "claude-sonnet-4" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_app_chat_model(&AppFolder::default(), "claude-sonnet-4").await;

    assert!(ok, "a 2xx response must be reported as success");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_app_chat_model_reports_failure_on_non_2xx() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::save_app_chat_model(&AppFolder::default(), "x").await;

    assert!(
        !ok,
        "a 500 response must be reported as failure (best-effort helper)"
    );
}

// ── Tier-2: fetch_app_chat_model GETs /api/settings and reads chat_model ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_app_chat_model_parses_chat_model_field() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/settings"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(serde_json::json!({ "chat_model": "claude-opus-5" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let model = super::fetch_app_chat_model().await;

    assert_eq!(model, Some("claude-opus-5".to_string()));
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_app_chat_model_returns_none_for_blank_model() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/settings"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "chat_model": "   " })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let model = super::fetch_app_chat_model().await;

    assert_eq!(
        model, None,
        "a blank/whitespace chat_model must read as unset"
    );
}

// ── Tier-2: fetch_models GETs /api/models/registry and builds labels ──────
// Asserts the registry-entry → ModelOption transformation: provider passes through and the
// label is composed (price · tool-use · context · cache). A wrong field here makes the selector
// mislabel models.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_models_parses_registry_and_builds_labels() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/models/registry"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "models": [
                {
                    "id": "claude-opus-5",
                    "display": "Opus",
                    "provider": "claude",
                    "free": false,
                    "tool_use": true,
                    "context": 200000,
                    "price_out": 15.0,
                    "caching": true
                },
                {
                    "id": "ds-free",
                    "display": "DeepSeek",
                    "provider": "openrouter",
                    "free": true,
                    "tool_use": false,
                    "context": 64000,
                    "price_out": 0.0,
                    "caching": false
                }
            ]
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let resp = super::fetch_models().await;

    let resp = resp.expect("registry response must parse into ModelsResp");
    assert_eq!(resp.models.len(), 2);
    // The first claude model is the default.
    assert_eq!(resp.default, "claude-opus-5");
    let opus = resp
        .models
        .iter()
        .find(|m| m.id == "claude-opus-5")
        .expect("opus present");
    assert_eq!(opus.provider, "claude");
    // price_out 15 -> "$15/M"; tool_use -> "tool-use"; 200000 ctx -> "200K"; caching -> "cache".
    assert!(
        opus.label.contains("Opus"),
        "label keeps display name; got {}",
        opus.label
    );
    assert!(
        opus.label.contains("$15/M"),
        "label encodes price; got {}",
        opus.label
    );
    assert!(
        opus.label.contains("tool-use"),
        "label encodes tool-use; got {}",
        opus.label
    );
    assert!(
        opus.label.contains("200K"),
        "label encodes context; got {}",
        opus.label
    );
    assert!(
        opus.label.contains("cache"),
        "label encodes caching; got {}",
        opus.label
    );
    let ds = resp
        .models
        .iter()
        .find(|m| m.id == "ds-free")
        .expect("deepseek present");
    assert!(
        ds.label.contains("FREE"),
        "free models are labelled FREE; got {}",
        ds.label
    );
    assert!(
        ds.label.contains("no-tools"),
        "non-tool models are labelled no-tools; got {}",
        ds.label
    );
}

// ── #95: the catalog names each rule's enforcement kind, read from the corpus ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_rules_catalog_names_each_rules_enforcement_kind() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/corpus-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "ARCH-LAYERS-1", "title": "layering", "domain": "architecture",
              "scope": "all-repos", "enforcement": "architectural", "options": [] },
            { "id": "RUST-FMT-1", "title": "rustfmt", "domain": "rust",
              "scope": "repo-local", "enforcement": "mechanical", "options": [] },
            { "id": "DOC-README-1", "title": "a readme", "domain": "docs",
              "scope": "repo-local", "enforcement": "prose", "options": [] }
        ])))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let catalog = super::fetch_rules_catalog().await.expect("a catalog");
    for line in [
        "- ARCH-LAYERS-1 [architecture · all-repos · architectural]: layering",
        "- RUST-FMT-1 [rust · repo-local · mechanical]: rustfmt",
        "- DOC-README-1 [docs · repo-local · prose]: a readme",
    ] {
        assert!(catalog.contains(line), "{line}\n{catalog}");
    }
    // The catalog is registered as one piece per domain, and a piece keeps the kind field.
    let pieces = rules_pieces(&catalog);
    assert!(pieces.iter().any(|p| p.id() == "rules:rust"
        && p.body()
            .contains("[rust \u{b7} repo-local \u{b7} mechanical]")));
    assert!(pieces.iter().all(|p| p.description().contains("domain")));
}

// ── Tier-2: fetch_rules_catalog GETs /api/corpus-rules and renders a catalog ──
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_rules_catalog_renders_sorted_catalog_lines() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/corpus-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            {
                "id": "SEC-1",
                "title": "no hardcoded secrets",
                "domain": "security",
                "scope": "repo-local",
                "options": [ { "label": "warn" }, { "label": "deny" } ]
            },
            {
                "id": "ARCH-1",
                "title": "layering",
                "domain": "architecture",
                "scope": "all-repos",
                "options": []
            }
        ])))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let catalog = super::fetch_rules_catalog().await;

    let catalog = catalog.expect("non-empty rule corpus yields Some(catalog)");
    assert!(
        catalog.contains("SEC-1"),
        "catalog must name the rule id; got:\n{catalog}"
    );
    // #95: the line carries the enforcement kind as its third field; a rule without one says so.
    assert!(
        catalog.contains("[security · repo-local · kind not stated]"),
        "catalog encodes domain · scope · enforcement kind; got:\n{catalog}"
    );
    assert!(
        catalog.contains("no hardcoded secrets"),
        "catalog includes the title"
    );
    assert!(
        catalog.contains("alternatives: warn / deny"),
        "catalog lists option labels as alternatives"
    );
    // Sorted by (domain, id): architecture sorts before security.
    let arch_pos = catalog.find("ARCH-1").expect("ARCH-1 present");
    let sec_pos = catalog.find("SEC-1").expect("SEC-1 present");
    assert!(
        arch_pos < sec_pos,
        "rules must be sorted by domain then id (architecture before security)"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_rules_catalog_returns_none_for_empty_corpus() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/corpus-rules"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([])))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let catalog = super::fetch_rules_catalog().await;

    assert_eq!(
        catalog, None,
        "an empty corpus must yield None, not an empty catalog string"
    );
}

// ── Tier-2: fetch_uow_snapshot prefers the object-wrapped context endpoint ──
// The dedicated endpoint returns {"ok":true,"project_id":"p-1","units_of_work":[...]}; the helper
// must parse the OBJECT wrapper (parsing it as a bare array was the bug that silently emptied
// dev-state) and check the returned project id in the same read (#1218).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uow_snapshot_parses_object_wrapper_from_context_endpoint() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/development/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project_id": "p-1",
            "units_of_work": [
                { "story_id": "CAM-1", "stage": "development", "updated": "2026-06-24T00:00:00Z" }
            ]
        })))
        .mount(&server)
        .await;
    // The matching project is confirmed by the context response itself: no second read.
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p-1", "name": "n", "memory": []
        })))
        .expect(0)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let snaps = super::fetch_uow_snapshot("p-1").await;

    let snaps = snaps.expect("the context endpoint must yield Some");
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].story_id, "CAM-1");
    assert_eq!(snaps[0].stage, "development");
}

// When the context endpoint is unavailable (404), the helper falls back to the legacy bare-array
// /api/uow endpoint.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_uow_snapshot_falls_back_to_legacy_uow_endpoint() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/development/context"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/uow"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "story_id": "CAM-9", "stage": "intake" }
        ])))
        .mount(&server)
        .await;

    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "p-1", "name": "n", "memory": []
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let snaps = super::fetch_uow_snapshot("p-1").await;

    let snaps = snaps.expect("legacy /api/uow fallback must yield Some");
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].story_id, "CAM-9");
}

// ── #1218: the development context names its project, checked in the same read ──

/// Serve `GET /api/development/context` with one story, CAM-1. When `project_id` is `Some`, the
/// response carries it next to `ok` and `units_of_work`; `None` omits the field (an older server).
async fn mount_development_context(
    server: &wiremock::MockServer,
    project_id: Option<serde_json::Value>,
) {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    let mut body = serde_json::json!({
        "ok": true,
        "units_of_work": [
            { "story_id": "CAM-1", "stage": "development", "updated": "2026-06-24T00:00:00Z" }
        ]
    });
    if let Some(id) = project_id {
        body["project_id"] = id;
    }
    Mock::given(method("GET"))
        .and(path("/api/development/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

/// Mount `GET /api/projects/active` answering project `id`, expecting no call.
async fn mount_unused_active_project(server: &wiremock::MockServer, id: &str) {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": id, "name": "n", "memory": []
        })))
        .expect(0)
        .mount(server)
        .await;
}

/// The context names project p-1, the project the chat context names: the state is added from the
/// one read, with no second read of the active project.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn uow_state_of_the_same_project_is_added_in_one_read() {
    let server = wiremock::MockServer::start().await;
    mount_development_context(&server, Some(serde_json::json!("p-1"))).await;
    mount_unused_active_project(&server, "p-1").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let snaps = super::fetch_uow_snapshot("p-1")
        .await
        .expect("the same project must yield Some");
    assert_eq!(snaps.len(), 1);
    assert_eq!(snaps[0].story_id, "CAM-1");
}

/// The context names project p-2 while the chat context names p-1: the state is refused from the
/// one read, with no second read of the active project.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn uow_state_of_another_project_is_refused_in_one_read() {
    let server = wiremock::MockServer::start().await;
    mount_development_context(&server, Some(serde_json::json!("p-2"))).await;
    mount_unused_active_project(&server, "p-1").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert_eq!(
        super::fetch_uow_snapshot("p-1").await,
        None,
        "another project's development state must not be added"
    );
}

/// A context response with no project id (an older server) confirms nothing: fail closed, with no
/// second read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn uow_state_is_refused_when_the_context_names_no_project() {
    let server = wiremock::MockServer::start().await;
    mount_development_context(&server, None).await;
    mount_unused_active_project(&server, "p-1").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert_eq!(super::fetch_uow_snapshot("p-1").await, None);
}

/// No project is active, so the context answers `project_id: null`: fail closed, with no second
/// read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn uow_state_is_refused_when_the_context_project_is_null() {
    let server = wiremock::MockServer::start().await;
    mount_development_context(&server, Some(serde_json::Value::Null)).await;
    mount_unused_active_project(&server, "p-1").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert_eq!(super::fetch_uow_snapshot("p-1").await, None);
}

/// Mount the legacy fallback: the context endpoint is unavailable (404), `GET /api/uow` answers
/// one story, CAM-9, and `GET /api/projects/active` answers `active`.
async fn mount_legacy_uow_with_active(server: &wiremock::MockServer, active: serde_json::Value) {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    Mock::given(method("GET"))
        .and(path("/api/development/context"))
        .respond_with(ResponseTemplate::new(404))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/uow"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "story_id": "CAM-9", "stage": "intake" }
        ])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(active))
        .mount(server)
        .await;
}

/// The legacy `/api/uow` fallback keeps its second read (PO ruling, 2026-12-16): when the active
/// project is another, the state is refused.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn legacy_uow_state_of_another_active_project_is_refused() {
    let server = wiremock::MockServer::start().await;
    mount_legacy_uow_with_active(
        &server,
        serde_json::json!({
            "id": "p-2", "name": "other", "memory": []
        }),
    )
    .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert_eq!(super::fetch_uow_snapshot("p-1").await, None);
}

/// The legacy `/api/uow` fallback keeps its second read (PO ruling, 2026-12-16): when no project
/// is active (`GET /api/projects/active` answers null), the state is refused.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn legacy_uow_state_is_refused_when_no_project_is_active() {
    let server = wiremock::MockServer::start().await;
    mount_legacy_uow_with_active(&server, serde_json::Value::Null).await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert_eq!(super::fetch_uow_snapshot("p-1").await, None);
}

/// The reason the context check logs names both project ids, and is absent when they match.
#[test]
fn context_project_mismatch_refuses_missing_empty_and_other_projects() {
    use super::context_layers::context_project_mismatch;
    assert_eq!(context_project_mismatch("p-1", Some("p-1")), None);
    let other = context_project_mismatch("p-1", Some("p-2")).expect("a mismatch has a reason");
    assert!(other.contains("p-2") && other.contains("p-1"), "{other}");
    let missing = context_project_mismatch("p-1", None).expect("a missing id is refused");
    assert!(missing.contains("p-1"), "{missing}");
    let empty = context_project_mismatch("p-1", Some("")).expect("an empty id is refused");
    assert!(empty.contains("p-1"), "{empty}");
    let no_project =
        context_project_mismatch("", Some("p-1")).expect("an empty chat project is refused");
    assert!(!no_project.is_empty());
}

/// The reason the guard logs names both project ids, and is absent when they match.
#[test]
fn project_mismatch_names_both_projects_and_is_none_when_they_match() {
    use super::context_layers::{project_mismatch, ActiveProjectLite};
    let other = Ok(Some(ActiveProjectLite {
        id: "p-2".into(),
        memory: vec![],
    }));
    let why = project_mismatch("p-1", &other).expect("a mismatch has a reason");
    assert!(why.contains("p-2") && why.contains("p-1"), "{why}");
    let same = Ok(Some(ActiveProjectLite {
        id: "p-1".into(),
        memory: vec![],
    }));
    assert_eq!(project_mismatch("p-1", &same), None);
}

/// The refusals are worded apart, so the log says which one happened.
#[test]
fn project_mismatch_words_a_failed_read_and_no_active_project_differently() {
    use super::context_layers::project_mismatch;
    let failed = project_mismatch("p-1", &Err("the request failed: refused".into()))
        .expect("a failed read is refused");
    let none = project_mismatch("p-1", &Ok(None)).expect("no active project is refused");
    assert!(
        failed.contains("could not be read") && failed.contains("refused"),
        "{failed}"
    );
    assert!(none.contains("no project is active"), "{none}");
    assert!(!none.contains("could not be read"), "{none}");
    assert!(!failed.contains("no project is active"), "{failed}");
}

/// Mount the open project's context (naming `named`), `GET /api/projects/active` answering
/// `named` (for the learnings read) and the development context naming `state_project`.
async fn mount_send_path(server: &wiremock::MockServer, named: &str, state_project: &str) {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "project_id": named, "project_name": "n"
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": named, "name": "n", "memory": []
        })))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/development/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project_id": state_project,
            "units_of_work": [
                { "story_id": "CAM-1", "stage": "development", "updated": "2026-06-24T00:00:00Z" }
            ]
        })))
        .mount(server)
        .await;
}

/// Run `fut` on a Dioxus runtime, as the panel runs its sends. `build_send_context` reads the
/// app-lifetime pull cache (a global signal), which needs a runtime current. The future is spawned
/// by a probe component in a VirtualDom and driven until it finishes (bounded, so a hang fails).
async fn on_dioxus_runtime<T: 'static>(fut: impl std::future::Future<Output = T> + 'static) -> T {
    use dioxus::prelude::{component, rsx, spawn, use_hook, Element, VirtualDom};
    use std::cell::RefCell;
    use std::rc::Rc;
    thread_local! {
        static JOB: RefCell<Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>>> =
            const { RefCell::new(None) };
    }
    #[component]
    fn Probe() -> Element {
        let job = JOB.with(|j| j.borrow_mut().take());
        let _task = use_hook(move || job.map(spawn));
        rsx! {}
    }
    let done: Rc<RefCell<Option<T>>> = Rc::new(RefCell::new(None));
    let slot = done.clone();
    JOB.with(|j| {
        *j.borrow_mut() = Some(Box::pin(async move {
            let value = fut.await;
            *slot.borrow_mut() = Some(value);
        }));
    });
    let mut vdom = VirtualDom::new(Probe);
    vdom.rebuild_in_place();
    for _ in 0..500 {
        if done.borrow().is_some() {
            break;
        }
        let _ =
            tokio::time::timeout(std::time::Duration::from_millis(10), vdom.wait_for_work()).await;
    }
    let value = done.borrow_mut().take();
    value.expect("the send context was built within the bound")
}

/// The send path (`build_send_context`, what a message is built from): the context names p-1 and
/// the development context names p-2, so no development state rides the send (#1218).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_context_adds_no_uow_state_when_the_development_context_names_another() {
    let server = wiremock::MockServer::start().await;
    mount_send_path(&server, "p-1", "p-2").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ctx = on_dioxus_runtime(super::build_send_context(true, String::new(), None)).await;
    assert_eq!(
        ctx.project_id(),
        Some("p-1"),
        "the context still names the open project"
    );
    assert!(
        ctx.uow.is_empty(),
        "another project's development state rode the send: {:?}",
        ctx.uow
    );
}

/// The twin on the send path: both name p-1, so the story's state is in the send.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn send_context_adds_the_uow_state_when_the_development_context_names_the_same_project() {
    let server = wiremock::MockServer::start().await;
    mount_send_path(&server, "p-1", "p-1").await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ctx = on_dioxus_runtime(super::build_send_context(true, String::new(), None)).await;
    assert_eq!(ctx.project_id(), Some("p-1"));
    assert_eq!(ctx.uow.len(), 1, "{:?}", ctx.uow);
    assert_eq!(ctx.uow[0].story_id, "CAM-1");
}

// ── Tier-2: fetch_project_context GETs /api/projects/active/context ──
// Asserts the projection: identity (id, name, client flag) plus the three sections.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_project_context_projects_identity_and_sections() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project_id": "p-1",
            "client_engagement": true,
            "project_name": "agora-api",
            "scan_results_section": "Total findings: 3\n",
            "selected_rules_section": "Total selected: 2 rule(s)\n",
            "ruleset_summary": "SEC-1: all repos\n"
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = super::fetch_project_context().await.expect("ok context");

    assert_eq!(
        got.project,
        super::OpenProject {
            id: "p-1".into(),
            name: "agora-api".into(),
            client_engagement: true,
            ..super::OpenProject::default()
        }
    );
    assert_eq!(got.scan, Some("Total findings: 3\n".to_string()));
    assert_eq!(
        got.selected_rules,
        Some("Total selected: 2 rule(s)\n".to_string())
    );
    assert_eq!(got.ruleset, Some("SEC-1: all repos\n".to_string()));
}

// When the context reports `ok: false` (no active project) there is no project context.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_project_context_none_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert_eq!(super::fetch_project_context().await, None);
}

// Whitespace-only sections must be filtered to None (empty sections are not meaningful grounding).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_project_context_filters_whitespace_sections() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active/context"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project_id": "p-1",
            "project_name": "   ",
            "scan_results_section": "\n  \t",
            "selected_rules_section": "real\n"
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = super::fetch_project_context().await.expect("ok context");

    assert_eq!(got.project.name, "p-1", "blank name falls back to the id");
    assert!(!got.project.client_engagement);
    assert_eq!(
        got.scan, None,
        "whitespace-only scan section filters to None"
    );
    assert_eq!(got.selected_rules, Some("real\n".to_string()));
    assert_eq!(got.ruleset, None, "absent ruleset_summary is None");
}

// (chat_model_groups tests moved to camerata-ui-core::models — pure, now unit-tested with no
// VirtualDom.)

// ── chat_reply_text: backend errors are surfaced, not hidden ──────────────

#[test]
fn chat_reply_text_shows_backend_error_verbatim() {
    // A real backend failure (e.g. the `claude` CLI error) must be shown to
    // the user, not swallowed into a generic "no response" line.
    let out = chat_reply_text(Err(
        "backend error 500: claude CLI exited 1: rate limited".into()
    ));
    assert!(out.contains("chat failed"), "got: {out}");
    assert!(
        out.contains("claude CLI exited 1: rate limited"),
        "got: {out}"
    );
}

#[test]
fn chat_reply_text_returns_model_text_on_success() {
    let out = chat_reply_text(Ok(ChatResp {
        text: "hello".into(),
        backend: "cli".into(),
        ..ChatResp::default()
    }));
    assert_eq!(out, "hello");
}

#[test]
fn chat_reply_text_flags_empty_success() {
    let out = chat_reply_text(Ok(ChatResp {
        text: "   ".into(),
        backend: "cli".into(),
        ..ChatResp::default()
    }));
    assert!(out.contains("empty response"), "got: {out}");
}

#[test]
fn development_context_response_parses_object_wrapper_not_bare_array() {
    // Locks the server contract: /api/development/context is an OBJECT
    // {"ok":true,"project_id":"p-1","units_of_work":[...]}: parsing it as a bare array was the bug.
    let body = r#"{"ok":true,"project_id":"p-1","units_of_work":[{"story_id":"CAM-1","stage":"development","updated":"2026-06-24T00:00:00Z"}]}"#;
    let parsed: DevelopmentContextResponse =
        serde_json::from_str(body).expect("object wrapper must deserialize");
    assert!(parsed.ok);
    assert_eq!(parsed.project_id.as_deref(), Some("p-1"));
    assert_eq!(parsed.units_of_work.len(), 1);
    assert_eq!(parsed.units_of_work[0].story_id, "CAM-1");
    // A response with no project_id still parses, and names no project.
    let legacy = r#"{"ok":true,"units_of_work":[]}"#;
    let parsed: DevelopmentContextResponse =
        serde_json::from_str(legacy).expect("an absent project_id must deserialize");
    assert_eq!(parsed.project_id, None);
    // And the old bare-array assumption must NOT parse the object (the original bug).
    assert!(
        serde_json::from_str::<Vec<UowSnapshot>>(body).is_err(),
        "object response must NOT parse as a bare array (regression guard)"
    );
}

// (ModelsResp::grouped provider-partitioning tests moved to camerata-ui-core::models.)

// Choosing the id-less fallback option (or the word "default") must post nothing: the
// placeholder is never saved as the app chat model.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn choosing_the_placeholder_option_posts_nothing() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let loaded = Some(camerata_ui_core::models::ModelsResp {
        models: vec![camerata_ui_core::models::ModelOption {
            label: "Opus".into(),
            id: "claude-opus-5".into(),
            provider: "claude".into(),
        }],
        default: String::new(),
        backend: String::new(),
    });
    // Registry not loaded: nothing is savable, not even a real-looking id.
    assert!(!super::persist_chat_choice(&AppFolder::default(), &None, "", None).await);
    assert!(!super::persist_chat_choice(&AppFolder::default(), &None, "default", None).await);
    // Registry loaded: the placeholder and unknown ids are still refused.
    assert!(!super::persist_chat_choice(&AppFolder::default(), &loaded, "", None).await);
    assert!(!super::persist_chat_choice(&AppFolder::default(), &loaded, "default", None).await);
    // (the server mock's expect(0) verifies on drop that no POST was made)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn choosing_a_registry_model_posts_it() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .and(body_json(serde_json::json!({ "model": "claude-opus-5" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let loaded = Some(camerata_ui_core::models::ModelsResp {
        models: vec![camerata_ui_core::models::ModelOption {
            label: "Opus".into(),
            id: "claude-opus-5".into(),
            provider: "claude".into(),
        }],
        default: String::new(),
        backend: String::new(),
    });
    assert!(
        super::persist_chat_choice(&AppFolder::default(), &loaded, "claude-opus-5", None).await
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn choosing_the_router_clears_the_saved_model() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .and(body_json(serde_json::json!({ "model": "" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert!(super::persist_chat_choice(&AppFolder::default(), &None, "router", None).await);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_registry_default_is_the_apps_default_model_not_the_first_listed() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    let entry = |id: &str, display: &str| {
        serde_json::json!({
            "id": id, "display": display, "provider": "claude", "free": false,
            "price_out": 10.0, "tool_use": true, "context": 200000, "caching": true
        })
    };
    Mock::given(method("GET"))
        .and(path("/api/models/registry"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "models": [entry("claude-fable-5-2", "Fable 5.2"), entry("claude-sonnet-5-5", "Sonnet 5.5")]
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let resp = super::fetch_models().await.expect("the registry loads");
    assert_eq!(resp.default, "claude-sonnet-5-5");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn choosing_the_router_inside_a_project_saves_the_router_for_that_project() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p1/step-models"))
        .and(body_json(
            serde_json::json!({ "step": "chat", "model": "router" }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    assert!(super::persist_chat_choice(&AppFolder::default(), &None, "router", Some("p1")).await);
}
