#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A lens of the deep tier that fails is a failed part of the inspection, so the inspection is not
//! complete. The failure used to stand in the deep report only.

use std::collections::HashMap;

use crate::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};

/// Answers every call with an empty, well-formed reply, the deep security audit's not at all.
struct NoDeepSecurity;

#[async_trait::async_trait]
impl LlmPort for NoDeepSecurity {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = crate::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        let model = req.model.clone();
        let deep = |system: &String| system.contains("DEEP SECURITY AUDIT");
        if req.system.as_ref().is_some_and(deep) {
            anyhow::bail!("the reply could not be read");
        }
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

#[tokio::test]
async fn a_failed_deep_security_audit_is_a_failed_part_of_the_inspection() {
    let repo = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src/app.ts"), "export const a = 1;\n").unwrap();
    let selected = vec![crate::onboard::SelectedRule {
        id: "MADE-UP-1".to_string(),
        directive: "a made up rule".to_string(),
        repos: Vec::new(),
    }];
    let (report, _) = Box::pin(crate::onboard::audit_repos_with_llm_controlled(
        &NoDeepSecurity,
        &[("acme/app".to_string(), repo.path().to_path_buf())],
        &selected,
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Sequential,
        false,
        None,
        None,
        None,
        true,
        false,
        true,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        crate::cost_cap::RunControls::default(),
    ))
    .await;

    let title = super::DeepLens::DeepSecurity.title();
    let of_deep = report.failed_passes.iter().filter(|p| p.pass == title);
    let of_deep: Vec<_> = of_deep.collect();
    assert_eq!(of_deep.len(), 1, "{:?}", report.failed_passes);
    assert!(
        of_deep[0].reason.contains("could not be read"),
        "{of_deep:?}"
    );
    assert!(!report.incomplete_reasons().is_empty());
}
