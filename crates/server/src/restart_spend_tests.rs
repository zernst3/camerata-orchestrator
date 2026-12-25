//! #634: "Start again on this build" (`POST /api/inspections/:id/restart`) is a fresh start, so it
//! makes the same spend checks as Start on the scan screen (#564): a client inspection needs a
//! spend limit, and a limit under the pre-flight projection refuses before any run is saved or
//! any model is called. A limit above the projection starts the inspection again as before.
//!
//! The saved inspection is made by a first start on the synthetic three-piece repository of
//! [`crate::cockpit_stop_resume_tests`] under a $5 limit, started the way a rescan starts it (no
//! start spend checks), so the run's own checkpoint pauses it before its first piece. Its finder
//! is that module's scripted stand-in agent and the fake `claude` plays the stages after the
//! finder. No live or paid model call.

use std::sync::Arc;

use super::*;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::PieceAgent;
use crate::cockpit_resume_tests::{body_json, finished};
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig, Rig};

/// The run folders in the state folder, sorted.
fn run_folders() -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(crate::run_store::runs_dir())
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids
}

/// A saved inspection of the rig's project, started under a $5 limit (under the projection of
/// about $13) with no start spend checks: its checkpoint paused it before the first piece.
pub(crate) async fn saved_inspection(rig: &Rig) -> String {
    let agent = Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>;
    let job_id = with_agent_override(
        agent,
        start_audit_job(&rig.state, request(Some(5.0)), AuditJobOptions::default()),
    )
    .await;
    let job = finished(&rig.state, &job_id).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    assert!(rig.agent.seen().is_empty(), "no piece ran under the limit");
    let runs = run_folders();
    assert_eq!(runs.len(), 1, "the first start saved one run: {runs:?}");
    runs[0].clone()
}

/// Rewrite the saved request of run `id`.
fn patch_saved_request(id: &str, patch: impl FnOnce(&mut serde_json::Value)) {
    let path = crate::run_store::runs_dir().join(id).join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    patch(&mut record["args"]);
    std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// `POST /api/inspections/:id/restart` with the rig's stand-in finder; the job's final state.
async fn restart(rig: &Rig, id: &str) -> crate::jobs::JobState {
    let agent = Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>;
    let resp = with_agent_override(
        agent,
        run_restart_start(
            State(rig.state.clone()),
            Path(id.to_string()),
            axum::extract::Query(RestartQuery::default()),
        ),
    )
    .await
    .into_response();
    assert_eq!(resp.status(), StatusCode::OK);
    let body = body_json(resp).await;
    let job_id = body["job_id"].as_str().expect("a job").to_string();
    finished(&rig.state, &job_id).await
}

/// The saved limit is under the projection: the restart is refused with the pre-flight's
/// sentence, saves no run and sends no piece. Before #634 the restart started a new run with no
/// spend check (its own checkpoint then paused it, after the run was saved).
#[test]
#[serial_test::serial(process_env)]
fn a_restart_under_its_projection_is_refused_before_any_run_is_saved() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_restart_under_its_projection_is_refused_before_any_run_is_saved",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        let before = run_folders();

        let job = restart(&rig, &saved).await;
        let why = job.message.clone().unwrap_or_default();
        assert_eq!(job.status, "failed", "{why}");
        assert!(why.contains("under the projection"), "{why}");
        assert!(why.contains("Nothing was sent to a model"), "{why}");
        assert_eq!(run_folders(), before, "no new run was saved");
        assert!(rig.agent.seen().is_empty(), "no piece was sent");
    });
}

/// A client inspection saved with no spend limit: the restart is refused with the sentence Start
/// gives, before any run is saved.
#[test]
#[serial_test::serial(process_env)]
fn a_client_restart_with_no_spend_limit_is_refused() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_client_restart_with_no_spend_limit_is_refused",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        patch_saved_request(&saved, |args| {
            args["max_cost_usd"] = serde_json::Value::Null;
        });
        rig.state
            .projects
            .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
            .unwrap();
        rig.state
            .projects
            .set_client_engagement(&rig.project_id, true, false)
            .unwrap();
        let before = run_folders();

        let job = restart(&rig, &saved).await;
        let why = job.message.clone().unwrap_or_default();
        assert_eq!(job.status, "failed", "{why}");
        assert!(why.contains("needs a spend limit"), "{why}");
        assert_eq!(run_folders(), before, "no new run was saved");
        assert!(rig.agent.seen().is_empty(), "no piece was sent");
    });
}

/// A spend limit above the projection passes the checks: the inspection starts again as a new run
/// that records where it came from, and runs every piece.
#[test]
#[serial_test::serial(process_env)]
fn a_restart_with_a_limit_above_its_projection_starts_again() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_restart_with_a_limit_above_its_projection_starts_again",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        patch_saved_request(&saved, |args| {
            args["max_cost_usd"] = serde_json::json!(100.0);
        });

        let job = restart(&rig, &saved).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(
            rig.agent.seen(),
            vec!["alpha", "beta", "gamma", "joints"],
            "the whole inspection ran again"
        );
        let runs = run_folders();
        assert_eq!(runs.len(), 2, "a new run was saved: {runs:?}");
        let new_id = runs.iter().find(|id| **id != saved).unwrap();
        let record = crate::run_store::read_record(new_id).unwrap();
        assert_eq!(record.restarted_from.as_deref(), Some(saved.as_str()));
        assert_eq!(record.args["max_cost_usd"], serde_json::json!(100.0));
    });
}
