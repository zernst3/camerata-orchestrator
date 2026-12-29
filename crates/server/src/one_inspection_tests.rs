//! A project has one inspection at a time. An inspection costs money, so a second start for the
//! project is refused while one runs or is being started, whichever way it is started, and a start
//! that comes to nothing leaves the project free.
//!
//! On the synthetic repository of [`crate::cockpit_stop_resume_tests`]. The finder is a stand-in
//! that never answers, so an inspection that started keeps running. No live or paid model call.

use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::http::{header, Request};
use tower::ServiceExt;

use super::*;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::{AgentRun, FollowUp, PieceAgent, PieceLimits, Room};
use crate::cockpit_resume_tests::{body_json, finished};
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig, Rig};
use crate::restart_spend_tests::saved_inspection;

/// Counts the pieces it is asked for and never answers.
#[derive(Clone, Default)]
struct NeverAnswers(Arc<Mutex<usize>>);

#[async_trait::async_trait]
impl PieceAgent for NeverAnswers {
    async fn run(&self, _: &Room, _: &str, _: &PieceLimits) -> anyhow::Result<AgentRun> {
        *self.0.lock().unwrap() += 1;
        std::future::pending().await
    }

    async fn follow_up(
        &self,
        _: &Room,
        _: &AgentRun,
        _: &FollowUp,
        _: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        std::future::pending().await
    }
}

/// `POST path`, as the app sends it.
async fn post(rig: &Rig, path: &str, body: String) -> (StatusCode, serde_json::Value) {
    let request = Request::builder()
        .method("POST")
        .uri(path)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let agent = Arc::new(NeverAnswers::default()) as Arc<dyn PieceAgent>;
    let answer = with_agent_override(agent, crate::router(rig.state.clone()).oneshot(request));
    let answer = answer.await.unwrap();
    (answer.status(), body_json(answer).await)
}

/// Press Start for `project` under a spend limit.
async fn start(rig: &Rig, project: &str, limit: f64) -> (StatusCode, serde_json::Value) {
    let path = format!("/api/onboard/audit/start?project_id={project}");
    let body = serde_json::to_string(&request(Some(limit))).unwrap();
    post(rig, &path, body).await
}

fn running(rig: &Rig, answer: &serde_json::Value) -> bool {
    let id = answer["job_id"].as_str().expect("a job");
    rig.state.jobs.get(id).expect("the job").status == "running"
}

/// The refusal of a second start: it names the inspection that is there.
fn assert_refused(answer: &(StatusCode, serde_json::Value), there: &serde_json::Value) {
    let (status, body) = answer;
    assert_eq!(*status, StatusCode::CONFLICT, "{body}");
    let why = body["error"].as_str().or(body["message"].as_str());
    let why = why.unwrap_or_default();
    assert!(why.contains("already running"), "{body}");
    assert_eq!(body["running_job"], there["job_id"], "{body}");
    assert!(body["job_id"].is_null(), "nothing was started: {body}");
}

#[test]
#[serial_test::serial(process_env)]
fn two_starts_at_the_same_moment_make_one_inspection() {
    on_runtime_workers(async {
        let rig = rig();
        let (a, b) = tokio::join!(
            start(&rig, &rig.project_id, 100.0),
            start(&rig, &rig.project_id, 100.0)
        );
        let (first, second) = if a.0 == StatusCode::OK {
            (a, b)
        } else {
            (b, a)
        };
        assert_eq!(first.0, StatusCode::OK, "{}", first.1);
        assert_refused(&second, &first.1);
        assert!(running(&rig, &first.1));
        // Also later, for as long as it runs. Once it is stopped, the project is free.
        assert_refused(&start(&rig, &rig.project_id, 100.0).await, &first.1);
        rig.state.jobs.cancel(first.1["job_id"].as_str().unwrap());
        let next = start(&rig, &rig.project_id, 100.0).await;
        assert_eq!(next.0, StatusCode::OK, "{}", next.1);
        assert!(running(&rig, &next.1));
    });
}

#[test]
#[serial_test::serial(process_env)]
fn a_start_that_fails_leaves_the_project_free() {
    on_runtime_workers(async {
        let rig = rig();
        let failed = start(&rig, &rig.project_id, 5.0).await;
        let job = finished(&rig.state, failed.1["job_id"].as_str().unwrap()).await;
        let why = job.message.unwrap_or_default();
        assert!(why.contains("under the projection"), "{why}");
        let next = start(&rig, &rig.project_id, 100.0).await;
        assert_eq!(next.0, StatusCode::OK, "{}", next.1);
        assert!(running(&rig, &next.1));
    });
}

/// The app closed the connection while the server was still working the plan out.
#[test]
#[serial_test::serial(process_env)]
fn a_start_whose_request_is_dropped_leaves_the_project_free() {
    on_runtime_workers(async {
        let rig = rig();
        let mut dropped = Box::pin(start(&rig, &rig.project_id, 100.0));
        assert!(futures::poll!(&mut dropped).is_pending());
        let meanwhile = start(&rig, &rig.project_id, 100.0).await;
        assert_eq!(meanwhile.0, StatusCode::CONFLICT, "{}", meanwhile.1);
        drop(dropped);
        let next = start(&rig, &rig.project_id, 100.0).await;
        assert_eq!(next.0, StatusCode::OK, "{}", next.1);
        assert!(running(&rig, &next.1));
    });
}

#[test]
#[serial_test::serial(process_env)]
fn another_project_can_be_inspected_at_the_same_time() {
    on_runtime_workers(async {
        let rig = rig();
        let projects = &rig.state.projects;
        let ours = projects.get(&rig.project_id).unwrap();
        let other = projects.create("Another", ours.repos.clone()).unwrap().id;
        projects.set_backend(&other, ours.backend).unwrap();
        projects
            .set_client_engagement(&other, false, false)
            .unwrap();
        let (a, b) = tokio::join!(
            start(&rig, &rig.project_id, 100.0),
            start(&rig, &other, 100.0)
        );
        for answer in [&a, &b] {
            assert_eq!(answer.0, StatusCode::OK, "{}", answer.1);
            assert!(running(&rig, &answer.1));
        }
        assert_ne!(a.1["job_id"], b.1["job_id"]);
    });
}

/// "Run what remains" and "Start again on this build" are starts as well.
#[test]
#[serial_test::serial(process_env)]
fn a_saved_inspection_is_not_started_beside_a_running_one() {
    on_runtime_workers(async {
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        let there = start(&rig, &rig.project_id, 100.0).await;
        assert!(running(&rig, &there.1));
        for path in [
            format!("/api/inspections/{saved}/resume?max_cost_usd=100"),
            format!("/api/inspections/{saved}/restart?max_cost_usd=100"),
        ] {
            assert_refused(&post(&rig, &path, String::new()).await, &there.1);
        }
        rig.state.jobs.cancel(there.1["job_id"].as_str().unwrap());
        let resume = format!("/api/inspections/{saved}/resume?max_cost_usd=100");
        let resumed = post(&rig, &resume, String::new()).await;
        assert_eq!(resumed.0, StatusCode::OK, "{}", resumed.1);
        assert_refused(&start(&rig, &rig.project_id, 100.0).await, &resumed.1);
    });
}

/// Deleting the project's source takes its stopped jobs away, also while the plan of one is still
/// made. The inspection that was stopped does not start after that.
#[test]
#[serial_test::serial(process_env)]
fn an_inspection_stopped_and_removed_while_it_is_planned_does_not_start() {
    on_runtime_workers(async {
        let rig = rig();
        let mut started = Box::pin(start(&rig, &rig.project_id, 100.0));
        assert!(futures::poll!(&mut started).is_pending());
        let jobs = &rig.state.jobs;
        let id = jobs.running_job_of(&rig.project_id).expect("the job");
        jobs.cancel(&id);
        assert_eq!(jobs.remove_finished_for_project(&rig.project_id), 1);
        let answer = started.await;
        assert_eq!(answer.1["job_id"], id.as_str(), "{}", answer.1);
        // An inspection that starts makes its run folder first of all.
        for _ in 0..20 {
            let runs = std::fs::read_dir(crate::run_store::runs_dir());
            assert_eq!(runs.into_iter().flatten().count(), 0, "a run was started");
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    });
}

/// A stop names the project, and only the inspection of that project is stopped.
#[test]
#[serial_test::serial(process_env)]
fn a_stop_leaves_the_inspection_of_another_project_alone() {
    on_runtime_workers(async {
        let rig = rig();
        let there = start(&rig, &rig.project_id, 100.0).await;
        let id = there.1["job_id"].as_str().unwrap();
        let stop = |of: &str| format!("/api/onboard/audit/job/{id}/cancel?project_id={of}");
        let router = || crate::router(rig.state.clone());
        let send =
            |path: String| router().oneshot(Request::post(path).body(Body::empty()).unwrap());

        let other = send(stop("another")).await.unwrap();
        assert_eq!(other.status(), StatusCode::CONFLICT);
        assert!(running(&rig, &there.1));
        let ours = send(stop(&rig.project_id)).await.unwrap();
        assert_eq!(ours.status(), StatusCode::NO_CONTENT);
        assert!(!running(&rig, &there.1));
    });
}
