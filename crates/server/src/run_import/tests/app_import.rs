//! #906: "Import into a project" from the app (`POST /api/inspections/:id/import`) is the command
//! line's import of the same run, into the app's own store, found in the state folders the app
//! searches. A second press changes nothing. A body the route cannot read is refused, never read
//! as one that names no project. And the whole way the app offers it: a run the list of runs
//! outside every project shows is refused until a project holds exactly its repositories, then
//! leaves that list and is imported from its row on that project's Inspection screen.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;

async fn import(app: &axum::Router, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
    import_raw(app, &body.to_string(), Some("application/json")).await
}

/// `POST /api/inspections/RUN/import` with `body` as it is, with `content_type` when given.
async fn import_raw(
    app: &axum::Router,
    body: &str,
    content_type: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder()
        .method("POST")
        .uri(format!("/api/inspections/{RUN}/import"));
    if let Some(content_type) = content_type {
        request = request.header("content-type", content_type);
    }
    let resp = app
        .clone()
        .oneshot(request.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, serde_json::from_slice(&bytes).unwrap_or_default())
}

async fn get(app: &axum::Router, uri: &str) -> serde_json::Value {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "{uri}");
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// The row of `RUN` in `rows`, if it is there.
fn row_of(rows: &serde_json::Value) -> Option<serde_json::Value> {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == RUN)
        .cloned()
}

/// The app's state over the saved run `folder`: the app's own store, and the state folder the
/// app searches for saved runs.
fn state_over(app: &App, folder: &RunFolder) -> AppState {
    let state_dir = folder.dir.parent().unwrap().parent().unwrap().to_path_buf();
    app.state
        .clone()
        .with_storage_roots(crate::client_source::storage::StorageRoots {
            cli_state_dir: Some(state_dir),
            ..Default::default()
        })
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

/// A body the route cannot read is refused with 400 and nothing is written, even where one
/// project holds exactly the run's repositories: malformed JSON, a project id that is not text,
/// a misspelt field. Before, each of them was read as no body and imported into that project.
/// An empty body names no project, with or without a content type.
#[tokio::test]
async fn an_import_body_that_cannot_be_read_is_refused_and_writes_nothing() {
    let folder = saved_run(fixture_report());
    let app = app();
    let state = state_over(&app, &folder);
    let router = crate::router(state.clone());

    for (body, content_type) in [
        ("not json", Some("application/json")),
        (r#"{"project_id": 5}"#, Some("application/json")),
        (r#"{"projectId": "x"}"#, Some("application/json")),
        (r#"{"project_id": "no-such-project"}"#, None),
    ] {
        let (status, refused) = import_raw(&router, body, content_type).await;
        if content_type.is_none() {
            // Read without a content type too: it names a project, so that project is asked for.
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}: {refused}");
            assert_eq!(refused["code"], "project_unknown");
        } else {
            assert_eq!(status, StatusCode::BAD_REQUEST, "{body}: {refused}");
            assert_eq!(refused["ok"], false);
            assert_eq!(refused["code"], "bad_request");
            assert!(
                refused["message"]
                    .as_str()
                    .unwrap_or_default()
                    .starts_with("The import request could not be read ("),
                "{refused}"
            );
        }
        assert!(
            state.inspections.list(&app.project_id).is_empty(),
            "{body} wrote nothing"
        );
    }

    let (status, body) = import_raw(&router, "", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["code"], "imported");
    assert_eq!(state.inspections.list(&app.project_id).len(), 1);
}

/// The whole way the app offers the import, on one state. A command line run over a repository
/// no project holds is in the list of runs outside every project; its import is refused in the
/// app's words (no `--project`) and writes nothing. Once a project holds exactly the run's
/// repositories the run leaves that list and is listed on the project's Inspection screen with
/// "Import into a project"; pressed there, the run is imported, and neither list offers the
/// import again. The run is on the API backend, so it keeps no list of Claude Code sessions: it
/// still has its row.
#[tokio::test(flavor = "multi_thread")]
#[serial_test::serial(process_env)]
async fn a_run_outside_every_project_is_imported_from_its_projects_inspection_screen() {
    let state_root = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state_root.path());
    let state_dir = crate::scan_cache::state_dir::dir();
    let folder = saved_run(fixture_report());
    std::fs::create_dir_all(state_dir.join("runs")).unwrap();
    std::fs::rename(&folder.dir, state_dir.join("runs").join(RUN)).unwrap();
    let data = tempfile::tempdir().unwrap();
    let state = AppState::from_data_dir(data.path()).with_storage_roots(
        crate::client_source::storage::StorageRoots {
            cli_state_dir: Some(state_dir.clone()),
            ..Default::default()
        },
    );
    let router = crate::router(state.clone());

    // Outside every project: listed, and the import has nowhere to go.
    let outside = get(&router, "/api/inspections/outside").await;
    let listed = row_of(&outside["runs"]).expect("the run is outside every project");
    assert_eq!(listed["can_import"], true);
    let (status, refused) = import(&router, serde_json::json!({})).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "no_project");
    let message = refused["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(REPO)
            && message.contains("Create a project with exactly these repositories, open it")
            && !message.contains("--project"),
        "the app's words name the repositories and the way on: {message}"
    );
    assert!(state.inspections.find_run(RUN).is_none(), "nothing written");

    // A project with exactly the run's repositories: the run is its, not outside any more.
    let project = state
        .projects()
        .create("Acme", vec![REPO.to_string()])
        .expect("project");
    let outside = get(&router, "/api/inspections/outside").await;
    assert!(row_of(&outside["runs"]).is_none(), "{outside}");
    let listing = format!("/api/inspections?project_id={}", project.id);
    let screen = get(&router, &listing).await;
    let row = row_of(&screen["inspections"]).expect("the run is on the project's screen");
    assert_eq!(row["can_import"], true, "{row}");
    assert_eq!(
        row["can_delete_source"], false,
        "an API run keeps no sessions"
    );

    // Imported from its row there.
    let (status, done) = import(&router, serde_json::json!({ "project_id": project.id })).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["code"], "imported");
    assert_eq!(state.inspections.list(&project.id).len(), 1);

    // Neither list offers the import again.
    let screen = get(&router, &listing).await;
    let row = row_of(&screen["inspections"]).expect("still listed");
    assert_eq!(row["can_import"], false, "{row}");
    let outside = get(&router, "/api/inspections/outside").await;
    assert!(row_of(&outside["runs"]).is_none(), "{outside}");
}
