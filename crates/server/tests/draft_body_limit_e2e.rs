#![allow(clippy::unwrap_used)]
//! #1137: the saved-inspection draft route takes a very large draft and refuses one above its
//! limit with a plain sentence that names the size, never a bare framework error. Only this route
//! has the raised limit.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_server::{router, AppState, ONBOARD_DRAFT_BODY_LIMIT_BYTES};
use http_body_util::BodyExt;
use tower::ServiceExt;

async fn post(uri: &str, body: Vec<u8>) -> (StatusCode, String) {
    let app = router(AppState::seeded());
    let resp = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .header("content-length", body.len().to_string())
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// A JSON document of exactly `len` bytes.
fn json_of(len: usize) -> Vec<u8> {
    let head = br#"{"pad":""#;
    let tail = br#""}"#;
    let mut v = Vec::with_capacity(len);
    v.extend_from_slice(head);
    v.resize(len - tail.len(), b'x');
    v.extend_from_slice(tail);
    v
}

#[tokio::test]
async fn a_draft_just_over_the_limit_is_refused_with_a_sentence_that_names_its_size() {
    let (status, text) = post(
        "/api/onboard/draft",
        json_of(ONBOARD_DRAFT_BODY_LIMIT_BYTES + 1),
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{text}");
    assert!(text.contains("\"ok\":false"), "{text}");
    assert!(text.contains("64.0 MB"), "names the limit: {text}");
    assert!(text.contains("is too large"), "{text}");
}

#[tokio::test]
async fn a_draft_at_the_limit_is_kept() {
    let (status, text) = post(
        "/api/onboard/draft",
        json_of(ONBOARD_DRAFT_BODY_LIMIT_BYTES),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{text}");
    assert!(text.contains("\"ok\":true"), "{text}");
}

#[tokio::test]
async fn another_route_keeps_the_ordinary_limit() {
    let (status, _) = post("/api/repo-path", json_of(3 * 1024 * 1024)).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
}
