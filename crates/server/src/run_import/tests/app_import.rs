//! #906: "Import into a project" from the app (`POST /api/inspections/:id/import`) is the command
//! line's import of the same run, into the app's own store, found in the state folders the app
//! searches. A second press changes nothing.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;

async fn import(app: &axum::Router, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!("/api/inspections/{RUN}/import"))
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

#[tokio::test]
async fn the_app_imports_a_saved_command_line_run_into_its_own_store() {
    let folder = saved_run(fixture_report());
    let app = app();
    // The run folder's parent `runs/` is under the state folder the app searches.
    let state_dir = folder.dir.parent().unwrap().parent().unwrap().to_path_buf();
    let state = app
        .state
        .clone()
        .with_storage_roots(crate::client_source::storage::StorageRoots {
            cli_state_dir: Some(state_dir),
            ..Default::default()
        });
    let router = crate::router(state.clone());

    // A project that does not exist is refused, writing nothing.
    let (status, refused) = import(
        &router,
        serde_json::json!({ "project_id": "no-such-project" }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    assert_eq!(refused["code"], "project_unknown");
    assert!(state.inspections.list(&app.project_id).is_empty());

    let (status, body) = import(&router, serde_json::json!({ "project_id": app.project_id })).await;

    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(body["code"], "imported");
    let entries = state.inspections.list(&app.project_id);
    assert_eq!(entries.len(), 1, "one entry");
    assert_eq!(entries[0].report.run_id.as_deref(), Some(RUN));
    assert_eq!(body["entry_id"], entries[0].id.as_str());
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.starts_with(&format!("Imported run {RUN} into project Acme")),
        "{message}"
    );
    assert!(
        message.ends_with("Open the project to review it.") && !message.contains("close it"),
        "the app is open and already holds it: {message}"
    );

    // Pressed again (no project named: the one holding the run's repositories), nothing new.
    let (status, again) = import(&router, serde_json::json!({})).await;
    assert_eq!(status, StatusCode::OK, "{again}");
    assert_eq!(again["code"], "already_imported");
    assert_eq!(state.inspections.list(&app.project_id).len(), 1);
}
