//! The export route says where it is while it runs, to whoever asks (#1715).

use axum::body::Body;
use axum::http::{Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::review_view::saved_inspection_tests::saved::Saved;

const PROGRESS: &str = "product-export/progress";

/// An inspection with rows nobody has decided: the gate reads the whole package and refuses it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_running_export_answers_how_far_it_is_and_then_says_why_it_was_refused() {
    let saved = Saved::in_memory(400);
    let named = json!({ "client_name": "Example Client Ltd" });
    saved.send("client-name", named).await;
    assert_eq!(saved.read(PROGRESS).await, Value::Null, "none runs yet");

    let request = Request::builder()
        .method("POST")
        .uri(format!("/api/projects/{}/product-export", saved.project_id))
        .header("content-type", "application/json")
        .body(Body::from("{}"))
        .expect("a request");
    let export = tokio::spawn(saved.app.clone().oneshot(request));
    let mut seen: Vec<Value> = Vec::new();
    while !export.is_finished() {
        let now = saved.read(PROGRESS).await;
        if !now.is_null() && seen.last() != Some(&now) {
            seen.push(now);
        }
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
    let reply = export.await.expect("it ran").expect("a reply");
    let status = reply.status();
    let body = axum::body::to_bytes(reply.into_body(), usize::MAX).await;
    let body: Value = serde_json::from_slice(&body.expect("a body")).expect("JSON");
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert!(body["message"].as_str().is_some_and(|m| !m.is_empty()));

    let was_at = |step: &str| seen.iter().any(|at| at["step"] == step);
    assert!(was_at("writing_files"), "{seen:?}");
    let counted: Vec<(u64, u64)> = seen
        .iter()
        .filter(|at| at["step"] == "checking_package")
        .filter_map(|at| Some((at["done"].as_u64()?, at["of"].as_u64()?)))
        .collect();
    assert!(counted.len() > 1, "the count moves: {seen:?}");
    assert!(counted.iter().all(|(done, of)| done <= of && *of > 10));
    assert!(counted.is_sorted(), "it never goes back: {counted:?}");
    assert_eq!(saved.read(PROGRESS).await, Value::Null, "it is over");
}
