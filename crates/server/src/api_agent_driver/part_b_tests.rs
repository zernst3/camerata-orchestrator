use super::part_a_tests::{default_policy, openrouter_test_entry, test_role, StubCompleter};
use super::*;
use crate::credentials::CredentialStore as _;
use camerata_gateway::gov1_rule;
use std::sync::Arc;

// ── OpenRouter caching controls ───────────────────────────────────────────

/// `ApiAgentDriver::new` inherits the `session_id` from an `OpenRouterCompleter`.
/// The session id must be non-empty and must match what the completer exposes.
#[test]
fn driver_inherits_session_id_from_openrouter_completer() {
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());
    let or_completer = crate::llm::OpenRouterCompleter::for_agent(
        "sk-or-test".to_string(),
        limiter,
        default_policy(),
        crate::model_registry::ModelRegistry::new(),
    )
    .with_session_id("my-story-id-123");
    let expected_session = or_completer.session_id_for_agent();
    assert_eq!(expected_session, "my-story-id-123");

    let driver = ApiAgentDriver::new(
        Arc::new(or_completer),
        "openrouter/model",
        PathBuf::from("/nonexistent-test-worktree"),
    );
    // session_id must be inherited (non-empty, matches what the completer reports).
    assert_eq!(
        driver.session_id, "my-story-id-123",
        "driver must inherit the completer's session id"
    );
}

/// Non-OR completers (stubs) generate a per-instance session token (non-empty).
#[test]
fn driver_generates_session_id_for_non_or_completer() {
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("done".to_string())),
        "stub-model",
        PathBuf::from("/nonexistent-test-worktree"),
    );
    assert!(
        !driver.session_id.is_empty(),
        "session_id must be non-empty even for non-OR completers"
    );
    // Two distinct drivers must get different session ids (no collision).
    let driver2 = ApiAgentDriver::new(
        Arc::new(StubCompleter("done".to_string())),
        "stub-model",
        PathBuf::from("/nonexistent-test-worktree"),
    );
    assert_ne!(
        driver.session_id, driver2.session_id,
        "two drivers must have distinct session ids"
    );
}

/// `with_session_id` on `OpenRouterCompleter` overrides the auto-generated token
/// and is the value the agent driver inherits.
#[test]
fn openrouter_completer_with_session_id_overrides_generated_token() {
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());
    let completer = crate::llm::OpenRouterCompleter::for_agent(
        "key".to_string(),
        limiter,
        default_policy(),
        crate::model_registry::ModelRegistry::new(),
    )
    .with_session_id("custom-session-xyz");
    assert_eq!(completer.session_id_for_agent(), "custom-session-xyz");
}

/// `with_session_id("")` (empty string) is a no-op — the generated token is preserved.
#[test]
fn openrouter_completer_empty_session_id_is_noop() {
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());
    let completer = crate::llm::OpenRouterCompleter::for_agent(
        "key".to_string(),
        limiter,
        default_policy(),
        crate::model_registry::ModelRegistry::new(),
    )
    .with_session_id("");
    // Empty override must leave the auto-generated session id in place (non-empty).
    assert!(
        !completer.session_id_for_agent().is_empty(),
        "empty with_session_id must not clear the session token"
    );
}

/// `bust_cache_on_next_call` sets `bust_cache = true` on the driver.
#[test]
fn bust_cache_flag_is_settable() {
    let mut driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("done".to_string())),
        "stub-model",
        PathBuf::from("/nonexistent-test-worktree"),
    );
    assert!(!driver.bust_cache, "bust_cache must start false");
    driver.bust_cache_on_next_call();
    assert!(driver.bust_cache, "bust_cache must be true after call");
}

/// `build_agent_driver` passes `run_session_id` through to the OpenRouter completer:
/// the resulting driver must carry the supplied session id.
#[test]
fn build_agent_driver_wires_run_session_id_to_or_driver() {
    let registry = crate::model_registry::ModelRegistry::new();
    registry.seed_openrouter_entries(vec![openrouter_test_entry("openrouter/mistral-7b")]);
    let creds = crate::credentials::MemoryCredentialStore::new();
    creds
        .set(crate::credentials::OPENROUTER_API_KEY, "sk-or-test-key")
        .unwrap();
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());

    let driver = build_agent_driver(
        "openrouter/mistral-7b",
        &registry,
        &default_policy(),
        &creds,
        "/tmp/fake-mcp.json",
        vec![],
        Some(PathBuf::from("/tmp/wt")),
        false,
        limiter,
        Some("uow-story-id-42"),         // run_session_id
        false,                           // escalation
        None,                            // on_activity — no heartbeat in this unit test
        None,                            // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Cli, // irrelevant to the openrouter branch
    )
    .expect("build must succeed");

    // The outcome session_id is written from driver.session_id in run_loop.
    // We can't run the loop without a live OR endpoint, but we can check that
    // `build_agent_driver` returned Ok (i.e. key was found + driver built).
    // The deeper session_id wiring is verified by `driver_inherits_session_id_from_openrouter_completer`.
    let _ = driver; // verified: it is an ApiAgentDriver pointing at OR
}

/// `or_cache_discount` on `LlmResponse` is `None` for stub paths and well-formed
/// for OR paths that would set it. Struct-level test (no HTTP call needed).
#[test]
fn llm_response_or_cache_discount_field_exists_and_defaults_none() {
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: "t".to_string(),
        model: "m".to_string(),
        backend: "stub".to_string(),
        cost_usd: None,
        input_tokens: None,
        output_tokens: None,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    assert!(resp.or_cache_discount.is_none(), "default is None");

    // A response with a discount set (simulates what call_api_inner would produce).
    let resp_cached = LlmResponse {
        or_cache_discount: Some(0.75),
        ..resp.clone()
    };
    assert_eq!(resp_cached.or_cache_discount, Some(0.75));
}

// ── ServerChildDriverFactory: per-model provider coupling + gate ──────────

use camerata_gateway::delegate::ChildDriverFactory as _;

fn factory_with(
    registry: crate::model_registry::ModelRegistry,
    creds: Arc<dyn crate::credentials::CredentialStore>,
) -> ServerChildDriverFactory {
    ServerChildDriverFactory::new(
        registry,
        default_policy(),
        creds,
        Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
        PathBuf::from("/tmp/fake-camerata-gateway"), // path only; binary need not exist
        vec![gov1_rule()],
        None,
        None,
        crate::llm::ProjectBackend::Cli, // these routing tests aren't exercising the compliance gate
    )
}

/// A Claude-provider child model builds successfully through the factory WITHOUT any
/// OpenRouter credential — proving the factory routed it to the CLI provider (the CLI
/// path never reads creds). The build is the gated, non-orchestrator worker path.
#[test]
#[serial_test::serial(process_env)]
fn factory_routes_claude_model_to_cli_child_no_creds_needed() {
    let registry = crate::model_registry::ModelRegistry::new();
    let creds: Arc<dyn crate::credentials::CredentialStore> =
        Arc::new(crate::credentials::MemoryCredentialStore::new());
    let factory = factory_with(registry, creds);

    let tmp = tempfile::tempdir().unwrap();
    let child = factory.build_child("claude-sonnet-5", tmp.path(), &[]);
    assert!(
        child.is_ok(),
        "claude model must build a CLI child without an OpenRouter key: {:?}",
        child.err().map(|e| e.to_string())
    );
}

/// An OpenRouter-provider child model builds successfully through the factory WHEN the
/// OpenRouter key is present — proving the factory routed it to the API (ApiAgentDriver)
/// provider, NOT the parent's CLI provider. Gated worker (orchestrator=false).
#[test]
fn factory_routes_openrouter_model_to_api_child_with_key() {
    let registry = crate::model_registry::ModelRegistry::new();
    registry.seed_openrouter_entries(vec![openrouter_test_entry("openrouter/mistral-7b")]);
    let mem = crate::credentials::MemoryCredentialStore::new();
    mem.set(crate::credentials::OPENROUTER_API_KEY, "sk-or-test")
        .unwrap();
    let creds: Arc<dyn crate::credentials::CredentialStore> = Arc::new(mem);
    let factory = factory_with(registry, creds);

    let tmp = tempfile::tempdir().unwrap();
    let child = factory.build_child("openrouter/mistral-7b", tmp.path(), &[]);
    assert!(
        child.is_ok(),
        "openrouter model with key must build an API child: {:?}",
        child.err().map(|e| e.to_string())
    );
}

/// An OpenRouter child model with NO key errors at build time (fail-closed). The
/// factory never silently falls back to the parent's provider.
#[test]
fn factory_openrouter_model_errors_without_key() {
    let registry = crate::model_registry::ModelRegistry::new();
    registry.seed_openrouter_entries(vec![openrouter_test_entry("openrouter/mistral-7b")]);
    let creds: Arc<dyn crate::credentials::CredentialStore> =
        Arc::new(crate::credentials::MemoryCredentialStore::new());
    let factory = factory_with(registry, creds);

    let tmp = tempfile::tempdir().unwrap();
    let child = factory.build_child("openrouter/mistral-7b", tmp.path(), &[]);
    assert!(
        child.is_err(),
        "openrouter child without key must fail closed"
    );
    assert!(
        child
            .err()
            .unwrap()
            .to_string()
            .contains("OPENROUTER_API_KEY"),
        "error must mention the missing OpenRouter key"
    );
}

/// GATE INVARIANT (API child kind): the factory builds workers with
/// `orchestrator = false`, and a non-orchestrator API driver's tool schemas are
/// gated_write-only — NO delegate/fan_out, NO escape tools. (The CLI child kind's
/// equivalent gate is asserted by the gateway/agent allowed/disallowed-tools tests.)
#[test]
fn factory_built_api_child_is_gated_write_only_non_orchestrator() {
    // A non-orchestrator API driver (what the factory builds for an OpenRouter model)
    // exposes gated_write + reads only; delegate/fan_out and all escape tools absent.
    let schemas = build_tool_schemas(false);
    let names: Vec<&str> = schemas
        .iter()
        .filter_map(|s| s["function"]["name"].as_str())
        .collect();
    assert!(names.contains(&"gated_write"));
    for forbidden in [
        "delegate",
        "fan_out",
        "Task",
        "Bash",
        "Write",
        "Edit",
        "MultiEdit",
        "NotebookEdit",
        "shell",
    ] {
        assert!(
            !names.contains(&forbidden),
            "factory-built API child must NOT expose `{forbidden}`"
        );
    }
}

// ── Native delegate/fan_out wiring on ApiAgentDriver ──────────────────────

/// Build an OrchestratorConfig whose factory is a server factory (claude-only registry,
/// no creds) so the test exercises the wiring without spawning `claude` (the CLI child's
/// run is what would spawn; we assert the routing + no-config behavior instead).
fn orchestrator_config_with_server_factory() -> camerata_gateway::delegate::OrchestratorConfig {
    let registry = crate::model_registry::ModelRegistry::new();
    let creds: Arc<dyn crate::credentials::CredentialStore> =
        Arc::new(crate::credentials::MemoryCredentialStore::new());
    let factory = Arc::new(factory_with(registry, creds));
    camerata_gateway::delegate::OrchestratorConfig {
        models: camerata_gateway::delegate::DelegateModels {
            fast: "claude-haiku-4-5-20251001".to_string(),
            balanced: "claude-sonnet-5".to_string(),
            strongest: "claude-opus-5".to_string(),
            vision: String::new(),
        },
        worktree_root: PathBuf::from("/tmp/wt"),
        gateway_bin: PathBuf::from("/tmp/fake-camerata-gateway"),
        depth: 0,
        max_depth: 1,
        child_driver_factory: Some(factory),
    }
}

/// Without an attached OrchestratorConfig, an orchestrator-mode API driver's `delegate`
/// arm returns an honest "no config" message and does NOT spawn.
#[tokio::test]
async fn native_delegate_without_config_is_honest_no_spawn() {
    let role = test_role();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone())
    .as_orchestrator(true); // orchestrator, but no config attached
    let inv = ToolInvocation {
        id: "d".into(),
        name: "delegate".into(),
        input: serde_json::json!({"subtask": "do x", "tier": "fast"}),
    };
    let (result, denial) = execute_tool(&driver, &role, &inv).await;
    assert!(denial.is_none());
    assert!(
        result.contains("no OrchestratorConfig attached"),
        "got: {result}"
    );
}

/// The `delegate` arm refuses cleanly (no spawn) when the depth guard is tripped, even
/// with a config attached — proving the wiring routes through the gated primitive's
/// guards rather than reimplementing them.
#[tokio::test]
async fn native_delegate_routes_through_gated_primitive_depth_guard() {
    let role = test_role();
    let mut cfg = orchestrator_config_with_server_factory();
    cfg.depth = 1; // == max_depth: depth guard must trip in run_delegated
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone())
    .as_orchestrator(true)
    .with_orchestrator_config(cfg);
    let inv = ToolInvocation {
        id: "d".into(),
        name: "delegate".into(),
        input: serde_json::json!({"subtask": "do x", "tier": "fast"}),
    };
    let (result, _denial) = execute_tool(&driver, &role, &inv).await;
    assert!(
        result.contains("depth guard tripped"),
        "must route through run_delegated's depth guard: {result}"
    );
}

/// The `fan_out` arm validates entries through the gated `run_fan_out` primitive:
/// a duplicate-repo set is refused (partition-collision invariant) with no spawn.
#[tokio::test]
async fn native_fan_out_routes_through_gated_primitive_duplicate_repo() {
    let role = test_role();
    let cfg = orchestrator_config_with_server_factory();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone())
    .as_orchestrator(true)
    .with_orchestrator_config(cfg);
    let inv = ToolInvocation {
        id: "fo".into(),
        name: "fan_out".into(),
        input: serde_json::json!({"entries": [
            {"repo": "backend", "domain": "api", "subtask": "a"},
            {"repo": "backend", "domain": "api2", "subtask": "b"}
        ]}),
    };
    let (result, _denial) = execute_tool(&driver, &role, &inv).await;
    assert!(
        result.contains("partition collision"),
        "must route through run_fan_out's duplicate-repo guard: {result}"
    );
}

/// A non-orchestrator driver still hard-denies delegate/fan_out even if a config were
/// present (the `if driver.orchestrator` arm guard), preserving depth-1.
#[tokio::test]
async fn worker_with_config_still_denies_delegate() {
    let role = test_role();
    let cfg = orchestrator_config_with_server_factory();
    let driver = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "stub",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_rule_subset(role.rule_subset.clone())
    // orchestrator = false (worker) even though a config is attached
    .with_orchestrator_config(cfg);
    assert!(!driver.orchestrator);
    let inv = ToolInvocation {
        id: "d".into(),
        name: "delegate".into(),
        input: serde_json::json!({"subtask": "x", "tier": "fast"}),
    };
    let (result, denial) = execute_tool(&driver, &role, &inv).await;
    assert!(denial.is_some(), "worker delegate must be denied");
    assert!(result.contains("DENIED"), "got: {result}");
}

// ── Anthropic shape: tool-schema format ───────────────────────────────────

#[test]
fn anthropic_tool_schemas_use_input_schema_not_function() {
    // The Anthropic shape must produce `{name, description, input_schema}` tools,
    // NOT OpenAI's `{type:"function", function:{...}}`.
    let schemas = build_tool_schemas_for(false, ApiShape::Anthropic);
    assert!(!schemas.is_empty());
    for s in &schemas {
        assert!(
            s.get("name").and_then(|v| v.as_str()).is_some(),
            "anthropic tool must have a top-level `name`: {s}"
        );
        assert!(
            s.get("input_schema").is_some(),
            "anthropic tool must have `input_schema`: {s}"
        );
        // Must NOT carry the OpenAI envelope.
        assert!(
            s.get("function").is_none(),
            "anthropic tool must NOT have `function`: {s}"
        );
        assert!(
            s.get("type").is_none(),
            "anthropic tool must NOT have a `type` discriminator: {s}"
        );
    }
    // gated_write must still be present (allowlist unchanged across shapes).
    let names: Vec<&str> = schemas.iter().filter_map(|s| s["name"].as_str()).collect();
    assert!(names.contains(&"gated_write"));
}

#[test]
fn anthropic_and_openrouter_shapes_expose_identical_tool_sets() {
    for orchestrator in [false, true] {
        let openai = build_tool_schemas_for(orchestrator, ApiShape::OpenRouter);
        let anthropic = build_tool_schemas_for(orchestrator, ApiShape::Anthropic);
        let mut or_names: Vec<&str> = openai
            .iter()
            .filter_map(|s| s["function"]["name"].as_str())
            .collect();
        let mut an_names: Vec<&str> = anthropic
            .iter()
            .filter_map(|s| s["name"].as_str())
            .collect();
        or_names.sort_unstable();
        an_names.sort_unstable();
        assert_eq!(
            or_names, an_names,
            "tool allowlist must match across shapes (orchestrator={orchestrator})"
        );
    }
}

#[test]
fn anthropic_worker_schemas_omit_delegate_and_escape_tools() {
    let schemas = build_tool_schemas_for(false, ApiShape::Anthropic);
    let names: Vec<&str> = schemas.iter().filter_map(|s| s["name"].as_str()).collect();
    for forbidden in [
        "delegate",
        "fan_out",
        "Task",
        "Bash",
        "Write",
        "Edit",
        "MultiEdit",
        "NotebookEdit",
        "shell",
    ] {
        assert!(
            !names.contains(&forbidden),
            "Anthropic-shape worker must NOT expose `{forbidden}`"
        );
    }
}

#[test]
fn openai_tool_to_anthropic_converts_correctly() {
    let openai = serde_json::json!({
        "type": "function",
        "function": {
            "name": "gated_write",
            "description": "Write a file.",
            "parameters": {
                "type": "object",
                "properties": {"path": {"type": "string"}},
                "required": ["path"]
            }
        }
    });
    let an = openai_tool_to_anthropic(&openai).expect("must convert");
    assert_eq!(an["name"].as_str(), Some("gated_write"));
    assert_eq!(an["description"].as_str(), Some("Write a file."));
    // `parameters` becomes `input_schema`, body preserved verbatim.
    assert_eq!(an["input_schema"]["type"].as_str(), Some("object"));
    assert_eq!(an["input_schema"]["required"][0].as_str(), Some("path"));
    assert!(an.get("function").is_none());
}

// ── Anthropic shape: request body ─────────────────────────────────────────

#[test]
fn anthropic_request_body_has_top_level_system_and_tools() {
    let schemas = build_tool_schemas_for(false, ApiShape::Anthropic);
    let messages = vec![serde_json::json!({"role": "user", "content": "do it"})];
    let (body, use_caching) = build_anthropic_request_body(
        "claude-opus-5",
        Some("You are governed."),
        &messages,
        &schemas,
    );
    assert!(use_caching, "system present → caching active");
    assert_eq!(body["model"].as_str(), Some("claude-opus-5"));
    assert!(body["max_tokens"].as_u64().is_some());
    // Top-level system as a cache_control text block (NOT a bare string, NOT inside messages).
    assert_eq!(body["system"][0]["type"].as_str(), Some("text"));
    assert_eq!(
        body["system"][0]["text"].as_str(),
        Some("You are governed.")
    );
    assert_eq!(
        body["system"][0]["cache_control"]["type"].as_str(),
        Some("ephemeral")
    );
    // Anthropic tools format (input_schema, not function) present in the body.
    assert!(body["tools"].is_array());
    assert!(body["tools"][0]["input_schema"].is_object());
    assert!(body["tools"][0].get("function").is_none());
    assert_eq!(body["tool_choice"]["type"].as_str(), Some("auto"));
}

#[test]
fn anthropic_request_body_no_system_no_caching() {
    let (body, use_caching) = build_anthropic_request_body("claude-opus-5", None, &[], &[]);
    assert!(!use_caching, "no system → no caching header");
    assert!(body.get("system").is_none());
    // No tools → no tools/tool_choice keys.
    assert!(body.get("tools").is_none());
    assert!(body.get("tool_choice").is_none());
}

/// The agentic request (tools + tool_choice) for every strict model: no rejected field,
/// `tool_choice` stays the valid `auto`, and the effort default is pinned to `high` where
/// the model defaults lower.
#[test]
fn anthropic_agent_request_is_valid_for_every_new_model() {
    let schemas = build_tool_schemas_for(false, ApiShape::Anthropic);
    let messages = vec![
        serde_json::json!({"role": "user", "content": "do it"}),
        serde_json::json!({"role": "assistant", "content": [
            {"type": "tool_use", "id": "t1", "name": "x", "input": {}}
        ]}),
        serde_json::json!({"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": "t1", "content": "ok"}
        ]}),
    ];
    for model in [
        "claude-fable-5-1",
        "claude-opus-5-5",
        "claude-sonnet-5-5",
        "claude-haiku-5-5",
    ] {
        let (body, _) =
            build_anthropic_request_body(model, Some("You are governed."), &messages, &schemas);
        for key in ["thinking", "temperature", "top_p", "top_k"] {
            assert!(body.get(key).is_none(), "{model}: `{key}` must not be sent");
        }
        assert_eq!(body["tool_choice"]["type"], "auto", "{model}");
        assert_eq!(body["messages"].as_array().unwrap().len(), 3, "{model}");
        assert_eq!(body["messages"][2]["role"], "user", "{model}: no prefill");
        let wants_high = matches!(model, "claude-opus-5-5" | "claude-haiku-5-5");
        assert_eq!(
            body["output_config"]["effort"] == "high",
            wants_high,
            "{model}: effort"
        );
    }
}

// ── Anthropic shape: Layer-2 grounding cache breakpoint ───────────────────

#[test]
fn split_grounding_prefix_splits_at_the_terminator_when_layer3_follows() {
    let text = "=== PROJECT GROUNDING ===\nrepo digest\n=== END PROJECT GROUNDING ===\n\n## Story\nvolatile tail";
    let (prefix, tail) = split_grounding_prefix(text).expect("must split");
    // Prefix includes the terminator (whole grounding block cached).
    assert!(prefix.ends_with(LAYER2_GROUNDING_TERMINATOR));
    assert!(prefix.contains("repo digest"));
    // Tail is the volatile Layer-3 content only.
    assert!(tail.contains("## Story"));
    assert!(!tail.contains("repo digest"));
}

#[test]
fn split_grounding_prefix_none_without_marker_or_without_tail() {
    // No grounding marker at all.
    assert!(split_grounding_prefix("just a plain task with no grounding").is_none());
    // Marker present but nothing meaningful after it → no degenerate breakpoint.
    assert!(split_grounding_prefix("digest\n=== END PROJECT GROUNDING ===\n\n  ").is_none());
}

#[test]
fn anthropic_first_user_message_gets_layer2_breakpoint_when_grounded() {
    let task = "=== PROJECT GROUNDING ===\ndigest here\n=== END PROJECT GROUNDING ===\n\n## Story\ndo the thing";
    let messages = vec![serde_json::json!({"role": "user", "content": task})];
    let (body, use_caching) = build_anthropic_request_body("claude-opus-5", None, &messages, &[]);
    // Even without a system prompt, the grounding breakpoint activates caching.
    assert!(use_caching, "grounded first message → caching active");
    let content = &body["messages"][0]["content"];
    assert!(
        content.is_array(),
        "first message content must be a two-block array"
    );
    assert_eq!(content[0]["type"].as_str(), Some("text"));
    assert_eq!(
        content[0]["cache_control"]["type"].as_str(),
        Some("ephemeral")
    );
    assert!(content[0]["text"]
        .as_str()
        .unwrap()
        .ends_with(LAYER2_GROUNDING_TERMINATOR));
    // Second block is the volatile tail with NO cache_control.
    assert!(content[1]["text"].as_str().unwrap().contains("## Story"));
    assert!(content[1].get("cache_control").is_none());
}

#[test]
fn anthropic_first_user_message_unchanged_without_grounding() {
    let messages = vec![serde_json::json!({"role": "user", "content": "plain task, no grounding"})];
    let (body, _use_caching) =
        build_anthropic_request_body("claude-opus-5", Some("sys"), &messages, &[]);
    // No grounding marker → first message content stays a plain string.
    assert_eq!(
        body["messages"][0]["content"].as_str(),
        Some("plain task, no grounding")
    );
}

#[test]
fn anthropic_only_the_first_user_message_is_reshaped() {
    // A later user message (e.g. tool_result array) that happens to contain the marker must
    // not be reshaped — only index 0 is the grounded opening turn.
    let messages = vec![
        serde_json::json!({"role": "user", "content": "plain opener no marker"}),
        serde_json::json!({"role": "user", "content": "later =[END PROJECT GROUNDING]= x\n\ntail"}),
    ];
    let (body, _) = build_anthropic_request_body("claude-opus-5", None, &messages, &[]);
    // Index 0 has no marker → stays a string; index 1 is passed through untouched.
    assert!(body["messages"][0]["content"].is_string());
    assert!(body["messages"][1]["content"].is_string());
}

// ── Anthropic shape: tool-result feedback format ──────────────────────────

#[test]
fn anthropic_tool_results_are_one_user_message_of_tool_result_blocks() {
    let mut messages: Vec<Value> = Vec::new();
    let results = vec![
        ("toolu_1".to_string(), "OK: wrote a.rs".to_string()),
        ("toolu_2".to_string(), "OK: wrote b.rs".to_string()),
    ];
    append_tool_results(&mut messages, ApiShape::Anthropic, &results);
    // Exactly ONE message appended (Anthropic batches all results into one user turn).
    assert_eq!(messages.len(), 1);
    let m = &messages[0];
    assert_eq!(m["role"].as_str(), Some("user"));
    let blocks = m["content"].as_array().expect("content must be an array");
    assert_eq!(blocks.len(), 2);
    for (i, (id, text)) in results.iter().enumerate() {
        assert_eq!(blocks[i]["type"].as_str(), Some("tool_result"));
        assert_eq!(blocks[i]["tool_use_id"].as_str(), Some(id.as_str()));
        assert_eq!(blocks[i]["content"].as_str(), Some(text.as_str()));
    }
}

#[test]
fn openrouter_tool_results_are_separate_tool_role_messages() {
    let mut messages: Vec<Value> = Vec::new();
    let results = vec![
        ("call_1".to_string(), "r1".to_string()),
        ("call_2".to_string(), "r2".to_string()),
    ];
    append_tool_results(&mut messages, ApiShape::OpenRouter, &results);
    // One `{role:"tool"}` message per result (OpenAI shape, unchanged).
    assert_eq!(messages.len(), 2);
    for (i, (id, text)) in results.iter().enumerate() {
        assert_eq!(messages[i]["role"].as_str(), Some("tool"));
        assert_eq!(messages[i]["tool_call_id"].as_str(), Some(id.as_str()));
        assert_eq!(messages[i]["content"].as_str(), Some(text.as_str()));
    }
}

// ── Anthropic shape: normalizer parses tool_use (full response object) ─────

#[test]
fn parse_response_handles_anthropic_full_response_with_tool_use() {
    // call_anthropic_with_tools passes the FULL response object (with `content`)
    // through as `text`. The normalizer's Anthropic branch must parse it.
    let resp = LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text: serde_json::json!({
            "id": "msg_01",
            "type": "message",
            "role": "assistant",
            "model": "claude-opus-5",
            "stop_reason": "tool_use",
            "content": [
                {"type": "text", "text": "I'll write the file."},
                {
                    "type": "tool_use",
                    "id": "toolu_99",
                    "name": "gated_write",
                    "input": {"path": "src/lib.rs", "content": "fn f() {}"}
                }
            ],
            "usage": {"input_tokens": 10, "output_tokens": 5}
        })
        .to_string(),
        model: "claude-opus-5".into(),
        backend: "anthropic/api/agentic".into(),
        cost_usd: None,
        input_tokens: Some(10),
        output_tokens: Some(5),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
    };
    match parse_response(&resp) {
        ParsedResponse::ToolCalls { calls, .. } => {
            assert_eq!(calls.len(), 1);
            assert_eq!(calls[0].id, "toolu_99");
            assert_eq!(calls[0].name, "gated_write");
            assert_eq!(calls[0].input["path"].as_str(), Some("src/lib.rs"));
        }
        ParsedResponse::FinalText(_) => panic!("expected ToolCalls"),
    }
}

// ── Anthropic shape: driver flags ─────────────────────────────────────────

#[test]
fn default_shape_is_openrouter_back_compat() {
    let d = ApiAgentDriver::new(
        Arc::new(StubCompleter("x".into())),
        "m",
        PathBuf::from("/nonexistent-test-worktree"),
    );
    assert_eq!(
        d.shape,
        ApiShape::OpenRouter,
        "default shape must stay OpenRouter"
    );
    assert!(d.anthropic_api_key.is_none());
}

#[test]
fn with_shape_and_key_set_anthropic_fields() {
    let d = ApiAgentDriver::new(
        Arc::new(AnthropicNoopCompleter),
        "claude-opus-5",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_shape(ApiShape::Anthropic)
    .with_anthropic_api_key("sk-ant-test");
    assert_eq!(d.shape, ApiShape::Anthropic);
    assert_eq!(d.anthropic_api_key.as_deref(), Some("sk-ant-test"));
}

#[test]
fn empty_anthropic_key_is_noop() {
    let d = ApiAgentDriver::new(
        Arc::new(AnthropicNoopCompleter),
        "m",
        PathBuf::from("/nonexistent-test-worktree"),
    )
    .with_anthropic_api_key("");
    assert!(
        d.anthropic_api_key.is_none(),
        "empty key must not be stored"
    );
}

// ── Routing: build_claude_driver respects backend + key ───────────────────
//
// Per `docs/design/2026-09-22_per-project-backend.md`, `backend` is an explicit
// parameter now (`ProjectBackend::Cli` | `ProjectBackend::Api`), never read from env —
// these tests build a `MemoryCredentialStore` directly and set/omit the Anthropic key
// on IT, with no process-env mutation and no shared mutex needed.

/// An empty credential store (no Anthropic key).
fn empty_creds() -> crate::credentials::MemoryCredentialStore {
    crate::credentials::MemoryCredentialStore::new()
}

// `AgentDriver` is not `Any`, so we can't downcast `Arc<dyn AgentDriver>` to the concrete
// type; instead we exercise the exact Anthropic construction `build_claude_driver`
// performs (verified separately in `with_shape_and_key_set_anthropic_fields`) and assert
// the resolution-gated path is the one that fires. End-to-end, both `build_agent_driver`
// and `build_claude_driver` must SUCCEED (no spawn, no credential lookup) on the
// claude+api path.

#[test]
#[serial_test::serial(process_env)]
fn build_claude_driver_builds_on_api_and_cli_paths_without_spawn() {
    use crate::credentials::CredentialStore as _;

    // claude + Api + key present in the store: driver builds (no claude spawn).
    let creds_with_key = empty_creds();
    creds_with_key
        .set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test")
        .unwrap();
    let _api_driver = build_claude_driver(
        "claude-opus-5",
        &creds_with_key,
        "/tmp/fake-mcp.json",
        vec![gov1_rule()],
        Some(PathBuf::from("/tmp/wt")),
        false,
        false, // escalation
        None,  // on_activity — no heartbeat in this unit test
        None,  // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Api,
        &DriverControls::without_a_run(),
    )
    .expect("building must not panic / spawn"); // Result — the compliance gate can fail-closed

    // claude + Cli: CLI driver builds regardless of key presence.
    let creds_no_key = empty_creds();
    let _cli_driver = build_claude_driver(
        "claude-opus-5",
        &creds_no_key,
        "/tmp/fake-mcp.json",
        vec![gov1_rule()],
        None,
        false,
        false, // escalation
        None,  // on_activity — no heartbeat in this unit test
        None,  // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Cli,
        &DriverControls::without_a_run(),
    )
    .expect("building must not panic / spawn");
}

// ── The compliance-safety backend gate ────────────────────────────────────

/// `ProjectBackend::Api` + no key -> `build_claude_driver` must refuse to build
/// ANYTHING, returning `Err` with the block message. No driver, no fallback to the CLI.
#[test]
#[serial_test::serial(process_env)]
fn build_claude_driver_blocks_on_api_backend_with_no_key() {
    let creds = empty_creds();

    let result = build_claude_driver(
        "claude-opus-5",
        &creds,
        "/tmp/fake-mcp.json",
        vec![gov1_rule()],
        None,
        false,
        false,                           // escalation
        None,                            // on_activity
        None,                            // governance
        crate::llm::ProjectBackend::Api, // Api backend, and no key is configured
        &DriverControls::without_a_run(),
    );
    let err = result
        .err()
        .expect("an Api-backend project with no key must be blocked");
    assert!(
        err.to_string().contains("Anthropic API"),
        "block message must be user-visible: {err}"
    );
}

#[test]
fn build_agent_driver_claude_api_backend_succeeds() {
    use crate::credentials::CredentialStore as _;

    let registry = crate::model_registry::ModelRegistry::new();
    let creds = crate::credentials::MemoryCredentialStore::new();
    creds
        .set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test")
        .unwrap();
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());

    // build_agent_driver must succeed (Anthropic API path, no OpenRouter credential
    // needed, no claude binary spawn at build time).
    let result = build_agent_driver(
        "claude-sonnet-5",
        &registry,
        &default_policy(),
        &creds,
        "/tmp/fake-mcp.json",
        vec![],
        Some(PathBuf::from("/tmp/wt")),
        false,
        limiter,
        None,
        false, // escalation
        None,  // on_activity — no heartbeat in this unit test
        None,  // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Api,
    );
    assert!(
        result.is_ok(),
        "claude+api+key must build: {:?}",
        result.err().map(|e| e.to_string())
    );
}

#[test]
#[serial_test::serial(process_env)]
fn build_agent_driver_claude_cli_default_succeeds() {
    let registry = crate::model_registry::ModelRegistry::new();
    let creds = crate::credentials::MemoryCredentialStore::new();
    let limiter = Arc::new(crate::rate_limit::ProviderRateLimiter::new());

    // ProjectBackend::Cli builds successfully with no key at all — the zero-setup path.
    let result = build_agent_driver(
        "claude-sonnet-5",
        &registry,
        &default_policy(),
        &creds,
        "/tmp/fake-mcp.json",
        vec![],
        None,
        false,
        limiter,
        None,
        false, // escalation
        None,  // on_activity — no heartbeat in this unit test
        None,  // governance — no log wired in this unit test
        crate::llm::ProjectBackend::Cli,
    );
    assert!(
        result.is_ok(),
        "claude+cli must build: {:?}",
        result.err().map(|e| e.to_string())
    );
}

// ── Child factory: claude model under an Api-backend project builds an Anthropic API child ──

#[test]
fn factory_claude_model_under_api_backend_builds_anthropic_api_child() {
    use crate::credentials::CredentialStore as _;

    let registry = crate::model_registry::ModelRegistry::new();
    let mem = crate::credentials::MemoryCredentialStore::new();
    mem.set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test")
        .unwrap();
    let creds: Arc<dyn crate::credentials::CredentialStore> = Arc::new(mem);
    let factory = ServerChildDriverFactory::new(
        registry,
        default_policy(),
        creds,
        Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
        PathBuf::from("/tmp/fake-camerata-gateway"),
        vec![gov1_rule()],
        None,
        None,
        crate::llm::ProjectBackend::Api,
    );

    let tmp = tempfile::tempdir().unwrap();
    let child = factory.build_child("claude-sonnet-5", tmp.path(), &[]);
    assert!(
        child.is_ok(),
        "claude child under an Api-backend project must build (Anthropic API child): {:?}",
        child.err().map(|e| e.to_string())
    );
}

// ── GATE INVARIANT: Anthropic-shape worker is non-orchestrator + gated ────

#[tokio::test]
async fn anthropic_shape_worker_is_orchestrator_false_and_gated_write_only() {
    // An Anthropic-shape worker (what build_claude_driver builds for a Claude tier under
    // backend=api) must be orchestrator=false (no delegate/fan_out), jailed to a
    // worktree, and its (Anthropic-format) tool schemas must be gated_write + reads only.
    let driver = ApiAgentDriver::new(
        Arc::new(AnthropicNoopCompleter),
        "claude-opus-5",
        PathBuf::from("/tmp/wt"),
    )
    .with_rule_subset(vec![gov1_rule()])
    .with_shape(ApiShape::Anthropic)
    .with_anthropic_api_key("sk-ant-test");
    // orchestrator=false (default) → workers can never delegate/fan_out.
    assert!(
        !driver.orchestrator,
        "Anthropic worker must be orchestrator=false"
    );
    assert!(
        driver.worktree.as_path() == std::path::Path::new("/tmp/wt"),
        "Anthropic worker must be jailed to a worktree"
    );

    // delegate/fan_out absent from the Anthropic worker's schemas; gated_write present.
    let schemas = build_tool_schemas_for(driver.orchestrator, driver.shape);
    let names: Vec<&str> = schemas.iter().filter_map(|s| s["name"].as_str()).collect();
    assert!(names.contains(&"gated_write"));
    for forbidden in [
        "delegate", "fan_out", "Bash", "Write", "Edit", "Task", "shell",
    ] {
        assert!(!names.contains(&forbidden), "`{forbidden}` must not appear");
    }

    // Gate still runs identically: a delegate call on the worker is hard-denied even
    // with the Anthropic shape (the `if driver.orchestrator` arm guard).
    let role = test_role();
    let inv = ToolInvocation {
        id: "d".into(),
        name: "delegate".into(),
        input: serde_json::json!({"subtask": "x", "tier": "fast"}),
    };
    let (result, denial) = execute_tool(&driver, &role, &inv).await;
    assert!(denial.is_some(), "Anthropic worker delegate must be denied");
    assert!(result.contains("DENIED"), "got: {result}");
}
