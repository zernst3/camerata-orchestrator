#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Batch highlight budget per file (#1023, PO ruling): an inspection reads each file's code
//! tokens within the project's setting (default 5 seconds), not the code viewer's 250 ms; a file
//! past it is a Not assessed finding that names the budget; and the report records the budget
//! the run used. Every time here is a work count ([`HighlightClock::PerStep`]), never the wall
//! clock.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use camerata_api_types::audit::{FindingKind, NotAssessedReason};
use camerata_api_types::limits::{LimitKey, SaveLimitsReq};
use camerata_checks::ai_app::patterns::browser_provider::RULE_BROWSER_PROVIDER_CALLS;
use camerata_checks::extract::highlight::{
    highlight_lang_for_path, highlight_with_clock, HighlightClock, HighlightStatus, DEFAULT_BUDGET,
};
use camerata_worktracker::InMemoryStoryStore;

use crate::llm::{BackendResolution, LlmPort, LlmRequest, LlmResponse};
use crate::onboard::{audit_architectural, Finding};
use crate::AppState;

const PATH: &str = "web/src/components/ChatBox.tsx";

/// Browser code that switches an SDK client on for the browser: a Defect when it is read.
const SWITCH: &str = "import OpenAI from \"openai\";\n\
export const client = new OpenAI({ apiKey: \"acme-demo-key\", dangerouslyAllowBrowser: true });\n";

fn audit_req() -> crate::routes::AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/acme-chat"],
        "rules": [{ "id": RULE_BROWSER_PROVIDER_CALLS, "directive": "no browser provider calls" }],
        "mode": "parallel",
    }))
    .expect("an audit request")
}

/// A project whose Batch highlight budget per file is saved as `seconds`.
fn project_with_budget(state: &AppState, seconds: u64) -> crate::project::Project {
    let project = state
        .projects
        .create("Acme", vec!["acme/acme-chat".to_string()])
        .expect("project");
    let mut req = SaveLimitsReq::defaults();
    req.run
        .insert(LimitKey::BatchHighlightBudgetSeconds, Some(seconds));
    state
        .projects
        .update(&project.id, |p| p.limits = req.to_saved())
        .unwrap()
}

fn browser_rule() -> HashSet<&'static str> {
    HashSet::from([RULE_BROWSER_PROVIDER_CALLS])
}

fn files() -> Vec<(String, String)> {
    vec![(PATH.to_string(), SWITCH.to_string())]
}

/// The one finding of the browser rule.
fn the_finding(findings: &[Finding]) -> &Finding {
    let rule: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.rule_id == RULE_BROWSER_PROVIDER_CALLS)
        .collect();
    assert_eq!(rule.len(), 1, "{findings:#?}");
    rule[0]
}

/// The per-step cost that makes the highlight of `SWITCH` take one second: its step count is
/// found by raising a budget one millisecond at a time, at one millisecond a step.
fn one_second() -> HighlightClock {
    let lang = highlight_lang_for_path(PATH);
    let ms = HighlightClock::PerStep(Duration::from_millis(1));
    let steps = (1..10_000u32)
        .find(|n| {
            highlight_with_clock(lang, SWITCH, Duration::from_millis(u64::from(*n)), ms).status
                == HighlightStatus::Highlighted
        })
        .expect("the file highlights in under 10,000 steps");
    HighlightClock::PerStep(Duration::from_secs(1) / steps)
}

#[test]
fn an_inspection_reads_within_the_projects_saved_budget_and_five_seconds_without_one() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = project_with_budget(&state, 2);
    let controls = audit_req().run_controls_for_project(Some(&project));
    assert_eq!(controls.batch_highlight_budget.seconds(), 2);
    assert_eq!(
        controls.highlight_budget().per_file(),
        Duration::from_secs(2)
    );
    // No project (a new project's first inspection): the setting's default.
    let none = audit_req().run_controls_for_project(None);
    assert_eq!(none.highlight_budget().per_file(), Duration::from_secs(5));
}

/// The PO's test: a file that takes about one second is read in a batch run (the setting's
/// default) and skipped in the code viewer (250 ms).
#[test]
fn a_file_that_takes_one_second_is_read_in_an_inspection_and_skipped_in_the_viewer() {
    let clock = one_second();
    let viewer = highlight_with_clock(highlight_lang_for_path(PATH), SWITCH, DEFAULT_BUDGET, clock);
    assert_eq!(
        viewer.status,
        HighlightStatus::Skipped,
        "the viewer's 250 ms"
    );
    let controls = audit_req().run_controls_for_project(None);
    let findings = audit_architectural(
        "acme/acme-chat",
        &files(),
        &browser_rule(),
        controls.highlight_budget().with_clock(clock),
    );
    let finding = the_finding(&findings);
    assert_eq!(
        finding.kind,
        Some(FindingKind::Defect),
        "read and reported as a defect: {finding:#?}"
    );
    assert_eq!(finding.line, 2);
}

/// A file over the batch budget is a Not assessed row in the batch run, whose reason names the
/// budget the run used.
#[test]
fn a_file_over_the_projects_budget_is_a_not_assessed_finding_that_names_it() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = project_with_budget(&state, 2);
    let controls = audit_req().run_controls_for_project(Some(&project));
    // Three seconds a step: no file of more than one step fits two seconds.
    let slow = HighlightClock::PerStep(Duration::from_secs(3));
    let findings = audit_architectural(
        "acme/acme-chat",
        &files(),
        &browser_rule(),
        controls.highlight_budget().with_clock(slow),
    );
    let finding = the_finding(&findings);
    let Some(FindingKind::NotAssessed(kind)) = &finding.kind else {
        panic!("not a Not assessed row: {finding:#?}");
    };
    assert_eq!(kind.reason, NotAssessedReason::PassFailed);
    assert!(
        finding
            .detail
            .contains("the Batch highlight budget per file (2 seconds)"),
        "{}",
        finding.detail
    );
}

/// Answers nothing: a deterministic-only inspection makes no model call.
struct NoModel;

#[async_trait::async_trait]
impl LlmPort for NoModel {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("a deterministic-only inspection makes no model call")
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The run record names the budget it used, so the coverage statement can be checked against
/// it; and the inspection's checkers read the file within it.
#[tokio::test]
async fn the_report_records_the_budget_its_checkers_read_within() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = project_with_budget(&state, 7);
    let controls = audit_req().run_controls_for_project(Some(&project));
    let repo = tempfile::tempdir().unwrap();
    let file = repo.path().join(PATH);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, SWITCH).unwrap();
    let selected = vec![crate::onboard::SelectedRule {
        id: RULE_BROWSER_PROVIDER_CALLS.to_string(),
        directive: "no browser provider calls".to_string(),
        repos: Vec::new(),
    }];
    let (report, _manifest) = crate::onboard::audit_repos_with_llm_controlled(
        &NoModel,
        &[("acme/acme-chat".to_string(), repo.path().to_path_buf())],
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
        false,
        true,
        BackendResolution::Api,
        None,
        &HashMap::new(),
        controls,
    )
    .await;
    assert_eq!(report.provenance.batch_highlight_budget_seconds, Some(7));
    let finding = the_finding(&report.findings);
    assert_eq!(finding.kind, Some(FindingKind::Defect), "{finding:#?}");
}
