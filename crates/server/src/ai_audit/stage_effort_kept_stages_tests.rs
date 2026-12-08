#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The stage effort mechanism on a stage that stays (#673, round 4; #524): each inspection
//! stage's effort is a project setting read at the inspection start. These tests use Fix
//! writing, which stays after the older finder goes (#526), so the mechanism keeps its coverage:
//! a saved effort that cannot be read refuses both inspection starts by name, the efforts hold
//! only inside the run, and the telemetry counts a call at the effort it was sent at.

use std::sync::Arc;

use camerata_api_types::limits::{InspectionStage, SaveLimitsReq};
use camerata_worktracker::InMemoryStoryStore;

use crate::AppState;

fn audit_req() -> crate::routes::AuditReq {
    serde_json::from_value(serde_json::json!({
        "repos": ["acme/app"],
        "rules": [{ "id": "ARCH-EFFORT-TEST-1", "directive": "effort test rule" }],
        "mode": "parallel",
    }))
    .expect("an audit request")
}

/// A project whose Fix writing effort is saved as `effort`.
fn project_with_fix_effort(state: &AppState, effort: serde_json::Value) -> crate::project::Project {
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let mut saved = SaveLimitsReq::defaults().to_saved();
    saved
        .stage_effort
        .insert(InspectionStage::FixGeneration.id().to_string(), effort);
    state
        .projects
        .update(&project.id, |p| p.limits = saved)
        .unwrap()
}

#[tokio::test]
async fn an_unreadable_saved_stage_effort_refuses_the_inspection_by_name() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = project_with_fix_effort(&state, serde_json::json!("very high"));
    let job_id = crate::start_audit_job(
        &state,
        audit_req(),
        crate::routes::AuditJobOptions {
            project_id: Some(project.id.clone()),
            ..Default::default()
        },
    )
    .await;
    let job = state.jobs.get(&job_id).expect("the job is recorded");
    assert_eq!(job.status, "failed");
    assert_eq!(
        job.message.as_deref(),
        Some(
            "The saved Fix writing effort setting is \"very high\", which is not one of low, \
             medium, high, xhigh, max. Nothing was started. Set it again in Settings, This \
             project, Limits."
        )
    );
}

/// Outside a run (the pre-flight estimate, `camerata inspect`) every stage asks for its default;
/// inside one, for the run's saved effort. A project with nothing saved runs at the defaults.
#[tokio::test]
async fn the_stage_efforts_hold_inside_the_run_and_nowhere_else() {
    use crate::ai_audit::{stage_effort, Stage};
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let plain = state.projects.create("Plain", vec![]).expect("project");
    assert_eq!(
        crate::inspection_stage_efforts(Some(&plain)).unwrap(),
        camerata_api_types::limits::StageEfforts::default()
    );
    let project = project_with_fix_effort(&state, serde_json::json!("max"));
    let efforts = crate::inspection_stage_efforts(Some(&project)).unwrap();
    assert_eq!(stage_effort(Stage::FixGeneration), Some("low"));
    let inside = crate::ai_audit::with_run_stage_efforts(efforts, async {
        (
            stage_effort(Stage::FixGeneration),
            crate::ai_audit::fix_effort(),
            stage_effort(Stage::Calibration),
        )
    })
    .await;
    assert_eq!(inside, (Some("max"), "max", Some("medium")));
    assert_eq!(
        stage_effort(Stage::FixGeneration),
        Some("low"),
        "only inside the run"
    );
}

/// The synchronous inspection refuses the same way: the report says why and nothing ran.
#[tokio::test]
async fn an_unreadable_saved_stage_effort_refuses_the_synchronous_scan_by_name() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    project_with_fix_effort(&state, serde_json::json!("very high"));
    let axum::Json(report) =
        crate::onboard_audit(axum::extract::State(state.clone()), axum::Json(audit_req())).await;
    assert!(report.blocked, "nothing ran");
    assert_eq!(
        report.message.as_deref(),
        Some(
            "The saved Fix writing effort setting is \"very high\", which is not one of low, \
             medium, high, xhigh, max. Nothing was started. Set it again in Settings, This \
             project, Limits."
        )
    );
    assert!(report.actual_usage.is_none(), "nothing was spent");
}

/// The stage telemetry counts each call under the effort it was sent at: it records inside the
/// run, so a saved stage effort is what the report's Model stages names (the blocker TECHNICAL
/// recorded on #673).
#[tokio::test]
async fn the_telemetry_counts_a_call_at_the_saved_effort_it_was_sent_at() {
    use crate::ai_audit::Stage;
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = project_with_fix_effort(&state, serde_json::json!("max"));
    let efforts = crate::inspection_stage_efforts(Some(&project)).unwrap();
    let model = "claude-opus-5-5";
    let inside = crate::ai_audit::with_run_stage_efforts(efforts, async {
        crate::stage_telemetry::effort_key_of(Stage::FixGeneration, model, "api")
    })
    .await;
    assert_eq!(inside, "max");
}
