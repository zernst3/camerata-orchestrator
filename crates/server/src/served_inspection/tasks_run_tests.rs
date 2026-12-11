//! #936: which inspection's Tasks the results screen reads.
//!
//! The screen names its rows' inspection by the scan answer's `inspection_id` (`inspection=`),
//! so it reads that inspection's own Tasks even after a newer inspection of the same run landed.
//! A report saved before that field carries only its saved run's id (`ScanReport::run_id`); the
//! Tasks route takes it as `run_id` while the run was recorded once, and refuses it
//! (`run_changed`) once the run names more than one inspection, rather than answer with the
//! newer one's Tasks.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use super::route_tests::{inspection, row, REPO};
use crate::{router, AppState};

async fn get(app: &axum::Router, uri: &str) -> (StatusCode, Value) {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn the_tasks_route_takes_the_run_id_the_reports_rows_carry() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec![REPO.to_string()])
        .unwrap()
        .id;
    let with_run = |mut entry: crate::inspections::InspectionEntry, run: &str| {
        entry.report.run_id = Some(run.to_string());
        entry
    };
    state
        .inspections
        .append(with_run(
            inspection(
                &pid,
                row("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs", 10, "let a = q(a);"),
                "2026-11-01T10:00:00Z",
            ),
            "run-early",
        ))
        .unwrap();
    let latest = state
        .inspections
        .append(with_run(
            inspection(
                &pid,
                row(
                    "SEC-NO-COMMAND-INJECTION-1",
                    "src/b.rs",
                    20,
                    "let b = sh(b);",
                ),
                "2026-11-08T10:00:00Z",
            ),
            "run-late",
        ))
        .unwrap();
    let app = router(state.clone());
    let tasks = |run: &str| format!("/api/projects/{pid}/review/tasks?run_id={run}");

    // The latest inspection's own run, by the id its report carries: served.
    let (status, body) = get(&app, &tasks("run-late")).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["tasks"].is_array(), "{body}");
    // By the inspection's id, as every review route takes it: served the same.
    let (status, same) = get(&app, &tasks(&latest.id)).await;
    assert_eq!(status, StatusCode::OK, "{same}");
    assert_eq!(same, body);
    // An earlier run's rows on screen: refused, never answered with the latest's Tasks.
    let (status, refused) = get(&app, &tasks("run-early")).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "run_changed", "{refused}");
}

/// Every site key the Tasks answer places in a Task.
fn placed(body: &Value) -> Vec<String> {
    body["tasks"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|t| t["rows"].as_array().into_iter().flatten())
        .filter_map(|r| r.as_str().map(str::to_string))
        .collect()
}

/// "Run what remains" (or the command line, or another window) records a second inspection of
/// the same saved run. The screen that shows the first still reads the first's Tasks by its
/// inspection id, and the run's id no longer names one inspection, so it is refused.
#[tokio::test]
async fn a_second_inspection_of_the_same_run_never_answers_for_the_first() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let pid = state
        .projects
        .create("Acme", vec![REPO.to_string()])
        .unwrap()
        .id;
    let of_run = |mut entry: crate::inspections::InspectionEntry| {
        entry.report.run_id = Some("run-1".to_string());
        entry
    };
    let first = state
        .inspections
        .append(of_run(inspection(
            &pid,
            row("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs", 10, "let a = q(a);"),
            "2026-11-01T10:00:00Z",
        )))
        .unwrap();
    let app = router(state.clone());
    let by_run = format!("/api/projects/{pid}/review/tasks?run_id=run-1");
    // Recorded once: the run's id names it.
    let (status, body) = get(&app, &by_run).await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let second = state
        .inspections
        .append(of_run(inspection(
            &pid,
            row(
                "SEC-NO-COMMAND-INJECTION-1",
                "src/b.rs",
                20,
                "let b = sh(b);",
            ),
            "2026-11-08T10:00:00Z",
        )))
        .unwrap();
    let first_key = first.report.findings[0].site_key.clone();
    let second_key = second.report.findings[0].site_key.clone();

    // The screen on the first inspection reads its own Tasks by its id.
    let own = format!("/api/projects/{pid}/review/tasks?inspection={}", first.id);
    let (status, body) = get(&app, &own).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = placed(&body);
    assert!(rows.contains(&first_key), "its own row: {body}");
    assert!(!rows.contains(&second_key), "not the newer one's: {body}");
    // The newer inspection's screen reads the newer one's.
    let newer = format!("/api/projects/{pid}/review/tasks?inspection={}", second.id);
    let (status, body) = get(&app, &newer).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(placed(&body).contains(&second_key), "{body}");

    // The run's id now names two inspections: refused, never answered with the newer's Tasks.
    let (status, refused) = get(&app, &by_run).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "run_changed", "{refused}");
}
