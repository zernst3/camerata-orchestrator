//! #936: the Queue on the results screen knows its rows' run by the run id its report carries
//! (`ScanReport::run_id`, the run store's id), not by the inspection's id. The Tasks route takes
//! either as `run_id`, so the Queue's read is pinned to its run: the run the latest inspection
//! came from is served, and an earlier run is refused with `run_changed`, never answered with
//! the latest's Tasks.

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
