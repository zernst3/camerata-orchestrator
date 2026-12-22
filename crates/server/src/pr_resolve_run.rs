//! The gated "resolve PR feedback" runner (per-UoW PR lifecycle, Decision 2).
//!
//! "Resolve with agent" feeds a PR's open review comments + failing CI check names to ONE
//! governed agent that fixes the code IN THE UoW WORKTREE, then the SERVER commits the
//! fix. On a non-client project with a token available, it pushes the fix so the PR re-runs its
//! checks. On a client engagement, or when the project cannot be read, it never pushes on its own:
//! the push waits for the operator ([`crate::governed_push`], #415).
//!
//! # The gate is universal + unchanged
//!
//! Resolving PR feedback is still CODE-WRITING, so it is gated EXACTLY like the dev run
//! and the update-branch run: the agent is built by the SAME shared prepare step
//! ([`crate::run_engine::prepare`], #658: `camerata_fleet` governed role + gated session), so
//! it carries the identical `--allowedTools` = gated tools only and the identical
//! denylist (`Task`, `Write`, `Bash`, …). Its only mutation path is the governance gate
//! (layer-1); it cannot spawn sub-agents (`Task` is disallowed); the layer-2 post-task
//! bounce applies. The repo dir passed as the session worktree jails its writes. Reading
//! the PR feedback is not a write — FIXING it is, and it goes through the gate. Worktrees
//! change WHERE the agent works, not WHETHER it is gated.
//!
//! # Token-free fallback
//!
//! When live mode is off (`CAMERATA_LIVE_BUILD != 1`, the default), no `claude` process
//! is spawned: the run records an honest "resolve needs live mode" note and completes.
//! Nothing is faked.

use std::sync::atomic::{AtomicUsize, Ordering};

use camerata_core::AgentDriver;

use crate::run::{live_mode_enabled, GateEvent, RunStatus, RunStore};
use crate::run_engine::{GovernedRunKind, RoleRules, RunContext, RunRole, WriteScope};
use crate::uow::UowStore;

/// Build the resolve agent's task prompt from the PR feedback. Fix-oriented: address the
/// open review comments + the failing CI checks so the tree is coherent and builds. The
/// SERVER commits + pushes after, so the agent must NOT commit or push. Pure + testable.
pub fn resolve_prompt(
    story_id: &str,
    pr_number: u64,
    target_branch: &str,
    review_comments: &[String],
    failing_checks: &[String],
    grounding: Option<&str>,
) -> String {
    // GROUNDING (the invariant): the resolver can read the clone, but hand it the project's
    // rule context + repo digest so fixes respect the real conventions/stack.
    let grounding_block = match grounding {
        Some(g) if !g.trim().is_empty() => format!("{}\n\n", g.trim()),
        _ => String::new(),
    };
    let comments = if review_comments.is_empty() {
        "(no open review comments)".to_string()
    } else {
        review_comments
            .iter()
            .map(|c| format!("- {c}"))
            .collect::<Vec<_>>()
            .join("\n")
    };
    let checks = if failing_checks.is_empty() {
        "(no failing checks)".to_string()
    } else {
        failing_checks.join(", ")
    };
    format!(
        "You are the PR FEEDBACK RESOLVER for story `{story_id}` (pull request #{pr_number}, \
         working branch `{target_branch}`). Address the reviewer feedback and make the failing \
         CI checks pass.\n\n\
         {grounding_block}\
         Open review comments:\n{comments}\n\n\
         Failing CI checks: {checks}\n\n\
         For each item:\n\
         1. Understand what the reviewer asked for / why the check is failing.\n\
         2. Make the smallest correct change in the code that resolves it.\n\
         3. Keep the project building and the existing tests passing.\n\
         4. Do NOT change unrelated files.\n\n\
         Do NOT run `git commit` — the server commits your changes after you finish. \
         Do NOT push. When the feedback is addressed and the project builds, you are done."
    )
}

/// The PR-resolve run's last step after the server's local commit (#415): push the branch or hold
/// it, as [`crate::governed_push::governed_run_push`] decides, and record which on the run's trail
/// (through `event`) and the unit's history.
///
/// `project` is the run's project read at this point (`None` when it cannot be read, which holds
/// the push). `push` is `workspace::push_branch` in the run and a recording fake in tests; it is
/// called only on a non-client project with a token.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn publish_resolution<F, Fut>(
    runs: &RunStore,
    uow: &UowStore,
    event: &(dyn Fn(&RunStore, &str, String) + Sync),
    story_id: &str,
    target_branch: &str,
    pr_number: u64,
    project: Option<&crate::project::Project>,
    token: Option<&str>,
    push: F,
) where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = anyhow::Result<()>>,
{
    use crate::governed_push::{push_unless_held, PushOutcome};
    let (verdict, detail, history) = match push_unless_held(project, token, push).await {
        PushOutcome::Pushed => (
            "info",
            format!("Pushed `{target_branch}` — the PR will re-run its checks."),
            format!("Resolved PR #{pr_number} feedback and pushed `{target_branch}`."),
        ),
        // The fix IS committed locally; only the push failed. Report it but the run still
        // completes (the local commit is real).
        PushOutcome::PushFailed(e) => (
            "error",
            format!(
                "Committed locally but the push failed: {e} (push `{target_branch}` manually)."
            ),
            format!("Resolved PR #{pr_number} feedback (committed locally; push failed)."),
        ),
        PushOutcome::NoToken => (
            "info",
            format!(
                "No GitHub token: committed locally — push `{target_branch}` to update the PR."
            ),
            format!("Resolved PR #{pr_number} feedback (committed locally; no token to push)."),
        ),
        PushOutcome::WaitingForOperator(reason) => (
            "info",
            format!("Committed locally. {}", reason.explain(target_branch)),
            format!(
                "Resolved PR #{pr_number} feedback (committed locally; the push waits for the \
                 operator)."
            ),
        ),
    };
    event(runs, verdict, detail);
    uow.append_history(story_id, "pr_resolve", &history);
}

/// The PR-resolve run's [`RunContext`] (#658): the `PrFeedbackResolver` role on the corpus rule
/// subset, writes jailed to the unit's worktree `dir` with the project's other repositories
/// readable, one pass, the command line transport and no parent run.
pub(crate) fn resolve_context(
    run_id: &str,
    story_id: &str,
    brief: String,
    model: &str,
    dir: &std::path::Path,
    read_dirs: &[std::path::PathBuf],
) -> RunContext {
    RunContext::new(
        GovernedRunKind::PrResolve,
        run_id,
        story_id,
        RunRole {
            name: "PrFeedbackResolver",
            rules: RoleRules::Corpus,
        },
        brief,
        model,
        WriteScope::jailed_to(dir, read_dirs),
    )
}

/// Run the gated PR-feedback resolution for a UoW.
///
/// `dir` is the UoW's WORKTREE (resolved by the caller via `resolve_uow_worktree`);
/// `target_branch` is the UoW's branch (the PR head); `repo` is `owner/repo`; `token` is
/// the GitHub token used ONLY for the post-fix push (`None` → commit locally, no push); a client
/// engagement never pushes on its own, whatever the token. `projects` + `project_id` name the
/// run's project, read again before the push.
/// `model` pins the resolution agent's model.
///
/// The run walks: Executing → (agent fixes) → server commits → push (non-client project with a
/// token only) → AwaitingQa.
/// Poll `GET /api/runs/:id` to watch it. It surfaces events in the run stream like the dev
/// run.
#[allow(clippy::too_many_arguments)]
pub async fn execute_pr_resolve_run(
    runs: RunStore,
    uow: UowStore,
    run_id: String,
    story_id: String,
    repo: String,
    dir: std::path::PathBuf,
    target_branch: String,
    pr_number: u64,
    review_comments: Vec<String>,
    failing_checks: Vec<String>,
    token: Option<String>,
    model: String,
    grounding: Option<String>,
    // MULTI-REPO READ scope: the local clones of ALL the active project's repos, added
    // READ-ONLY via `--add-dir`. The resolver writes only to `dir` (the PR's repo); sibling
    // repos are readable so it can address review comments that reference other repos.
    read_dirs: Vec<std::path::PathBuf>,
    // GAP-2: the active project's VCS-action process rules, used to gate the server-side
    // resolution commit at its chokepoint. Defaulted by callers with no active project.
    vcs_config: camerata_checks::vcs_action::ProcessRuleConfig,
    // #415: the run's project, read again before the push. A client engagement, or a project
    // that cannot be read (`None`, or removed while the run worked), never pushes on its own.
    projects: crate::project::ProjectStore,
    project_id: Option<String>,
) {
    runs.set_status(&run_id, RunStatus::Executing, false);
    let seq = AtomicUsize::new(0);
    let next_seq = || seq.fetch_add(1, Ordering::SeqCst) + 1;

    let event = |runs: &RunStore, verdict: &str, detail: String| {
        runs.push_event(
            &run_id,
            GateEvent {
                seq: next_seq(),
                layer: "pr-resolve".to_string(),
                verdict: verdict.to_string(),
                rule: None,
                detail,
                content_hash: None,
            },
        );
    };
    let fail = |runs: &RunStore, uow: &UowStore, detail: String| {
        runs.push_event(
            &run_id,
            GateEvent {
                seq: next_seq(),
                layer: "pr-resolve".to_string(),
                verdict: "error".to_string(),
                rule: None,
                detail: detail.clone(),
                content_hash: None,
            },
        );
        uow.append_history(
            &story_id,
            "pr_resolve",
            &format!("Resolve PR feedback failed: {detail}"),
        );
        // LIFECYCLE-2: a failure is a genuine FAILED terminal, not a silent AwaitingQa.
        runs.fail_with_reason(&run_id, detail);
    };
    // LIFECYCLE-1: honor a cancel that arrived mid-run. Record it on the trail and stop —
    // the terminal Cancelled state is already set by RunStore::cancel; we do NOT advance to
    // AwaitingQa and (crucially) never reach a commit or push after this returns.
    let cancelled_stop = |runs: &RunStore, uow: &UowStore, where_: &str| {
        runs.push_event(
            &run_id,
            GateEvent {
                seq: next_seq(),
                layer: "pr-resolve".to_string(),
                verdict: "info".to_string(),
                rule: None,
                detail: format!("Run cancelled {where_}; stopped before any git mutation."),
                content_hash: None,
            },
        );
        uow.append_history(&story_id, "pr_resolve", &format!("Cancelled {where_}."));
    };

    // Honor a cancel that arrived before the executor got scheduled.
    if runs.is_cancelled(&run_id) {
        cancelled_stop(&runs, &uow, "before start");
        return;
    }

    // #913: client engagements run only the development run until the governed path lands. The
    // run's project and the PR's repository are read now, before the live-mode check, the branch
    // checkout and the driver.
    if let Err(refusal) =
        crate::client_run_hold::RunEngagement::of(&projects, project_id.as_deref(), Some(&repo))
            .with_unit(&uow, &story_id)
            .refuse(crate::client_run_hold::HeldRun::PrResolve)
    {
        fail(&runs, &uow, refusal.notice());
        return;
    }

    event(
        &runs,
        "info",
        format!(
            "Resolving PR #{pr_number} feedback on `{target_branch}`: {} review comment(s), {} failing check(s).",
            review_comments.len(),
            failing_checks.len()
        ),
    );

    // Token-free fallback: no agent can run, so we cannot fix anything. Report honestly.
    if !live_mode_enabled() {
        fail(
            &runs,
            &uow,
            "resolving PR feedback needs the AI resolver, but live mode is off (set CAMERATA_LIVE_BUILD=1)"
                .to_string(),
        );
        return;
    }

    // Ensure the UoW branch is checked out in this worktree before the agent edits.
    if let Err(e) = crate::workspace::switch_branch(&dir, &target_branch).await {
        fail(
            &runs,
            &uow,
            format!("could not check out the UoW branch `{target_branch}`: {e}"),
        );
        return;
    }

    // ── Spawn ONE gated resolution agent through the shared prepare step (#658) ──────
    // The SAME governed role the fleet uses (allowedTools = gated tools only, Task disallowed),
    // its writes jailed to the worktree (gated_write, layer-1, is its only mutation path) and the
    // other project repos added READ-ONLY. The session temp dir is RAII-managed inside
    // `Prepared::session` (ARCH-RESOURCE-LIFECYCLE-1). LIFECYCLE-7: the run's heartbeat keeps
    // last_activity_ms fresh while the resolver streams output.
    let task = resolve_prompt(
        &story_id,
        pr_number,
        &target_branch,
        &review_comments,
        &failing_checks,
        grounding.as_deref(),
    );
    let ctx = resolve_context(&run_id, &story_id, task, &model, &dir, &read_dirs);
    let prepared = match crate::run_engine::prepare(&ctx, &runs).await {
        Ok(p) => p,
        Err(e) => {
            fail(&runs, &uow, e.sentence("resolver"));
            return;
        }
    };
    let role = prepared.role;
    let driver = prepared
        .session
        .driver
        .with_model(&ctx.model)
        .with_on_activity(prepared.on_activity);

    event(
        &runs,
        "info",
        format!(
            "Spawning single gated PR-feedback resolution agent on model `{}`.",
            if model.trim().is_empty() {
                "<cli default>"
            } else {
                &model
            }
        ),
    );

    if let Err(e) = driver.run(&role, &ctx.brief).await {
        fail(&runs, &uow, format!("resolution agent failed: {e}"));
        return;
    }

    // LIFECYCLE-1: check for cancel IMMEDIATELY before the git mutation. A Stop that
    // arrived while the agent ran must halt the run BEFORE the server commits anything.
    if runs.is_cancelled(&run_id) {
        cancelled_stop(&runs, &uow, "before commit");
        return;
    }

    // The SERVER commits the agent's fix (commit stays server-side, never the agent).
    //
    // GAP-2 chokepoint. Orchestration-internal, but Camerata knows the run's story id, so we
    // author a message COMPLIANT with the project's active process rules and take the HARD-BLOCK
    // path. A non-compliant machine message surfaces as a real error rather than a silent bypass.
    let unit = uow.get_or_default(&story_id);
    let vcs_config = crate::vcs_choke::config_for_unit(&vcs_config, &unit);
    let numeric_id = unit.commit_reference();
    let commit_msg = crate::vcs_choke::compliant_machine_commit_message(
        &vcs_config,
        "fix",
        &format!("resolve PR #{pr_number} feedback for {story_id}"),
        &numeric_id,
    );
    if let Err(e) = crate::vcs_choke::gated_commit(&vcs_config, &commit_msg) {
        fail(
            &runs,
            &uow,
            format!("VCS-action gate blocked the machine commit: {e}"),
        );
        return;
    }

    match crate::workspace::commit_all(&dir, &commit_msg).await {
        // An agent that changed nothing resolved nothing (#1628): never AwaitingQa.
        Ok(out) if out == crate::workspace::NOTHING_TO_COMMIT => {
            fail(
                &runs,
                &uow,
                crate::dev_implement_run::CHANGED_NOTHING.to_string(),
            );
            return;
        }
        Ok(out) => {
            event(&runs, "allow", format!("Committed the resolution. {out}"));
        }
        Err(e) => {
            fail(&runs, &uow, format!("could not commit the resolution: {e}"));
            return;
        }
    }

    // LIFECYCLE-1: check for cancel IMMEDIATELY before the push (network git mutation).
    // The commit above is local; a cancel here stops us short of publishing it.
    if runs.is_cancelled(&run_id) {
        cancelled_stop(&runs, &uow, "before push");
        return;
    }

    // #415: push only where `governed_push::governed_run_push` allows it. A client engagement (or
    // a project that cannot be read) never pushes on its own; the push waits for the operator.
    let push_project = crate::governed_push::run_project(&projects, project_id.as_deref());
    publish_resolution(
        &runs,
        &uow,
        &event,
        &story_id,
        &target_branch,
        pr_number,
        push_project.as_ref(),
        token.as_deref(),
        |t| {
            let (dir, repo, branch) = (dir.clone(), repo.clone(), target_branch.clone());
            let projects = projects.clone();
            async move { crate::workspace::push_branch(&projects, &dir, &repo, &branch, &t).await }
        },
    )
    .await;

    runs.set_status(&run_id, RunStatus::AwaitingQa, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_prompt_includes_feedback_and_forbids_commit_and_push() {
        let p = resolve_prompt(
            "o/r#1",
            7,
            "camerata/story-1",
            &["src/a.rs: fix the off-by-one".to_string()],
            &["clippy".to_string(), "build".to_string()],
            None,
        );
        assert!(p.contains("o/r#1"));
        assert!(p.contains("#7"));
        assert!(p.contains("camerata/story-1"));
        assert!(p.contains("fix the off-by-one"));
        assert!(p.contains("clippy"));
        assert!(p.contains("build"));
        // It must NOT commit or push (the server commits + pushes).
        assert!(p.contains("Do NOT run `git commit`"));
        assert!(p.contains("Do NOT push"));
    }

    #[test]
    fn resolve_prompt_handles_empty_feedback() {
        let p = resolve_prompt("o/r#1", 3, "b", &[], &[], None);
        assert!(p.contains("(no open review comments)"));
        assert!(p.contains("(no failing checks)"));
    }

    // ── #415: a governed run never pushes to a client repository on its own ──

    const PUSH_STORY: &str = "acme/api#7";
    const PUSH_BRANCH: &str = "camerata/story-7";

    fn push_project(client_engagement: bool) -> crate::project::Project {
        serde_json::from_value(serde_json::json!({
            "id": "proj-1",
            "name": "Acme",
            "backend": "api",
            "client_engagement": client_engagement,
        }))
        .unwrap()
    }

    /// Drive the PR-resolve run's push step (the step after the server's local commit) with a
    /// recording pusher. Returns the run's trail and the unit's history texts.
    async fn resolve_push_step(
        project: Option<&crate::project::Project>,
        token: Option<&str>,
        pusher: &crate::governed_push::fake::RecordingPusher,
    ) -> (Vec<GateEvent>, Vec<String>) {
        let runs = RunStore::new();
        let uow = UowStore::new();
        let run_id = runs.create(PUSH_STORY, "pr-resolve", crate::run::RunKind::Watched);
        let seq = AtomicUsize::new(0);
        let event = |runs: &RunStore, verdict: &str, detail: String| {
            runs.push_event(
                &run_id,
                GateEvent {
                    seq: seq.fetch_add(1, Ordering::SeqCst) + 1,
                    layer: "pr-resolve".to_string(),
                    verdict: verdict.to_string(),
                    rule: None,
                    detail,
                    content_hash: None,
                },
            );
        };
        publish_resolution(
            &runs,
            &uow,
            &event,
            PUSH_STORY,
            PUSH_BRANCH,
            7,
            project,
            token,
            pusher.push(),
        )
        .await;
        let events = runs.get(&run_id).expect("run exists").events;
        let history = uow
            .get(PUSH_STORY)
            .map(|u| u.history.into_iter().map(|h| h.text).collect())
            .unwrap_or_default();
        (events, history)
    }

    #[tokio::test]
    async fn a_pr_resolve_run_on_a_client_engagement_with_a_token_never_pushes() {
        let pusher = crate::governed_push::fake::RecordingPusher::default();
        let client = push_project(true);
        let (events, history) = resolve_push_step(Some(&client), Some("tok"), &pusher).await;
        assert!(
            pusher.calls().is_empty(),
            "a client engagement pushed on its own: {:?}",
            pusher.calls()
        );
        assert_eq!(events.len(), 1, "one event on the trail");
        assert_eq!(events[0].verdict, "info");
        assert!(
            events[0].detail.contains(
                "pushing `camerata/story-7` waits for the operator: push it yourself when ready"
            ),
            "{}",
            events[0].detail
        );
        assert_eq!(
            history,
            vec![
                "Resolved PR #7 feedback (committed locally; the push waits for the operator)."
                    .to_string()
            ]
        );
    }

    #[tokio::test]
    async fn a_pr_resolve_run_on_a_non_client_project_still_pushes_exactly_as_before() {
        let own = push_project(false);

        let pusher = crate::governed_push::fake::RecordingPusher::default();
        let (events, history) = resolve_push_step(Some(&own), Some("tok"), &pusher).await;
        assert_eq!(pusher.calls(), vec!["tok".to_string()]);
        assert_eq!(events.len(), 1, "one event on the trail");
        assert_eq!(events[0].verdict, "info");
        assert_eq!(
            events[0].detail,
            "Pushed `camerata/story-7` — the PR will re-run its checks."
        );
        assert_eq!(
            history,
            vec!["Resolved PR #7 feedback and pushed `camerata/story-7`.".to_string()]
        );

        let pusher = crate::governed_push::fake::RecordingPusher::failing("remote said no");
        let (events, history) = resolve_push_step(Some(&own), Some("tok"), &pusher).await;
        assert_eq!(pusher.calls(), vec!["tok".to_string()]);
        assert_eq!(events[0].verdict, "error");
        assert_eq!(
            events[0].detail,
            "Committed locally but the push failed: remote said no (push `camerata/story-7` \
             manually)."
        );
        assert_eq!(
            history,
            vec!["Resolved PR #7 feedback (committed locally; push failed).".to_string()]
        );

        let pusher = crate::governed_push::fake::RecordingPusher::default();
        let (events, history) = resolve_push_step(Some(&own), None, &pusher).await;
        assert!(pusher.calls().is_empty());
        assert_eq!(events[0].verdict, "info");
        assert_eq!(
            events[0].detail,
            "No GitHub token: committed locally — push `camerata/story-7` to update the PR."
        );
        assert_eq!(
            history,
            vec!["Resolved PR #7 feedback (committed locally; no token to push).".to_string()]
        );
    }

    #[tokio::test]
    async fn a_pr_resolve_run_whose_project_cannot_be_read_does_not_push() {
        let pusher = crate::governed_push::fake::RecordingPusher::default();
        let (events, history) = resolve_push_step(None, Some("tok"), &pusher).await;
        assert!(
            pusher.calls().is_empty(),
            "an unreadable engagement kind pushed: {:?}",
            pusher.calls()
        );
        assert!(
            events[0].detail.contains("could not be read"),
            "{}",
            events[0].detail
        );
        assert!(
            events[0].detail.contains("waits for the operator"),
            "{}",
            events[0].detail
        );
        assert!(history[0].contains("the push waits for the operator"));
    }

    /// Live-mode-off → the run reports the honest "needs live mode" failure and completes
    /// AwaitingQa. Token-free, no network, no agent. This also asserts the gate posture is
    /// unchanged: the run never claims a fix it did not make.
    #[tokio::test(flavor = "multi_thread")]
    #[serial_test::serial(process_env)]
    async fn resolve_with_live_mode_off_fails_honestly() {
        let _env = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
        let dir = std::env::temp_dir().join(format!("cam-prres-off-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let runs = RunStore::new();
        let uow = UowStore::new();
        let run_id = runs.create("o/r#1", "pr-resolve", crate::run::RunKind::Watched);
        // An internal project in its own repository: the run gets past the client-engagement
        // check (#913) to the live-mode check.
        let projects = crate::project::ProjectStore::with_internal_repos_for_test(&["o/r"]);
        let project_id = projects.active().map(|p| p.id);
        execute_pr_resolve_run(
            runs.clone(),
            uow.clone(),
            run_id.clone(),
            "o/r#1".to_string(),
            "o/r".to_string(),
            dir.clone(),
            "camerata/story-1".to_string(),
            7,
            vec!["fix this".to_string()],
            vec!["clippy".to_string()],
            None,
            "claude-opus-5".to_string(),
            None,
            Vec::new(),
            camerata_checks::vcs_action::ProcessRuleConfig::default(),
            projects,
            project_id,
        )
        .await;

        let run = runs.get(&run_id).expect("run exists");
        // LIFECYCLE-2: an inability to do the work is a genuine FAILED terminal, not a
        // success (AwaitingQa). The provenance stamper keys off this to withhold the stage
        // advance + QA evidence for work that never happened.
        assert!(matches!(run.status, RunStatus::Failed { .. }));
        assert!(run.done);
        assert!(run.events.iter().any(|e| e.verdict == "error"));
        assert!(run
            .events
            .iter()
            .any(|e| e.detail.contains("live mode is off")));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
