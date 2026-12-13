#![allow(clippy::unwrap_used)]
//! #829: the synchronous audit route (`POST /api/onboard/audit`) is gone. It had no product caller
//! since #699: the app starts every inspection as a saved job (`POST /api/onboard/audit/start`),
//! the command line runs its own pipeline and the chat tools never called it.
//!
//! A request to the old path, by any method, gets the router's plain 404, and nothing runs: no
//! model is asked, no job is started and no run folder is made. The job route next to it still
//! answers, so the 404 is the old path's alone.
//!
//! No network, no spawned program, no model.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse};
use camerata_server::network_wait::with_app_run_model;
use camerata_server::{router, AppState};
use tower::ServiceExt;

/// A model that counts the calls it is asked and answers none of them.
#[derive(Default)]
struct Recording {
    calls: AtomicUsize,
}

#[async_trait]
impl LlmPort for Recording {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("no model may be called")
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The request body the old route took: one repository and no rules.
fn old_body() -> serde_json::Value {
    serde_json::json!({ "repos": ["acme/app"], "rules": [], "run_ai_review": true })
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_old_synchronous_audit_path_answers_404_and_runs_nothing() {
    let data = tempfile::tempdir().unwrap();
    let state_dir = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state_dir.path());
    let state = AppState::from_data_dir(&data.path().join("camerata"));
    state
        .projects()
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap();
    let app = router(state);
    let model = Arc::new(Recording::default());

    for (method, path) in [
        ("POST", "/api/onboard/audit"),
        ("POST", "/api/onboard/audit/"),
        ("GET", "/api/onboard/audit"),
        ("PUT", "/api/onboard/audit"),
    ] {
        let req = Request::builder()
            .method(method)
            .uri(path)
            .header("content-type", "application/json")
            .body(Body::from(old_body().to_string()))
            .unwrap();
        let as_model: Arc<dyn LlmPort> = model.clone();
        let resp = with_app_run_model(as_model, app.clone().oneshot(req))
            .await
            .unwrap();
        assert_eq!(
            resp.status(),
            StatusCode::NOT_FOUND,
            "{method} {path} must answer 404: the synchronous audit route is gone"
        );
    }

    assert_eq!(
        model.calls.load(Ordering::SeqCst),
        0,
        "no model may be called"
    );
    let runs = camerata_server::run_store::runs_dir();
    assert!(
        runs.starts_with(state_dir.path()),
        "the runs folder in use is the test's: {}",
        runs.display()
    );
    let folders = std::fs::read_dir(&runs).map_or(0, |d| d.count());
    assert_eq!(folders, 0, "no run record may be created");

    // The job route beside it still answers: the 404 is the old path's alone. An unknown job id
    // reads as `null` with 200 from the route itself, never as a missing route.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/onboard/audit/job/no-such-job")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "the job route is mounted");
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    assert_eq!(&bytes[..], b"null", "an unknown job reads as null");
}
