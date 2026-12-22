//! The agent loop step: run the agent, check and review what it did, and send it back with the
//! reasons until a pass is accepted or the run has no pass left.

use std::path::Path;

use camerata_core::{AgentDriver, Role};

use super::checks::run_checks;
use super::questions::{save_memory_proposals, take_raised_escalation, Desk, Raised};
use super::review::{review_pass, RepoWorktree, Reviews};
use super::trail::RunTrail;
use super::{PassVerdict, RunContext};
use crate::dev_implement_run::append_bounce_feedback;

/// What the loop works with, beside the run's context.
pub(crate) struct LoopTools<'a> {
    pub(crate) driver: &'a dyn AgentDriver,
    pub(crate) role: &'a Role,
    /// The repository the agent writes to.
    pub(crate) place: &'a RepoWorktree,
    /// The gated session's folder, where the gateway leaves what the agent raised.
    pub(crate) session_dir: &'a Path,
    /// Leave the repository's own checks out of this run (the one-time bootstrap hatch). The
    /// write gate still applies.
    pub(crate) skip_checks: bool,
    pub(crate) reviews: &'a Reviews,
    pub(crate) desk: &'a Desk,
}

/// How the loop ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum LoopEnd {
    /// A pass was accepted after `failed` passes were sent back.
    Accepted { failed: usize },
    /// The last pass failed; the text says on what.
    Failed(String),
    /// The agent itself could not finish a pass.
    AgentFailed(String),
    /// The run is parked on a question for a human, with its state saved.
    Parked,
}

/// Run the agent on `ctx.brief`, then on the brief plus what the last pass failed on, until a
/// pass is accepted, the passes run out or the agent raises a question that must wait.
pub(crate) async fn run_agent_loop(
    ctx: &RunContext,
    trail: &RunTrail,
    tools: &LoopTools<'_>,
) -> LoopEnd {
    let dir = &tools.place.dir;
    let mut task = ctx.brief.clone();
    let mut failed = 0usize;
    loop {
        if let Err(e) = tools.driver.run(tools.role, &task).await {
            return LoopEnd::AgentFailed(e.to_string());
        }
        // Before the question check, so a parked run keeps what its agent proposed.
        save_memory_proposals(ctx, tools.desk, tools.session_dir);
        if take_raised_escalation(ctx, trail, tools, failed).await == Raised::Parked {
            return LoopEnd::Parked;
        }

        let checked = if tools.skip_checks {
            trail.event(
                "info",
                "Layer-2 checks skipped (bootstrap escape hatch active). \
                 The security gate (layer 1) still applied."
                    .to_string(),
            );
            PassVerdict::Accepted
        } else {
            let checks = camerata_checks::runner_for_worktree(dir);
            run_checks(
                ctx,
                trail,
                checks.as_ref(),
                tools.role,
                dir,
                &tools.desk.governance_log,
                failed,
            )
            .await
        };
        let verdict = match checked {
            PassVerdict::Accepted => {
                review_pass(ctx, trail, tools.reviews, tools.place, failed).await
            }
            not_clean => not_clean,
        };
        match verdict {
            PassVerdict::Accepted => return LoopEnd::Accepted { failed },
            PassVerdict::Failed(why) => return LoopEnd::Failed(why),
            PassVerdict::Revise(feedback) => {
                let _ = crate::workspace::snapshot_worktree(
                    dir,
                    &format!("dev-implement iteration {failed}"),
                )
                .await;
                failed += 1;
                // The feedback goes at the tail of the unchanged brief (LIFECYCLE-5), so the
                // cached start of the prompt stays the same on every pass.
                task = append_bounce_feedback(&ctx.brief, failed, &feedback);
            }
        }
    }
}
