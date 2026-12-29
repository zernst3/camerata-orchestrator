//! #927: **Start again on this build** takes a new spend limit. `POST
//! /api/inspections/:id/restart?max_cost_usd=<dollars>` starts the inspection again under that
//! limit instead of the one it was saved with, validated as the scan screen validates its own: a
//! positive dollar amount, or blank for no limit. A value that is not one refuses with 400 and
//! starts nothing. With no `max_cost_usd` the saved limit stands, as before.
//!
//! The saved inspection is the one [`crate::restart_spend_tests`] restarts: a first start on the
//! synthetic three-piece repository under a $5 limit (under the projection of about $13), paused
//! by its checkpoint before its first piece. Its finder is the scripted stand-in agent and the
//! fake `claude` plays the stages after it. No live or paid model call.

use std::sync::Arc;

use super::*;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::agent_finder::PieceAgent;
use crate::cockpit_resume_tests::{body_json, finished};
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig, Rig};
use tower::ServiceExt as _;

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

/// A saved inspection of the rig's project under a $5 limit, its checkpoint paused before the
/// first piece. Its id.
async fn saved_inspection(rig: &Rig) -> String {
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

/// `POST /api/inspections/<id>/restart<query>` through the app's router, with the rig's
/// stand-in finder: the status and body.
async fn post_restart(rig: &Rig, id: &str, query: &str) -> (StatusCode, serde_json::Value) {
    let agent = Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>;
    let req = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/api/inspections/{id}/restart{query}"))
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = with_agent_override(agent, router(rig.state.clone()).oneshot(req))
        .await
        .unwrap();
    let status = resp.status();
    (status, body_json(resp).await)
}

/// The restart's job, run to its end.
async fn restart_job(rig: &Rig, id: &str, query: &str) -> crate::jobs::JobState {
    let (status, body) = post_restart(rig, id, query).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let job_id = body["job_id"].as_str().expect("a job").to_string();
    finished(&rig.state, &job_id).await
}

/// The saved $5 limit is under the projection, so a plain restart is refused (#634). A new limit
/// above the projection, sent with the restart, starts the inspection again under that limit:
/// the new run saves it and every piece runs. Before #927 the route ignored the new limit and
/// refused with the saved one.
#[test]
#[serial_test::serial(process_env)]
fn a_restart_with_a_new_limit_above_the_projection_starts_again_under_it() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_restart_with_a_new_limit_above_the_projection_starts_again_under_it",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;

        let job = restart_job(&rig, &saved, "?max_cost_usd=100").await;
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
        // The run it started from keeps its own limit.
        assert_eq!(
            crate::run_store::read_record(&saved).unwrap().args["max_cost_usd"],
            serde_json::json!(5.0)
        );
    });
}

/// A new limit is held to the spend checks of a fresh start: one still under the projection is
/// refused with Start's sentence, before any run is saved.
#[test]
#[serial_test::serial(process_env)]
fn a_restart_with_a_new_limit_still_under_the_projection_is_refused() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_restart_with_a_new_limit_still_under_the_projection_is_refused",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        let before = run_folders();

        let job = restart_job(&rig, &saved, "?max_cost_usd=6").await;
        let why = job.message.clone().unwrap_or_default();
        assert_eq!(job.status, "failed", "{why}");
        assert!(why.contains("under the projection"), "{why}");
        assert!(
            why.contains("$6.00"),
            "the new limit is the one checked: {why}"
        );
        assert_eq!(run_folders(), before, "no new run was saved");
        assert!(rig.agent.seen().is_empty(), "no piece was sent");
    });
}

/// A limit that is not a positive dollar amount is refused with 400 and the scan screen's
/// sentence: no job, no run, no piece. Before #927 the value was ignored and a job started.
#[test]
#[serial_test::serial(process_env)]
fn a_restart_with_a_limit_that_is_not_a_positive_amount_starts_nothing() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_restart_with_a_limit_that_is_not_a_positive_amount_starts_nothing",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        let before = run_folders();

        for bad in ["0", "-5", "abc", "NaN", "inf", "1e999"] {
            let (status, body) = post_restart(&rig, &saved, &format!("?max_cost_usd={bad}")).await;
            assert_eq!(status, StatusCode::BAD_REQUEST, "{bad}: {body}");
            assert!(body["job_id"].is_null(), "{bad}: no job: {body}");
            let why = body["error"].as_str().unwrap_or_default();
            assert!(
                why.contains(&format!(
                    "The spend limit \"{bad}\" is not a positive dollar amount"
                )),
                "{bad}: {why}"
            );
            assert!(why.contains("Nothing was started"), "{why}");
        }
        assert_eq!(run_folders(), before, "no new run was saved");
        assert!(rig.agent.seen().is_empty(), "no piece was sent");
    });
}

/// A blank limit is no limit, as on the scan screen: a client inspection then fails the job with
/// Start's sentence (it needs a limit), not with the saved limit's projection refusal.
#[test]
#[serial_test::serial(process_env)]
fn a_restart_with_a_blank_limit_runs_with_no_limit() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "a_restart_with_a_blank_limit_runs_with_no_limit",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        rig.state
            .projects
            .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
            .unwrap();
        rig.state
            .projects
            .set_client_engagement(&rig.project_id, true, false)
            .unwrap();
        let before = run_folders();

        let job = restart_job(&rig, &saved, "?max_cost_usd=").await;
        let why = job.message.clone().unwrap_or_default();
        assert_eq!(job.status, "failed", "{why}");
        assert!(why.contains("needs a spend limit"), "{why}");
        assert_eq!(run_folders(), before, "no new run was saved");
    });
}

/// `GET /api/inspections` lists each saved inspection's spend limit, the figure **Start again on
/// this build** fills its limit field with; `null` for one saved with none.
#[test]
#[serial_test::serial(process_env)]
fn the_inspection_list_carries_each_saved_limit() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("the_inspection_list_carries_each_saved_limit") {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        let listed = |rows: &serde_json::Value| -> serde_json::Value {
            rows["inspections"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == serde_json::json!(saved))
                .cloned()
                .expect("the saved inspection is listed")
        };
        let list = |rig: &Rig| {
            let state = rig.state.clone();
            async move {
                let req = axum::http::Request::builder()
                    .uri("/api/inspections")
                    .body(axum::body::Body::empty())
                    .unwrap();
                let resp = router(state).oneshot(req).await.unwrap();
                assert_eq!(resp.status(), StatusCode::OK);
                body_json(resp).await
            }
        };
        let row = listed(&list(&rig).await);
        assert_eq!(row["spend_limit_usd"], serde_json::json!(5.0), "{row}");

        let path = crate::run_store::runs_dir().join(&saved).join("run.json");
        let mut record: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        record["args"]["max_cost_usd"] = serde_json::Value::Null;
        std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
        let row = listed(&list(&rig).await);
        assert!(row["spend_limit_usd"].is_null(), "{row}");
    });
}

/// An inspection that continues from a delivered one is not started again without that link, and
/// nothing is saved or run.
#[test]
#[serial_test::serial(process_env)]
fn an_inspection_after_fixes_is_not_started_again_without_its_link() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "an_inspection_after_fixes_is_not_started_again_without_its_link",
        ) {
            return;
        }
        let rig = rig();
        let saved = saved_inspection(&rig).await;
        crate::cockpit_resume_tests::patch_saved_run(&saved, |v| {
            v["earlier"] = serde_json::json!({
                "inspection": "insp-1",
                "package": "ab".repeat(32),
                "purpose": "after_fixes",
                "inspected_at": "2026-11-02T10:00:00Z",
                "released_at": "2026-11-05T12:00:00Z",
                "repos": [],
                "rules_fingerprint": "rules-1",
            });
        });
        let before = run_folders();
        let (status, body) = post_restart(&rig, &saved, "?max_cost_usd=100").await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        let why = body["error"].as_str().unwrap_or_default();
        assert!(why.contains("would lose that link"), "{why}");
        assert_eq!(run_folders(), before);
        assert!(rig.agent.seen().is_empty(), "nothing ran");
    });
}
