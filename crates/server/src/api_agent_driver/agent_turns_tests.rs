#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Agent turns limit (#673, round 2 must-fix 4) reaches every driver a run builds, through the
//! real factories: the lead and each child carry the turns the project saved when the run
//! started. A change saved while the run goes (a real save through the limits route) reaches
//! the next run start and no driver of the running run. A driver stops after its turns.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::limits::{LimitKey, SaveLimitsReq};
use camerata_fleet::orchestrator::{
    LeadBuildContext, OrchestratorDriverFactory as _, OrchestratorSession,
};
use camerata_gateway::delegate::ChildDriverFactory as _;
use camerata_worktracker::InMemoryStoryStore;
use serde_json::json;
use tower::ServiceExt;

use super::*;

/// Save Agent turns through the real `POST /api/projects/:id/limits`, as the Settings form does.
async fn save_agent_turns(app: &axum::Router, project_id: &str, turns: u64) {
    save_limits(app, project_id, &[(LimitKey::AgentTurns, turns)]).await;
}

/// Save run limits through the real `POST /api/projects/:id/limits`.
async fn save_limits(app: &axum::Router, project_id: &str, values: &[(LimitKey, u64)]) {
    let mut req = SaveLimitsReq::defaults();
    for (key, value) in values {
        req.run.insert(*key, Some(*value));
    }
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/projects/{project_id}/limits"))
                .header("content-type", "application/json")
                .body(Body::from(serde_json::to_string(&req).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
}

fn factory_for(controls: DriverControls) -> ServerOrchestratorDriverFactory {
    factory_on(controls, crate::llm::ProjectBackend::Api)
}

fn factory_on(
    controls: DriverControls,
    backend: crate::llm::ProjectBackend,
) -> ServerOrchestratorDriverFactory {
    use crate::credentials::CredentialStore as _;
    let creds = crate::credentials::MemoryCredentialStore::new();
    creds
        .set(crate::credentials::ANTHROPIC_API_KEY, "sk-ant-test")
        .unwrap();
    ServerOrchestratorDriverFactory::new(
        crate::model_registry::ModelRegistry::new(),
        crate::provider_policy::ProviderPolicy::default(),
        Arc::new(creds),
        Arc::new(crate::rate_limit::ProviderRateLimiter::new()),
        PathBuf::from("/tmp/fake-camerata-gateway"), // path only; the binary need not exist
        None,
        None,
        backend,
    )
    .with_controls(controls)
}

fn build_lead(factory: &ServerOrchestratorDriverFactory) {
    let wt = tempfile::tempdir().unwrap();
    let session = OrchestratorSession {
        rules_file: wt.path().join("rules.json"),
        mcp_config: wt.path().join("gateway.json"),
        role_rule_subset: vec![],
        _dir: tempfile::tempdir().unwrap(),
    };
    let tier_map = camerata_fleet::tier::TierMap::default();
    let ctx = LeadBuildContext {
        strongest_model: "claude-sonnet-5",
        session: &session,
        worktree: wt.path(),
        tier_map: &tier_map,
        vision_enabled: false,
        on_activity: None,
    };
    factory.build_lead(&ctx).expect("the lead builds");
}

fn build_child(factory: &ServerOrchestratorDriverFactory) {
    let wt = tempfile::tempdir().unwrap();
    factory
        .child_factory(vec![])
        .build_child("claude-sonnet-5", wt.path(), &[])
        .expect("the child builds");
}

#[tokio::test]
async fn the_saved_agent_turns_reach_the_lead_and_every_child_and_a_mid_run_save_waits() {
    let state = crate::AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state.projects.create("Acme", vec![]).expect("project");
    let app = crate::router(state.clone());
    save_agent_turns(&app, &project.id, 5).await;

    // The run starts: its controls are read from the project now.
    let at_start = state.projects.get(&project.id).unwrap();
    let controls =
        crate::live_fleet::greenfield_run_controls(Some(&at_start), None, "run-1").unwrap();
    let log = controls.read_log.clone().expect("the run's read log");
    let factory = factory_for(controls);
    build_lead(&factory);
    build_child(&factory);
    build_child(&factory);

    // Saved while the run goes: a child the running run builds afterwards keeps 5.
    save_agent_turns(&app, &project.id, 7).await;
    build_child(&factory);
    let turns = built_spy::turns_holding(&log);
    assert_eq!(turns.len(), 4, "the lead and three children: {turns:?}");
    assert!(turns.iter().any(|(label, _)| label == "lead"), "{turns:?}");
    assert!(
        turns.iter().all(|(_, t)| *t == 5),
        "every driver of the running run keeps the turns it started with: {turns:?}"
    );

    // The next run start reads the change.
    let next = state.projects.get(&project.id).unwrap();
    let next_controls =
        crate::live_fleet::greenfield_run_controls(Some(&next), None, "run-2").unwrap();
    let next_log = next_controls.read_log.clone().unwrap();
    build_lead(&factory_for(next_controls));
    assert_eq!(
        built_spy::turns_holding(&next_log),
        vec![("lead".to_string(), 7)]
    );
}

/// Answers every turn with one `LS` tool call, so the loop never finishes by itself.
struct Looper(AtomicUsize);

#[async_trait::async_trait]
impl LlmPort for Looper {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let n = self.0.fetch_add(1, Ordering::SeqCst);
        let text = json!({"message": {"role": "assistant", "content": null, "tool_calls": [{
            "id": format!("call_{n}"), "type": "function",
            "function": {"name": "LS", "arguments": "{}"}
        }]}})
        .to_string();
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text,
            model: "claude-sonnet-5".to_string(),
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: Some(10),
            output_tokens: Some(10),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _d: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[tokio::test]
async fn a_driver_stops_after_the_saved_agent_turns() {
    let state = crate::AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state.projects.create("Acme", vec![]).expect("project");
    let app = crate::router(state.clone());
    save_agent_turns(&app, &project.id, 5).await;
    let project = state.projects.get(&project.id).unwrap();
    let controls =
        crate::live_fleet::greenfield_run_controls(Some(&project), None, "run-1").unwrap();

    let completer = Arc::new(Looper(AtomicUsize::new(0)));
    let wt = tempfile::tempdir().unwrap();
    let driver = apply_controls(
        ApiAgentDriver::new(completer.clone(), "claude-sonnet-5", wt.path()),
        &controls,
    );
    let role = camerata_core::Role {
        name: "t".to_string(),
        rule_subset: vec![],
        allowed_paths: vec![],
    };
    let outcome = driver.run(&role, "loop forever").await.unwrap();
    assert_eq!(
        completer.0.load(Ordering::SeqCst),
        5,
        "five turns, then it stops"
    );
    assert!(outcome.result.contains("INCOMPLETE"), "{}", outcome.result);
}

#[test]
fn an_unreadable_saved_agent_turns_refuses_the_greenfield_controls_by_name() {
    let state = crate::AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state.projects.create("Acme", vec![]).expect("project");
    let project = state
        .projects
        .update(&project.id, |p| {
            p.limits.run.insert("agent_turns".into(), json!(0));
        })
        .unwrap();
    let err = crate::live_fleet::greenfield_run_controls(Some(&project), None, "run-1")
        .err()
        .expect("refused");
    assert_eq!(
        err.sentence,
        "The saved Agent turns setting is 0, which is outside 1 to 1000. Nothing was started. Set \
         it again in Settings, This project, Limits."
    );
}

/// On the Claude CLI the run's CLI turns become `--max-turns` and its CLI time the subprocess's
/// hard ceiling, for the lead and every child the run builds (#673, round 2 must-fix 3).
#[tokio::test]
async fn the_saved_cli_turns_and_time_reach_the_cli_lead_and_children() {
    let state = crate::AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state.projects.create("Acme", vec![]).expect("project");
    let app = crate::router(state.clone());
    save_limits(
        &app,
        &project.id,
        &[(LimitKey::CliTurns, 7), (LimitKey::CliTimeMinutes, 30)],
    )
    .await;
    let project = state.projects.get(&project.id).unwrap();
    let controls =
        crate::live_fleet::greenfield_run_controls(Some(&project), None, "run-1").unwrap();
    let log = controls.read_log.clone().unwrap();
    let factory = factory_on(controls, crate::llm::ProjectBackend::Cli);
    build_lead(&factory);
    build_child(&factory);

    let thirty = std::time::Duration::from_secs(30 * 60);
    assert_eq!(
        built_spy::cli_holding(&log),
        vec![
            ("lead".to_string(), Some("7".to_string()), thirty),
            ("delegate-child".to_string(), Some("7".to_string()), thirty),
        ]
    );
}
