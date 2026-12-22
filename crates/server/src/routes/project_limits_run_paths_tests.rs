#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Agents at once holds on every path that starts a governed run (#673, round 2 must-fix 2):
//! the run start route, a direct `start_governed_run` (the orchestrator chat and the routines
//! call it) and a resumed run. The check and the run's creation happen under one lock, so two
//! starts at the same moment cannot both take the last slot.

use std::sync::Arc;

use camerata_api_types::limits::{LimitKey, SaveLimitsReq};
use camerata_worktracker::InMemoryStoryStore;

use crate::run::{RunKind, RunStatus};
use crate::AppState;

/// The sentence a start past Agents at once 2 fails with when two runs hold an agent.
const TWO_OF_TWO: &str = "Not started: 2 of 2 agents are already running, and Agents at once \
                          is 2 on this project. Wait for one to finish, or raise Agents at once \
                          in Settings, This project, Limits.";

/// A state whose open project allows two agents at once, both taken by runs that are going.
fn two_of_two_taken() -> AppState {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::AgentsAtOnce, Some(2));
    state
        .projects
        .update(&project.id, |p| p.limits = req.to_saved());
    state.runs.create("S-1", "scripted", RunKind::Watched);
    state.runs.create("S-2", "scripted", RunKind::Watched);
    state
}

fn failure_of(state: &AppState, run_id: &str) -> String {
    let run = state.runs.get(run_id).expect("the run is recorded");
    match run.status {
        RunStatus::Failed { reason } => reason,
        other => panic!("run {run_id} was not refused: {other:?}"),
    }
}

/// The orchestrator chat and the routines start a run through `start_governed_run` directly,
/// past the route's own check: the limit holds there too.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_governed_run_started_directly_is_refused_at_two_of_two() {
    let _scripted = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let state = two_of_two_taken();
    let (run_id, _mode) =
        crate::start_governed_run(&state, "S-3", None, None, false, RunKind::Autonomous).await;
    assert_eq!(failure_of(&state, &run_id), TWO_OF_TWO);
    let holding = state
        .runs
        .snapshot_active()
        .into_iter()
        .filter(|r| r.story_id != "S-1" && r.story_id != "S-2")
        .count();
    assert_eq!(holding, 0, "the refused run holds no agent");
}

/// A resumed run takes an agent again, so it is held to the limit like a fresh start.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_resumed_run_is_refused_at_two_of_two() {
    let _scripted = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let state = two_of_two_taken();
    let esc = state.escalations.raise(
        crate::escalation::RaiseEscalationReq {
            subject_kind: crate::escalation::SubjectKind::Uow,
            checkpoint_id: None,
            routine_id: "acme/app#7".to_string(),
            reason: "AGENTIC-NO-TEST-TAMPER-1".to_string(),
            stopped_for: "review".to_string(),
            suggestions: vec![],
            raw_context: String::new(),
        },
        "story",
    );
    let ckpt = state.checkpoints.create(crate::checkpoint::NewCheckpoint {
        story_id: "acme/app#7".to_string(),
        run_id: "run-orig".to_string(),
        escalation_id: esc.id.clone(),
        pause_reason: "test-tamper".to_string(),
        repo: "acme/app".to_string(),
        branch: "camerata/acme-app-7".to_string(),
        worktree_dir: "/camerata/nonexistent-wt".to_string(),
        base_commit: "abc123".to_string(),
        iteration: 0,
        max_iterations: 1,
        model: "claude-opus-5".to_string(),
        project_id: None,
    });
    let (run_id, _mode) = crate::routes::resume_governed_run(
        &state,
        &ckpt,
        "Approved: proceed.",
        crate::escalation::EscalationAction::Approve,
    )
    .await
    .expect("the resume call answers");
    assert_eq!(failure_of(&state, &run_id), TWO_OF_TWO);
}

/// A saved limit that cannot be read refuses a direct start with its sentence, and the run
/// never reaches an agent.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unreadable_limit_refuses_a_direct_start_by_name() {
    let _scripted = camerata_test_env::EnvGuard::remove("CAMERATA_LIVE_BUILD");
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    state.projects.update(&project.id, |p| {
        p.limits
            .run
            .insert("agent_turns".into(), serde_json::json!("forty"));
    });
    let (run_id, _mode) =
        crate::start_governed_run(&state, "S-9", None, None, false, RunKind::Watched).await;
    assert_eq!(
        failure_of(&state, &run_id),
        "The saved Agent turns setting is \"forty\", which is not a whole number. Nothing was \
         started. Set it again in Settings, This project, Limits."
    );
}

/// The count and the run's creation happen under one lock: many starts at the same moment
/// against two free slots admit exactly two.
#[test]
fn starts_at_the_same_moment_admit_exactly_the_free_slots() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let mut req = SaveLimitsReq::defaults();
    req.run.insert(LimitKey::AgentsAtOnce, Some(2));
    state
        .projects
        .update(&project.id, |p| p.limits = req.to_saved());

    let starts = 16;
    let barrier = Arc::new(std::sync::Barrier::new(starts));
    let handles: Vec<_> = (0..starts)
        .map(|i| {
            let state = state.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                super::create_run_within_limits(
                    &state,
                    &format!("S-{i}"),
                    "scripted",
                    RunKind::Watched,
                )
            })
        })
        .collect();
    let results: Vec<(String, Option<String>)> =
        handles.into_iter().map(|h| h.join().unwrap()).collect();
    let admitted = results
        .iter()
        .filter(|(_, refused)| refused.is_none())
        .count();
    assert_eq!(admitted, 2, "{results:?}");
    assert_eq!(
        state.runs.snapshot_active().len(),
        2,
        "the refused runs are done"
    );
}

/// Round 3 must-fix 1: a governed run's loop-guard ceiling is the open project's Loop guard
/// (`max_iterations`), read through its limits at the run start; one that cannot be read refuses
/// the start with the sentence naming it.
#[tokio::test]
async fn a_governed_run_reads_the_projects_loop_guard_through_its_limits() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    state.projects.set_active(&project.id);
    state
        .projects
        .update(&project.id, |p| p.set_max_iterations(5));
    let limits = super::run_start_limits(&state).expect("readable");
    assert_eq!(limits.loop_guard(), 5);

    state
        .projects
        .update(&project.id, |p| p.max_iterations = 99);
    let why = super::run_start_limits(&state).unwrap_err();
    assert!(why.starts_with("The saved Loop guard setting"), "{why}");
}
