use super::*;
use camerata_ui::app_folder::AppFolder;

// ══════════════════════════════════════════════════════════════════════════
// Tier 2 — network-helper tests (wiremock against a mock BFF).
//
// Each helper here was converted from `crate::BFF_URL` to `crate::bff_base()`
// (the test seam). We point that seam at a wiremock server via the
// CAMERATA_BFF_URL env override, call the helper, and assert the request it
// issues (method + path, and for mutating calls the EXACT body via body_json
// with `.expect(1)` so the body is verified on server drop).
//
// CAMERATA_BFF_URL is process-global, and cargo runs tests on parallel
// threads, so EVERY test that sets it carries `#[serial_test::serial(process_env)]`
// (tokio outer, serial inner) to serialize them crate-wide. `set_var` +
// `remove_var` around the call still bracket the override.
// ══════════════════════════════════════════════════════════════════════════

/// `fetch_usage` GETs /api/usage and parses the cumulative usage snapshot.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_usage_parses_snapshot() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
            .and(path("/api/usage"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "input_tokens": 1000,
                "output_tokens": 500,
                "total_cost_usd": 0.42,
                "calls": 7,
                "by_model": [ { "model": "claude-sonnet-5", "tokens": 1500, "cost": 0.42, "calls": 7 } ],
                "rate_limited": false
            })))
            .mount(&server)
            .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let u = super::super::fetch_usage().await;

    let u = u.expect("usage parses");
    assert_eq!(u.total_tokens(), 1500);
    assert_eq!(u.calls, 7);
    assert!(!u.rate_limited);
    assert_eq!(u.by_model.len(), 1);
    assert_eq!(u.by_model[0].model, "claude-sonnet-5");
}

/// `fetch_active_project` GETs /api/projects/active and flattens the `Option<ProjectView>`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_active_project_parses_and_flattens() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "id": "proj-9", "name": "Acme", "max_iterations": 3
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let p = super::super::fetch_active_project().await;

    let p = p.expect("active project parses");
    assert_eq!(p.id, "proj-9");
    assert_eq!(p.name, "Acme");
    assert_eq!(p.max_iterations, 3);
}

/// `fetch_active_project` returns None when the server reports a `null` active project.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_active_project_null_is_none() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/active"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::Value::Null))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let p = super::super::fetch_active_project().await;

    assert!(p.is_none(), "a null active project flattens to None");
}

/// `create_project` POSTs {name, repos} and reads back the nested `project`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn create_project_posts_name_and_repos() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects"))
        .and(body_json(
            serde_json::json!({ "name": "New", "repos": ["acme/web"] }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "project": { "id": "p-new", "name": "New", "repos": ["acme/web"] }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let p =
        super::super::create_project(&AppFolder::default(), "New", vec!["acme/web".to_string()])
            .await;

    let p = p.expect("project parses from the nested key");
    assert_eq!(p.id, "p-new");
    assert_eq!(p.repos, vec!["acme/web".to_string()]);
}

/// `set_active_project` POSTs {id} and maps a 2xx to true.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_active_project_posts_id() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/active"))
        .and(body_json(serde_json::json!({ "id": "p-7" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::set_active_project(&AppFolder::default(), "p-7").await;

    assert!(ok, "2xx maps to true");
}

/// `set_project_tier_map` POSTs all four bands in one round-trip.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_tier_map_posts_all_bands() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/tier-map"))
        .and(body_json(serde_json::json!({
            "fast": ["haiku-x"],
            "balanced": ["sonnet-x"],
            "strongest": "opus-x",
            "vision": []
        })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let tm = TierMapView {
        strongest: "opus-x".to_string(),
        balanced: vec!["sonnet-x".to_string()],
        fast: vec!["haiku-x".to_string()],
        vision: vec![],
    };
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::set_project_tier_map(&AppFolder::default(), "p-1", &tm).await;

    assert!(ok);
}

/// `set_project_vision_enabled` POSTs {enabled} to the per-project endpoint.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_vision_enabled_posts_flag() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/vision-enabled"))
        .and(body_json(serde_json::json!({ "enabled": true })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::set_project_vision_enabled(&AppFolder::default(), "p-1", true).await;

    assert!(ok);
}

/// `set_project_backend` POSTs {backend} and, on `{ ok: true, project: {..., backend} }`,
/// hands back the server's ECHOED `backend` — not the value the caller asked for. This
/// locks that the control trusts what the server actually persisted rather than assuming
/// its own request succeeded verbatim.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_backend_posts_backend_and_returns_echoed_value() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/backend"))
        .and(body_json(serde_json::json!({ "backend": "api" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project": { "id": "p-1", "name": "Acme", "backend": "api" }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let result =
        super::super::set_project_backend(&AppFolder::default(), "p-1", ProjectBackend::Api).await;

    assert_eq!(result, Some(ProjectBackend::Api));
}

/// `set_project_client_engagement` POSTs both flags and hands back the server's ECHOED
/// values (here the server kept the opt-in off), never the values it asked for.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_client_engagement_posts_both_flags_and_returns_echoed_values() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/client-engagement"))
        .and(body_json(serde_json::json!({
            "client_engagement": true,
            "client_tooling_opt_in": true,
        })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project": {
                "id": "p-1",
                "name": "Acme",
                "client_engagement": true,
                "client_tooling_opt_in": false,
            }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let result =
        super::super::set_project_client_engagement(&AppFolder::default(), "p-1", true, true).await;

    assert_eq!(result, Some((true, false)));
}

/// An `{ ok: false, message: "..." }` response (e.g. unknown project id) must NOT be read
/// as success just because the HTTP status is 200 — `set_project_backend` checks the
/// `ok` field, not only the status code.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_backend_returns_none_on_ok_false() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/does-not-exist/backend"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": false,
            "message": "no such project"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let result = super::super::set_project_backend(
        &AppFolder::default(),
        "does-not-exist",
        ProjectBackend::Api,
    )
    .await;

    assert_eq!(result, None);
}

/// A hard network/transport failure (no mock mounted, connection refused) must also come
/// back as `None`, not a panic.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_backend_returns_none_on_network_failure() {
    // Port 9 is the discard service; nothing answers HTTP there, so the request fails
    // at the transport layer without needing a mock server at all.
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", "http://127.0.0.1:9");
    let result =
        super::super::set_project_backend(&AppFolder::default(), "p-1", ProjectBackend::Api).await;

    assert_eq!(result, None);
}

/// `set_project_step_model` POSTs {step, model} (patch semantics: one step per call).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_step_model_posts_step_and_model() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/step-models"))
        .and(body_json(
            serde_json::json!({ "step": "audit", "model": "claude-opus-5" }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::set_project_step_model(
        &AppFolder::default(),
        "p-1",
        "audit",
        "claude-opus-5",
    )
    .await;

    assert!(ok);
}

/// `set_project_step_model` is a single endpoint parameterised by the `step` string.
/// One test exercises two representative non-fleet step variants (clarification,
/// decomposition) to lock that the step name is passed through verbatim in the body
/// (a per-variant wiremock test would be redundant — same path, same shape).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_step_model_passes_step_name_through_for_each_variant() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    for step in ["clarification", "decomposition"] {
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/p-9/step-models"))
            .and(body_json(
                serde_json::json!({ "step": step, "model": "claude-sonnet-5" }),
            ))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let ok = super::super::set_project_step_model(
            &AppFolder::default(),
            "p-9",
            step,
            "claude-sonnet-5",
        )
        .await;

        assert!(
            ok,
            "step variant `{step}` POSTs its name verbatim and maps 2xx to true"
        );
    }
}

/// `fetch_projects` GETs /api/projects and parses a `Vec<ProjectView>`. Asserts the
/// list is decoded in order and the per-project serde defaults fill in (a bare
/// {id, name} project is valid).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_projects_parses_the_list() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!([
            { "id": "p-1", "name": "Acme", "repos": ["acme/web"] },
            { "id": "p-2", "name": "Globex" }
        ])))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let projects = super::super::fetch_projects().await;

    let projects = projects.expect("the projects list parses");
    assert_eq!(projects.len(), 2);
    assert_eq!(projects[0].id, "p-1");
    assert_eq!(projects[0].repos, vec!["acme/web".to_string()]);
    // The second project omits `repos`; the serde default fills an empty Vec.
    assert_eq!(projects[1].id, "p-2");
    assert_eq!(projects[1].name, "Globex");
    assert!(projects[1].repos.is_empty());
    // `max_iterations` defaults to 1 when absent (back-compat default).
    assert_eq!(projects[1].max_iterations, 1);
}

/// `set_product_brief` POSTs {product_brief}.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_product_brief_posts_text() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/product-brief"))
        .and(body_json(
            serde_json::json!({ "product_brief": "We build X for Y." }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok =
        super::super::set_product_brief(&AppFolder::default(), "p-1", "We build X for Y.").await;

    assert!(ok);
}

/// `add_memory_entry` POSTs {kind, text} to the project memory endpoint.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn add_memory_entry_posts_kind_and_text() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/memory"))
        .and(body_json(
            serde_json::json!({ "kind": "gotcha", "text": "Watch the FK index." }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::add_memory_entry(
        &AppFolder::default(),
        "p-1",
        "gotcha",
        "Watch the FK index.",
    )
    .await;

    assert!(ok);
}

/// `patch_memory_status` POSTs {status} to the per-entry endpoint.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn patch_memory_status_posts_status() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/memory/e-9"))
        .and(body_json(serde_json::json!({ "status": "approved" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok =
        super::super::patch_memory_status(&AppFolder::default(), "p-1", "e-9", "approved").await;

    assert!(ok);
}

/// `save_memory_edit` POSTs {kind, text} to the per-entry endpoint.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_memory_edit_posts_kind_and_text() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/memory/e-9"))
        .and(body_json(
            serde_json::json!({ "kind": "decision", "text": "Edited." }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok =
        super::super::save_memory_edit(&AppFolder::default(), "p-1", "e-9", "decision", "Edited.")
            .await;

    assert!(ok);
}

/// `delete_memory_entry` DELETEs the per-entry endpoint.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn delete_memory_entry_sends_delete() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/projects/p-1/memory/e-9"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::delete_memory_entry(&AppFolder::default(), "p-1", "e-9").await;

    assert!(ok);
}

/// `set_operating_principles` POSTs the full list under {operating_principles}.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_operating_principles_posts_full_list() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/operating-principles"))
        .and(body_json(serde_json::json!({
            "operating_principles": [ { "id": "op-1", "text": "Write tests.", "enabled": true } ]
        })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let principles = vec![super::super::OperatingPrincipleView {
        id: "op-1".to_string(),
        text: "Write tests.".to_string(),
        enabled: true,
    }];
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok =
        super::super::set_operating_principles(&AppFolder::default(), "p-1", &principles).await;

    assert!(ok);
}

/// `set_project_l3_review` POSTs the whole config: enabled, model and the reviewer policy.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_l3_review_posts_enabled_model_and_reviewer_policy() {
    use camerata_api_types::project::{ReviewOnError, ReviewTier};
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/l3-review"))
        .and(body_json(serde_json::json!({
            "enabled": true,
            "model": "claude-opus-5",
            "on_error": "fail_closed",
            "fix_rounds": 1,
            "tier": "strongest"
        })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let config = super::super::L3ReviewView {
        enabled: true,
        model: "claude-opus-5".to_string(),
        on_error: ReviewOnError::FailClosed,
        fix_rounds: 1,
        tier: ReviewTier::Strongest,
    };
    let ok = super::super::set_project_l3_review(&AppFolder::default(), "p-1", &config).await;

    assert!(ok);
}

/// `set_project_stall_thresholds` POSTs {watched_secs, routine_secs}.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn set_project_stall_thresholds_posts_both_secs() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/stall-thresholds"))
        .and(body_json(
            serde_json::json!({ "watched_secs": 90, "routine_secs": 450 }),
        ))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok =
        super::super::set_project_stall_thresholds(&AppFolder::default(), "p-1", 90, 450).await;

    assert!(ok);
}

/// `delete_project` DELETEs /api/projects/:id.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn delete_project_sends_delete() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/projects/p-9"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::delete_project(&AppFolder::default(), "p-9").await;

    assert!(ok.is_ok());
}

/// `fetch_provider` GETs /api/provider and parses the connection view.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_provider_parses_connection() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/provider"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "provider": "github (token)", "live": true
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let p = super::super::fetch_provider().await;

    let p = p.expect("provider parses");
    assert_eq!(p.provider, "github (token)");
    assert!(p.live);
}

/// `fetch_gate_probe` POSTs /api/gate-probe and parses the go/no-go.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_gate_probe_parses_verdict() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/gate-probe"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "go": true,
            "layer1_denied": 5,
            "layer1_total": 5,
            "layer1_clean_allowed": true,
            "layer2_bounced": true,
            "layer2_clean": true
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let r = super::super::fetch_gate_probe().await;

    let r = r.expect("gate probe parses");
    assert!(r.go);
    assert_eq!(r.layer1_denied, 5);
    assert!(r.layer1_clean_allowed);
    assert!(r.layer2_clean);
}

/// `fetch_updates_check` GETs /api/updates/check and parses the nested `app`
/// update info, matching the real server envelope shape.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_updates_check_parses_update_info() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
            .and(path("/api/updates/check"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "app": {
                    "current_version": "0.4.1",
                    "latest_version": "0.4.2",
                    "update_available": true,
                    "release_url": "https://github.com/zernst3/camerata-orchestrator/releases/tag/v0.4.2"
                },
                "rule_drift": []
            })))
            .mount(&server)
            .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let rel = super::super::fetch_updates_check()
        .await
        .and_then(|u| u.app);

    let rel = rel.expect("release parses");
    assert_eq!(rel.current_version, "0.4.1");
    assert_eq!(rel.latest_version, "0.4.2");
    assert!(rel.update_available);
    assert_eq!(
        rel.release_url,
        "https://github.com/zernst3/camerata-orchestrator/releases/tag/v0.4.2"
    );
}

/// `fetch_updates_check` carries the operator-only `corpus_freshness` object through; a
/// server that predates it (key absent) or cannot tell (`null`) yields `None`, never a
/// fabricated "all clear" or "all unconfirmed".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_updates_check_parses_corpus_freshness_and_tolerates_its_absence() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/updates/check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "app": serde_json::Value::Null,
            "rule_drift": [],
            "corpus_freshness": {
                "overdue": [{ "domain": "go", "days_since": 111, "threshold_days": 90 }],
                "due_soon": [{ "domain": "rust", "days_remaining": 3 }],
                "never_confirmed_count": 2
            }
        })))
        .mount(&server)
        .await;
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let got = super::super::fetch_updates_check().await.expect("parses");
    let cf = got.corpus_freshness.expect("corpus_freshness present");
    assert_eq!(cf.overdue[0].domain, "go");
    assert_eq!(cf.due_soon[0].days_remaining, 3);
    assert_eq!(cf.never_confirmed_count, 2);

    let older = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/updates/check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true, "app": serde_json::Value::Null, "rule_drift": []
        })))
        .mount(&older)
        .await;
    let _env2 = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", older.uri());
    let got = super::super::fetch_updates_check().await.expect("parses");
    assert!(got.corpus_freshness.is_none());
}

/// A failing GitHub check surfaces `app: null`; the fetcher yields `None`
/// rather than a bogus update banner.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_updates_check_app_none_when_app_null() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/updates/check"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "app": serde_json::Value::Null,
            "rule_drift": []
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let rel = super::super::fetch_updates_check()
        .await
        .and_then(|u| u.app);

    assert!(rel.is_none());
}

/// `fetch_feature_flags` GETs /api/feature-flags and parses the flag map.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_feature_flags_parses_map() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/feature-flags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "soc2": true })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let flags = super::super::fetch_feature_flags().await;

    assert!(flags.soc2, "soc2 flag parses from the server");
}

/// `fetch_feature_flags` degrades to an all-off default when the endpoint 500s.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_feature_flags_defaults_on_error() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/feature-flags"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let flags = super::super::fetch_feature_flags().await;

    assert!(
        !flags.soc2,
        "an error degrades to all-off (the conservative default)"
    );
}

/// `fetch_app_chat_model` GETs /api/settings and returns the non-empty chat model.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_app_chat_model_returns_non_empty() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "chat_model": "claude-opus-5"
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let m = super::super::fetch_app_chat_model().await;

    assert_eq!(m.as_deref(), Some("claude-opus-5"));
}

/// `save_app_chat_model` POSTs {model} to /api/settings/chat-model.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn save_app_chat_model_posts_model() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/settings/chat-model"))
        .and(body_json(serde_json::json!({ "model": "claude-sonnet-5" })))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let ok = super::super::save_app_chat_model(&AppFolder::default(), "claude-sonnet-5").await;

    assert!(ok);
}

/// `fetch_reconcile` POSTs to /api/projects/:id/reconcile and reads `applied` when `ok`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_reconcile_reads_applied_when_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/reconcile"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "applied": [
                { "id": "RULE-1", "repo": "acme/web", "title": "No secrets", "summary": "s" }
            ]
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let applied = super::super::fetch_reconcile(&AppFolder::default(), "p-1").await;

    let applied = applied.expect("applied list parses");
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].id, "RULE-1");
    assert_eq!(applied[0].repo, "acme/web");
}

/// `fetch_reconcile` returns None when the server reports `ok: false`.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn fetch_reconcile_none_when_not_ok() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/reconcile"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let applied = super::super::fetch_reconcile(&AppFolder::default(), "p-1").await;

    assert!(applied.is_none(), "ok:false yields None");
}

/// `apply_model_profile` POSTs {profile} and returns the JSON body.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_model_profile_posts_profile() {
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/p-1/model-profile"))
        .and(body_json(serde_json::json!({ "profile": "max_quality" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let v = super::super::apply_model_profile(&AppFolder::default(), "p-1", "max_quality").await;

    let v = v.expect("apply returns a JSON body");
    assert_eq!(v.get("ok").and_then(|b| b.as_bool()), Some(true));
}

/// `preview_model_profile` GETs the preview endpoint with the profile query param.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn preview_model_profile_gets_with_query() {
    use wiremock::matchers::{method, path, query_param};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/projects/p-1/model-profile/preview"))
        .and(query_param("profile", "balanced"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "preview": true })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let v = super::super::preview_model_profile("p-1", "balanced").await;

    let v = v.expect("preview returns a JSON body");
    assert_eq!(v.get("preview").and_then(|b| b.as_bool()), Some(true));
}

/// `start_dev_run` POSTs the tier_map body to the story-run path and returns
/// Started with the run id. (Uses a plain story id; `enc_seg`'s percent-encoding
/// is unit-tested separately so this test's path is unambiguous.)
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_dev_run_started_returns_run_id() {
    use super::super::StartRunOutcome;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/stories/CAM-7/run"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "run_id": "run-7" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let tm = TierMapView::default();
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let outcome = super::super::start_dev_run(&AppFolder::default(), "CAM-7", &tm, false).await;

    match outcome {
        StartRunOutcome::Started(id) => assert_eq!(id, "run-7"),
        _ => panic!("expected Started"),
    }
}

/// `enc_seg` percent-encodes the reserved chars in `owner/repo#num` story ids so the
/// '/' doesn't break single-segment routing and the '#' isn't dropped as a fragment.
#[test]
fn enc_seg_encodes_slash_and_hash() {
    assert_eq!(super::super::enc_seg("acme/web#42"), "acme%2Fweb%2342");
    // Unreserved chars pass through unchanged.
    assert_eq!(super::super::enc_seg("CAM-7_v.1~x"), "CAM-7_v.1~x");
}

/// `start_dev_run` maps a 409 with a reason to Blocked(reason).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_dev_run_409_is_blocked_with_reason() {
    use super::super::StartRunOutcome;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/stories/s-1/run"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "reason": "Decisions are not all approved."
        })))
        .mount(&server)
        .await;

    let tm = TierMapView::default();
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let outcome = super::super::start_dev_run(&AppFolder::default(), "s-1", &tm, false).await;

    match outcome {
        StartRunOutcome::Blocked(reason) => {
            assert_eq!(reason, "Decisions are not all approved.")
        }
        _ => panic!("expected Blocked"),
    }
}

/// Mount `GET /api/uow/:id` returning a unit with `branch` and Intake `repos`.
async fn mount_uow(
    server: &wiremock::MockServer,
    story: &str,
    branch: Option<&str>,
    repos: serde_json::Value,
) {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, ResponseTemplate};
    Mock::given(method("GET"))
        .and(path(format!("/api/uow/{story}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "story_id": story,
            "branch": branch,
            "intake": { "context": "", "repos": repos },
        })))
        .mount(server)
        .await;
}

/// Gap 1: starting development records the unit's branch from its single Intake repo
/// (`POST /api/uow/:id/branch`) before the run starts, so the server's brownfield
/// implementer works in that repository instead of the greenfield scaffolder.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_dev_run_records_the_intake_branch_before_starting() {
    use super::super::StartRunOutcome;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    mount_uow(
        &server,
        "s-9",
        None,
        serde_json::json!([{ "repo": "acme/api",
                "branch": { "mode": "new_from_base", "base": "main", "new_name": "" } }]),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/api/uow/s-9/branch"))
        .and(body_json(serde_json::json!({ "branch": "camerata/s-9" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({})))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/stories/s-9/run"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "run_id": "run-9" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let outcome =
        super::super::start_dev_run(&AppFolder::default(), "s-9", &TierMapView::default(), false)
            .await;

    assert!(matches!(outcome, StartRunOutcome::Started(ref id) if id == "run-9"));
}

/// Gap 1: a unit with no Intake repo records no branch, and the server's refusal reason
/// reaches the console as `Blocked(reason)` instead of a silent scaffold.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_dev_run_without_an_intake_repo_surfaces_the_no_repository_reason() {
    use super::super::StartRunOutcome;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    mount_uow(&server, "s-10", None, serde_json::json!([])).await;
    Mock::given(method("POST"))
        .and(path("/api/uow/s-10/branch"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/stories/s-10/run"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "reason": "This unit of work has no repository selected."
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let outcome = super::super::start_dev_run(
        &AppFolder::default(),
        "s-10",
        &TierMapView::default(),
        false,
    )
    .await;

    match outcome {
        StartRunOutcome::Blocked(reason) => assert!(reason.contains("no repository")),
        _ => panic!("expected Blocked"),
    }
}

/// A branch already recorded (an earlier run committed to it) is kept, not re-derived.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_dev_run_keeps_an_already_recorded_branch() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    mount_uow(
        &server,
        "s-11",
        Some("feature/earlier"),
        serde_json::json!([{ "repo": "acme/api",
                "branch": { "mode": "new_from_base", "base": "main", "new_name": "" } }]),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/api/uow/s-11/branch"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/stories/s-11/run"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "run_id": "r" })),
        )
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let _ = super::super::start_dev_run(
        &AppFolder::default(),
        "s-11",
        &TierMapView::default(),
        false,
    )
    .await;
}

/// When the server refuses the branch record (400 invalid name, 409 repo outside the
/// project), starting development surfaces ITS message as the blocked reason and does not
/// start a run that cannot work.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn start_dev_run_surfaces_the_servers_branch_refusal_and_starts_no_run() {
    use super::super::StartRunOutcome;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    for (status, reason) in [
            (400u16, "`..` is not a valid branch name: it contains `..`."),
            (
                409u16,
                "This unit of work belongs to `other/web`, which is not one of the active project's repositories.",
            ),
        ] {
            let server = MockServer::start().await;
            mount_uow(
                &server,
                "s-12",
                None,
                serde_json::json!([{ "repo": "acme/api",
                    "branch": { "mode": "existing", "branch_name": ".." } }]),
            )
            .await;
            Mock::given(method("POST"))
                .and(path("/api/uow/s-12/branch"))
                .respond_with(
                    ResponseTemplate::new(status)
                        .set_body_json(serde_json::json!({ "reason": reason })),
                )
                .expect(1)
                .mount(&server)
                .await;
            Mock::given(method("POST"))
                .and(path("/api/stories/s-12/run"))
                .respond_with(
                    ResponseTemplate::new(200).set_body_json(serde_json::json!({ "run_id": "r" })),
                )
                .expect(0)
                .mount(&server)
                .await;

            let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
            let outcome = super::super::start_dev_run(&AppFolder::default(), "s-12", &TierMapView::default(), false).await;

            match outcome {
                StartRunOutcome::Blocked(message) => assert_eq!(message, reason),
                _ => panic!("expected Blocked with the server's reason for HTTP {status}"),
            }
        }
}

/// `begin_investigation_run` POSTs {model} and returns Started with the run id.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn begin_investigation_run_started_posts_model() {
    use super::super::BeginInvestigationOutcome;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/s-1/begin-investigation"))
        .and(body_json(serde_json::json!({ "model": "claude-opus-5" })))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "run_id": "run-3", "story_id": "s-1"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let outcome =
        super::super::begin_investigation_run(&AppFolder::default(), "s-1", "claude-opus-5").await;

    match outcome {
        BeginInvestigationOutcome::Started(id) => assert_eq!(id, "run-3"),
        _ => panic!("expected Started"),
    }
}

/// `begin_investigation_run` maps a 409 with a reason to Blocked(reason).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn begin_investigation_run_409_is_blocked() {
    use super::super::BeginInvestigationOutcome;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/uow/s-1/begin-investigation"))
        .respond_with(ResponseTemplate::new(409).set_body_json(serde_json::json!({
            "reason": "Not at intake."
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let outcome = super::super::begin_investigation_run(&AppFolder::default(), "s-1", "m").await;

    match outcome {
        BeginInvestigationOutcome::Blocked(reason) => assert_eq!(reason, "Not at intake."),
        _ => panic!("expected Blocked"),
    }
}

/// `import_project_payload` merges the `overwrite` flag and parses an Imported result.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn import_project_payload_imported() {
    use super::super::ImportResult;
    use wiremock::matchers::{body_json, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    // The helper parses the payload, inserts overwrite:true, and re-serialises.
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .and(body_json(
            serde_json::json!({ "name": "Imp", "overwrite": true }),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "ok": true,
            "project": { "id": "p-imp", "name": "Imp" }
        })))
        .expect(1)
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let res =
        super::super::import_project_payload(&AppFolder::default(), r#"{"name":"Imp"}"#, true)
            .await;

    match res {
        ImportResult::Imported(p, _) => assert_eq!(p.id, "p-imp"),
        _ => panic!("expected Imported"),
    }
}

/// `import_project_payload` surfaces a name-collision Conflict (with name + payload).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn import_project_payload_conflict() {
    use super::super::ImportResult;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/projects/import"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "conflict": true, "name": "Existing"
        })))
        .mount(&server)
        .await;

    let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
    let res = super::super::import_project_payload(
        &AppFolder::default(),
        r#"{"name":"Existing"}"#,
        false,
    )
    .await;

    match res {
        ImportResult::Conflict { name, payload } => {
            assert_eq!(name, "Existing");
            // The original (flag-free) payload is preserved for the confirmed re-POST.
            assert_eq!(payload, r#"{"name":"Existing"}"#);
        }
        _ => panic!("expected Conflict"),
    }
}
