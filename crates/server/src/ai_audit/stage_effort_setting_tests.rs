#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The scan passes read their effort from the project's saved stage efforts (#673): the effort
//! a project saves for Scan passes is the effort the scan requests ask for, and their token cap
//! is sized from it. Scan-specific, so it goes with the scan passes in #526; the mechanism's own
//! tests moved to `stage_effort_kept_stages_tests.rs` (a stage that stays).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use camerata_api_types::limits::{InspectionStage, SaveLimitsReq};
use camerata_worktracker::InMemoryStoryStore;

use crate::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use crate::AppState;

/// Answers every call with an empty, well-formed reply and keeps every request it was sent.
struct Capture {
    seen: Mutex<Vec<LlmRequest>>,
}

#[async_trait::async_trait]
impl LlmPort for Capture {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = crate::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        let model = req.model.clone();
        self.seen.lock().unwrap().push(req);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                .to_string(),
            model,
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: Some(1_000),
            output_tokens: Some(100),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn audit_req() -> crate::routes::AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/app"],
        "rules": [{ "id": "ARCH-EFFORT-TEST-1", "directive": "effort test rule" }],
        "mode": "parallel",
    }))
    .expect("an audit request")
}

/// A project whose Scan passes effort is saved as `max`, a level no stage uses by default.
fn project_with_scan_effort(
    state: &AppState,
    effort: serde_json::Value,
) -> crate::project::Project {
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let mut saved = SaveLimitsReq::defaults().to_saved();
    saved
        .stage_effort
        .insert(InspectionStage::ScanPass.id().to_string(), effort);
    state
        .projects
        .update(&project.id, |p| {
            p.limits = saved;
            // The engine finder's scan passes are the stage under test.
            p.review.finder = camerata_api_types::project::ProjectFinder::Engine;
        })
        .unwrap()
}

#[tokio::test]
async fn a_saved_scan_effort_reaches_the_scan_requests_and_their_cap() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = project_with_scan_effort(&state, serde_json::json!("max"));
    let controls = audit_req().run_controls_for_project(Some(&project));
    // What both inspection starts (the job and the synchronous scan) run the inspection inside.
    let efforts = crate::inspection_stage_efforts(Some(&project)).expect("readable");

    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src/app.ts"), "export const a = 1;\n").unwrap();
    let llm = Capture {
        seen: Mutex::new(Vec::new()),
    };
    let selected = vec![crate::onboard::SelectedRule {
        id: "ARCH-EFFORT-TEST-1".to_string(),
        directive: "effort test rule".to_string(),
        repos: Vec::new(),
    }];
    crate::ai_audit::with_run_stage_efforts(
        efforts,
        crate::onboard::audit_repos_with_llm_controlled(
            &llm,
            &[("acme/app".to_string(), repo.path().to_path_buf())],
            &selected,
            Vec::new(),
            None,
            None,
            crate::ai_audit::ScanMode::Parallel,
            false,
            None,
            None,
            None,
            false,
            false,
            true,
            true,
            BackendResolution::Api,
            None,
            &HashMap::new(),
            controls,
        ),
    )
    .await;

    let seen = llm.seen.lock().unwrap().clone();
    let scan: Vec<&LlmRequest> = seen
        .iter()
        .filter(|r| r.response_schema == Some(super::reply_schemas::scan_reply_schema()))
        .collect();
    assert!(!scan.is_empty(), "the scan ran: {} requests", seen.len());
    for req in scan {
        assert_eq!(req.effort.as_deref(), Some("max"), "the saved scan effort");
        assert_eq!(
            req.max_tokens,
            camerata_ui_core::scan::output_cap_tokens(
                camerata_ui_core::scan::SCAN_OUTPUT_TOKENS_PER_RULE,
                "max"
            )
            .max(camerata_ui_core::scan::SCAN_MAX_TOKENS_FLOOR),
            "the cap is sized from the saved effort"
        );
    }
}
