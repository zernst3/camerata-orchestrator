#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The scheduler entry routes (#794) through the real router: the default state installs
//! nothing, install and remove answer the row, a refusal answers 409 with its sentence and the
//! row, and neither touches a project's schedule or its history.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::scheduler_entry::{
    EntryState, INSTALL_ROUTE, NOT_MAC_SENTENCE, REMOVE_ROUTE, ROUTE,
};
use camerata_app_core::launchd_entry::LABEL;
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use super::tests::{Probe, Recording};
use super::{HostParts, SchedulerHost};
use crate::{router, AppState};

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

struct Served {
    dir: tempfile::TempDir,
    home: PathBuf,
    launchd: Arc<Recording>,
    probe: Arc<Probe>,
    app: axum::Router,
}

fn served() -> Served {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("camerata");
    std::fs::create_dir_all(&data).unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let program = dir.path().join("camerata-program");
    std::fs::write(&program, "made-up program").unwrap();
    let launchd = Arc::new(Recording::default());
    let probe = Arc::new(Probe::default());
    let state =
        AppState::from_data_dir(&data).with_scheduler_host(SchedulerHost::with_parts(HostParts {
            mac: true,
            home: Some(home.clone()),
            program: Some(program),
            launchd: launchd.clone(),
            probe: probe.clone(),
        }));
    Served {
        dir,
        home,
        launchd,
        probe,
        app: router(state),
    }
}

impl Served {
    fn entry(&self) -> PathBuf {
        self.home
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist"))
    }
}

#[tokio::test]
async fn a_state_built_for_tests_installs_nothing_and_answers_as_off_the_mac() {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let app = router(state);
    let (status, view) = call(&app, "GET", ROUTE, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "not_mac");
    assert_eq!(view["sentence"], NOT_MAC_SENTENCE);
    let (status, body) = call(
        &app,
        "POST",
        INSTALL_ROUTE,
        Some(json!({ "shown_text": "x" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], NOT_MAC_SENTENCE);
    assert_eq!(body["view"]["state"], "not_mac");
    let (status, body) = call(
        &app,
        "POST",
        REMOVE_ROUTE,
        Some(json!({ "confirmed": true })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], NOT_MAC_SENTENCE);
}

#[tokio::test]
async fn get_answers_the_row_and_the_text_install_would_write() {
    let s = served();
    let (status, view) = call(&s.app, "GET", ROUTE, None).await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "not_installed");
    assert_eq!(view["label"], LABEL);
    assert_eq!(view["path"], s.entry().to_str().unwrap());
    assert!(view["install_text"]
        .as_str()
        .unwrap()
        .contains("<string>run-due</string>"));
    assert!(s.launchd.calls().is_empty());
}

#[tokio::test]
async fn install_then_remove_through_the_routes() {
    let s = served();
    let (_, view) = call(&s.app, "GET", ROUTE, None).await;
    let text = view["install_text"].as_str().unwrap().to_string();

    let (status, view) = call(
        &s.app,
        "POST",
        INSTALL_ROUTE,
        Some(json!({ "shown_text": text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "installed");
    assert_eq!(
        view["sentence"],
        "Installed. Checks every 60 minutes and at login."
    );
    assert_eq!(std::fs::read_to_string(s.entry()).unwrap(), text);

    let (status, view) = call(
        &s.app,
        "POST",
        REMOVE_ROUTE,
        Some(json!({ "confirmed": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{view}");
    assert_eq!(view["state"], "not_installed");
    assert!(!s.entry().exists());
}

#[tokio::test]
async fn a_refused_install_answers_its_sentence_and_the_row_as_it_is() {
    let s = served();
    *s.probe.refuse.lock().unwrap() =
        Some("this Camerata program has no schedule run-due command yet".into());
    let (_, view) = call(&s.app, "GET", ROUTE, None).await;
    let text = view["install_text"].as_str().unwrap().to_string();
    let (status, body) = call(
        &s.app,
        "POST",
        INSTALL_ROUTE,
        Some(json!({ "shown_text": text })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"],
        "Not installed: this Camerata program has no schedule run-due command yet."
    );
    assert_eq!(body["view"]["state"], "not_installed");
    assert!(!s.entry().exists());
}

#[tokio::test]
async fn an_install_with_no_shown_text_is_refused_before_anything_runs() {
    let s = served();
    let (status, _) = call(&s.app, "POST", INSTALL_ROUTE, Some(json!({}))).await;
    assert!(status.is_client_error(), "{status}");
    assert!(s.launchd.calls().is_empty());
    assert!(s.probe.calls.lock().unwrap().is_empty());
}

fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for sub in ["schedules", "schedule-history"] {
        for e in std::fs::read_dir(dir.join(sub)).unwrap().flatten() {
            out.push((e.path(), std::fs::read(e.path()).unwrap()));
        }
    }
    out.sort();
    out
}

#[tokio::test]
async fn installing_and_removing_the_entry_never_touches_a_schedule_or_its_history() {
    let s = served();
    let data = s.dir.path().join("camerata");
    std::fs::create_dir_all(data.join("schedules")).unwrap();
    std::fs::create_dir_all(data.join("schedule-history")).unwrap();
    std::fs::write(data.join("schedules/acme-portal.json"), r#"{"made":"up"}"#).unwrap();
    std::fs::write(
        data.join("schedule-history/acme-portal.jsonl"),
        "{\"made\":\"up\"}\n",
    )
    .unwrap();
    let before = snapshot(&data);

    let (_, view) = call(&s.app, "GET", ROUTE, None).await;
    let text = view["install_text"].as_str().unwrap().to_string();
    let (status, _) = call(
        &s.app,
        "POST",
        INSTALL_ROUTE,
        Some(json!({ "shown_text": text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        snapshot(&data),
        before,
        "install left every schedule as it was"
    );
    let (status, _) = call(
        &s.app,
        "POST",
        REMOVE_ROUTE,
        Some(json!({ "confirmed": true })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        snapshot(&data),
        before,
        "remove left every schedule as it was"
    );
    assert_eq!(
        serde_json::from_value::<EntryState>(
            call(&s.app, "GET", ROUTE, None).await.1["state"].clone()
        )
        .unwrap(),
        EntryState::NotInstalled
    );
}

/// Review round 2: a removal is a JSON request, so a page in the owner's browser cannot send it
/// as a plain form post (a JSON body needs a preflight the server never grants).
#[tokio::test]
async fn a_remove_that_is_not_a_confirmed_json_request_removes_nothing() {
    let s = served();
    let (_, view) = call(&s.app, "GET", ROUTE, None).await;
    let text = view["install_text"].as_str().unwrap().to_string();
    let (status, _) = call(
        &s.app,
        "POST",
        INSTALL_ROUTE,
        Some(json!({ "shown_text": text })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let calls = s.launchd.calls().len();

    // No body, as a cross-site form post or a no-cors fetch sends it.
    let resp = s
        .app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(REMOVE_ROUTE)
                .header("content-type", "application/x-www-form-urlencoded")
                .body(Body::from("confirmed=true"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(resp.status().is_client_error(), "{}", resp.status());
    let (status, _) = call(&s.app, "POST", REMOVE_ROUTE, None).await;
    assert!(status.is_client_error(), "{status}");
    let (status, body) = call(
        &s.app,
        "POST",
        REMOVE_ROUTE,
        Some(json!({ "confirmed": false })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"], "Not removed: the removal was not confirmed.");

    assert!(s.entry().exists(), "the entry is still there");
    assert_eq!(
        s.launchd.calls()[calls..].to_vec(),
        vec![format!("is_loaded {LABEL}")],
        "launchd was asked nothing but the row's own question (#1002): nothing unregistered"
    );
}
