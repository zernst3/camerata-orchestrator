//! The counts behind the cards of the Projects home.

use super::*;
use crate::client_source::test_support::{fixture, report_at, Fx, REPO};
use crate::run_store::{NewRun, RunOrigin, RunStore};
use camerata_test_env::EnvGuard;
use http_body_util::BodyExt;
use tower::ServiceExt;

const SHA: &str = "1111111111111111111111111111111111111111";

/// Save an inspection over the first `repos` repositories; `failed` leaves it in part.
fn inspected(fx: &Fx, started: &str, repos: usize, failed: bool) {
    let mut report = report_at(REPO, SHA);
    report.provenance.started_at = started.to_string();
    let first = report.provenance.audited_refs[0].clone();
    for n in 1..repos {
        let mut more = first.clone();
        more.repo = format!("acme/more-{n}");
        report.provenance.audited_refs.push(more);
    }
    if failed {
        report.ai_error = Some("the review did not finish".to_string());
    }
    fx.state.set_last_scan(fx.project_id.clone(), report);
}

/// Start a saved run of the project over `repos` repositories. It works until it is dropped.
fn started_run(fx: &Fx, repos: usize) -> std::sync::Arc<RunStore> {
    let controls = crate::cost_cap::RunControls::default();
    let model = Some("claude-sonnet-5-5");
    RunStore::create(NewRun {
        project_key: "acme".to_string(),
        repos: (0..repos)
            .map(|n| (format!("acme/run-{n}"), fx.checkout.clone()))
            .collect(),
        models: crate::run_store::ModelsRecord::from_picks(
            model, None, &controls, "api", "parallel",
        ),
        ai_scan_key: crate::scan_cache::AiScanKey::new(
            &crate::ai_audit::resolve_audit_model(model),
            None,
            &[],
        ),
        args: serde_json::json!({}),
        estimate_usd: None,
        include_alternatives: true,
        origin: RunOrigin::Cockpit,
        project_id: Some(fx.project_id.clone()),
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &controls),
        rules: None,
        restarted_from: None,
    })
    .expect("the run is created")
}

async fn answered(fx: &Fx) -> InspectionsByProject {
    let request = axum::http::Request::builder()
        .uri("/api/projects/inspections")
        .body(axum::body::Body::empty())
        .unwrap();
    let response = crate::router(fx.state.clone())
        .oneshot(request)
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// Each kind counts the repositories of its newest inspection, over every inspection of the
/// project, and a running one never hides an older complete one.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn each_project_is_answered_with_the_newest_inspection_of_each_kind() {
    let fx = fixture();
    let _env = EnvGuard::set("CAMERATA_STATE_DIR", fx.root.join("cli-state"));
    let other = fx
        .state
        .projects
        .create("Another project", Vec::new())
        .unwrap();
    assert_eq!(
        answered(&fx).await[&other.id],
        ProjectInspections::default()
    );

    inspected(&fx, "2026-12-01T10:00:00Z", 3, false);
    inspected(&fx, "2026-12-02T10:00:00Z", 1, false);
    inspected(&fx, "2026-12-03T10:00:00Z", 2, true);
    let run = started_run(&fx, 4);
    let all = answered(&fx).await;
    assert_eq!(
        all[&fx.project_id],
        ProjectInspections {
            running: Some(4),
            complete: Some(1),
            in_part: Some(2),
            not_finished: None,
        }
    );
    assert_eq!(all[&other.id], ProjectInspections::default());

    // Its process went away before it saved a report.
    drop(run);
    let after = &answered(&fx).await[&fx.project_id];
    assert_eq!((after.running, after.not_finished), (None, Some(4)));
}

/// An inspection that can be opened is found however many later ones stopped before they saved
/// anything (a page of the list holds 20).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_that_can_be_opened_is_found_behind_many_that_saved_nothing() {
    let fx = fixture();
    let _env = EnvGuard::set("CAMERATA_STATE_DIR", fx.root.join("cli-state"));
    inspected(&fx, "2026-12-01T10:00:00Z", 2, true);
    for _ in 0..21 {
        drop(started_run(&fx, 1));
    }
    let of = &answered(&fx).await[&fx.project_id];
    assert_eq!((of.in_part, of.not_finished), (Some(2), Some(1)));
}

/// A run that recorded its report again is one inspection, by its newest record; it runs again
/// while its process works, and its report still counts.
#[test]
#[serial_test::serial(process_env)]
fn a_resumed_run_is_one_inspection_and_counts_as_running_while_it_works() {
    let fx = fixture();
    let _env = EnvGuard::set("CAMERATA_STATE_DIR", fx.root.join("cli-state"));
    let run = started_run(&fx, 1);
    let mut first = report_at(REPO, SHA);
    first.run_id = Some(run.run_id());
    let mut again = first.clone();
    again.provenance.started_at = "2026-12-05T10:00:00Z".to_string();
    again.ai_error = Some("the review did not finish".to_string());
    let entries = [first, again].map(|report| {
        fx.state.set_last_scan(fx.project_id.clone(), report);
        fx.state.inspections.list(&fx.project_id).remove(0)
    });
    let with = |status| counts(&entries, [(run.record(), status)].iter());
    let live = with(InspectionStatus::Live);
    assert_eq!((live.running, live.in_part), (Some(1), Some(1)));
    assert_eq!(live.complete, None, "the newest record of the run counts");
    let cut = with(InspectionStatus::Interrupted);
    assert_eq!((cut.running, cut.not_finished), (None, None));
}
