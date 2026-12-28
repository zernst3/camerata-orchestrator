//! What **Stop inspection** leaves behind: a partial report that never takes the place of a finished
//! inspection, and a finished one that a late press does not hide.
//!
//! On the synthetic repository of [`crate::cockpit_stop_resume_tests`]. No live or paid model call.

use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::Request;
use tower::ServiceExt;

use super::*;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{AgentRun, FollowUp, PieceAgent, PieceLimits, Room};
use crate::cockpit_resume_tests::body_json;
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig};
use crate::inspection_history::{rows, HistoryState};

/// The person presses Stop while the first part is read, and nothing is sent after it.
struct StoppedAtOnce {
    jobs: crate::jobs::JobStore,
    project: String,
}

#[async_trait::async_trait]
impl PieceAgent for StoppedAtOnce {
    async fn run(&self, _: &Room, _: &str, _: &PieceLimits) -> anyhow::Result<AgentRun> {
        if let Some(job) = self.jobs.running_job_of(&self.project) {
            self.jobs.cancel(&job);
        }
        anyhow::bail!(crate::operator_stop::STOPPED_TEXT)
    }

    async fn follow_up(
        &self,
        _: &Room,
        _: &AgentRun,
        _: &FollowUp,
        _: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        anyhow::bail!(crate::operator_stop::STOPPED_TEXT)
    }
}

#[test]
#[serial_test::serial(process_env)]
fn a_stop_never_hides_the_result_of_a_finished_inspection() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("a_stop_never_hides_the_result") {
            return;
        }
        let rig = rig();
        let (state, project) = (&rig.state, &rig.project_id);
        let ended = Arc::new(std::sync::Mutex::new(String::new()));
        let hook = {
            let ended = ended.clone();
            Arc::new(move |id: &str, _: &crate::jobs::JobState| {
                *ended.lock().unwrap() = id.to_string();
            })
        };
        let hook = state.jobs.on_end_for_tests(hook);
        let done = rig.start(None).await;
        drop(hook);
        assert_eq!(done.status, "done", "{:?}", done.message);
        let finished = rig.last_scan();
        assert!(finished.incomplete_reasons().is_empty());

        // Stop, pressed just as it ended.
        let id = ended.lock().unwrap().clone();
        let stop = format!("/api/onboard/audit/job/{id}/cancel?project_id={project}");
        let stop = Request::post(stop).body(Body::empty()).unwrap();
        let answer = crate::router(state.clone()).oneshot(stop).await.unwrap();
        assert_eq!(answer.status(), StatusCode::CONFLICT);
        let said = body_json(answer).await;
        let why = said["message"].as_str().unwrap_or_default();
        assert!(why.contains("had just ended"), "{said}");
        let job = state.jobs.get(&id).unwrap();
        assert_eq!(job.status, "done");
        assert!(job.report.is_some());

        // The next inspection is stopped in the middle.
        let agent = Arc::new(StoppedAtOnce {
            jobs: state.jobs.clone(),
            project: project.clone(),
        });
        let options = AuditJobOptions::default();
        let id = with_agent_override(agent, start_audit_job(state, request(None), options)).await;
        let saved = async {
            while state.inspections.list(project).len() < 2 {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        };
        let saved = tokio::time::timeout(Duration::from_secs(120), saved).await;
        saved.expect("what the stopped inspection found is saved");
        assert_eq!(state.jobs.get(&id).unwrap().status, "cancelled");

        assert_eq!(rig.last_scan().run_id, finished.run_id);
        let list = rows(&state.inspections.list(project), &[]);
        let stopped = list.iter().find(|row| row.run_id != finished.run_id);
        let stopped = stopped.expect("the stopped inspection is listed");
        assert!(stopped.can_open && !stopped.latest, "{stopped:?}");
        assert_ne!(stopped.state, HistoryState::Complete, "{stopped:?}");
    });
}
