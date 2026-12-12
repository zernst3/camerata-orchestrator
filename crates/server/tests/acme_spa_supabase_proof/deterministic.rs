//! The inspection's deterministic half over the app: the security floor and the architectural
//! checkers, through the real brownfield entry point (`onboard::audit_repos_with_llm`) with a
//! model that fails the test if it is called. The rules are the ones `camerata inspect` audits
//! for this app: the phase-one proposal's pre-checked rules under their default directives
//! (`onboard::curated_rule_selection`), so the rows merge and dedupe as they do for a client.

use std::collections::HashMap;

use async_trait::async_trait;
use camerata_api_types::audit::FindingKind;
use camerata_server::ai_audit::ScanMode;
use camerata_server::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use camerata_server::onboard::{self, scope::ScanScope, Finding, ScanReport, SelectedRule};

use super::key::{
    planted_findings, site_check_rules, sources, staged_app, twins, FoundBy, PlantedCase,
};

/// A model that must never be called.
struct NoModel;

#[async_trait]
impl LlmPort for NoModel {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts no stage.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        panic!("the deterministic half of the inspection must make no model call");
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        self.complete(req).await
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The rules `camerata inspect` audits for the app: phase one's pre-checked proposal. Every site
/// check must be among them.
pub async fn inspected_rules(dir: &std::path::Path) -> Vec<SelectedRule> {
    let phase_one = onboard::scan_repos(&sources(dir), Vec::new(), &ScanScope::default()).await;
    let selected = onboard::curated_rule_selection(&phase_one.proposed_rules);
    for id in site_check_rules() {
        assert!(
            selected.iter().any(|r| r.id == id),
            "{id} is not among the rules an inspection of the app audits"
        );
    }
    selected
}

async fn deterministic_inspection() -> ScanReport {
    let dir = staged_app();
    let selected = inspected_rules(dir.path()).await;
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "the rule library loads: {errors:?}");
    let (report, _manifest) = onboard::audit_repos_with_llm(
        &NoModel,
        &sources(dir.path()),
        &selected,
        Vec::new(),
        None,
        None,
        ScanMode::Sequential,
        false,
        None,
        None,
        None,
        false,
        false,
        false, // run_ai_review: no model call
        true,  // run_deterministic: the floor and the architectural checkers
        BackendResolution::Api,
        Some(&corpus),
        &HashMap::new(),
    )
    .await;
    report
}

/// A row that ships as a problem: not a Not assessed row and not thrown out by the engine.
pub fn is_reported(f: &Finding) -> bool {
    !matches!(f.kind, Some(FindingKind::NotAssessed(_)))
        && !camerata_server::engine_discard::is_discarded(f)
}

/// The rows of `case`'s rule in `case`'s file.
pub fn rows_of<'a>(report: &'a ScanReport, case: &PlantedCase) -> Vec<&'a Finding> {
    report
        .findings
        .iter()
        .filter(|f| f.rule_id == case.rule_id && f.path == case.file)
        .collect()
}

/// Every planted case of `by` is reported at its line, and no twin's file holds a row of its
/// rule. Every failing case is named before the test fails, so one run shows the whole gap.
pub fn assert_cases_hold(report: &ScanReport, by: FoundBy) {
    let mut failures = Vec::new();
    for case in planted_findings(by) {
        let lines = case.accepted_lines();
        let rows = rows_of(report, &case);
        if !rows
            .iter()
            .any(|f| lines.contains(&f.line) && is_reported(f))
        {
            failures.push(format!(
                "{}: no {} row at {}:{}-{} (rows of the rule in the file: {:?})",
                case.id,
                case.rule_id,
                case.file,
                lines.start(),
                lines.end(),
                rows.iter()
                    .map(|f| (f.line, f.kind.clone()))
                    .collect::<Vec<_>>()
            ));
        }
    }
    for case in twins(by) {
        let rows = rows_of(report, &case);
        if !rows.is_empty() {
            failures.push(format!(
                "{}: the twin's file {} holds {} rows: {:?}",
                case.id,
                case.file,
                case.rule_id,
                rows.iter().map(|f| f.line).collect::<Vec<_>>()
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[tokio::test]
async fn the_deterministic_checks_fire_on_each_planted_case_and_not_on_its_twin() {
    let report = deterministic_inspection().await;
    assert_cases_hold(&report, FoundBy::Deterministic);
}

/// The key value is reported masked: the row that finds it never carries it.
#[tokio::test]
async fn the_planted_key_is_never_in_a_row() {
    let report = deterministic_inspection().await;
    let value = super::key::planted_key_value();
    for f in &report.findings {
        assert!(
            !f.snippet.contains(&value) && !f.detail.contains(&value),
            "{} at {}:{} carries the key",
            f.rule_id,
            f.path,
            f.line
        );
    }
}
