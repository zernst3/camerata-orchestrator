//! The checks step: the repository's own checks after an agent pass (layer 2).
//!
//! The checks that run are what `camerata_checks::runner_for_worktree` finds in the worktree: its
//! languages' toolchains, the commands of `.camerata/checks.toml` and the armed architecture
//! checks.

use std::path::Path;
use std::sync::Arc;

use camerata_core::{CheckRunner, Role, RuleId};
use camerata_persistence::{GovernanceEvent, GovernanceLog};

use super::questions::record_governance;
use super::trail::RunTrail;
use super::{PassVerdict, RunContext};

/// Run `checks` on `dir` after a pass, with `failed` passes sent back before it. Clean checks
/// accept the pass; violations send it back with the tools' own output while the run has passes
/// left (`ctx.budget.passes`), and fail the run after the last one. A check that cannot run at
/// all fails the run at once: another pass cannot install a missing tool.
pub(crate) async fn run_checks(
    ctx: &RunContext,
    trail: &RunTrail,
    checks: &dyn CheckRunner,
    role: &Role,
    dir: &Path,
    log: &Option<Arc<GovernanceLog>>,
    failed: usize,
) -> PassVerdict {
    // `violated` is the verdict the run acts on; `diagnostics` is the tools' output, already
    // bounded in length, which goes back to the agent.
    let outcome = match checks.check(role, dir).await {
        Ok(outcome) => outcome,
        Err(e) => {
            trail.push(
                "layer-2",
                "fail",
                None,
                format!("Layer-2 runner error: {e}"),
            );
            return PassVerdict::Failed(format!("layer-2 runner error: {e}"));
        }
    };
    if outcome.violated.is_empty() {
        trail.event("pass", "Stage 1/1 passed layer-2 checks.".to_string());
        trail.push(
            "stage",
            "info",
            None,
            format!("Stage 1/1 finished: clean=true, bounced={failed}."),
        );
        return PassVerdict::Accepted;
    }

    let rules = outcome
        .violated
        .iter()
        .map(|RuleId(id)| id.clone())
        .collect::<Vec<_>>()
        .join(", ");
    let diagnostics = outcome.diagnostics.as_str();
    // Phase H2: the durable record carries the tools' output, so the audit trail says why.
    let governance = |kind: &str, reason: String| {
        GovernanceEvent::warn(ctx.run_id.clone(), kind, "system")
            .with_story_id(ctx.unit.clone())
            .with_rule_id(rules.clone())
            .with_reason(reason)
            .with_detail(serde_json::json!({ "diagnostics": diagnostics }).to_string())
    };
    trail.push(
        "layer-2",
        "fail",
        Some(&rules),
        format!("Stage 1/1 failed layer-2: {rules}."),
    );
    record_governance(
        log,
        governance(
            "check_failed",
            format!("Stage 1/1 failed layer-2: {rules}"),
        ),
    )
    .await;

    let passes = ctx.budget.passes;
    let now_failed = failed + 1;
    if now_failed >= passes {
        trail.push(
            "stage",
            "fail",
            None,
            format!(
                "Stage 1/1 finished: clean=false, bounced={failed}, residual violations: {rules}."
            ),
        );
        return PassVerdict::Failed(format!(
            "layer-2 still failing after {now_failed} pass(es): {rules}"
        ));
    }
    trail.push(
        "layer-2",
        "revise",
        Some(&rules),
        format!("Stage 1: bounce-and-revise — sent back to the agent to fix {rules}."),
    );
    record_governance(
        log,
        governance(
            "layer2_bounce",
            format!("bounce-and-revise pass {now_failed}/{passes} — sent back to fix {rules}"),
        ),
    )
    .await;
    // Both the rule ids and the verbatim output go back, so the agent has the actual error to
    // fix. The output goes last, where it leaves the cached start of the prompt alone.
    PassVerdict::Revise(if diagnostics.trim().is_empty() {
        format!("Layer-2 checks failed. Violated rule id(s): {rules}")
    } else {
        format!(
            "Layer-2 checks failed. Violated rule id(s): {rules}\n\n\
             Verbatim toolchain output from the failed checks (authoritative — \
             fix the ROOT cause it describes):\n{diagnostics}"
        )
    })
}
