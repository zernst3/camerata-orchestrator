//! The routes that carry a whole review take a body far over axum's 2 MB default, up to their own
//! explicit limit, and refuse one over it with a message naming its size and the limit (#1579).

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::routing::post;
use axum::Router;
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::body_limit::{self, BodyLimit, MIB};
use crate::{router, AppState};

/// axum's own limit, the one the draft used to get.
const AXUM_DEFAULT: usize = 2 * 1024 * 1024;

fn app() -> Router {
    router(AppState::new(Arc::new(InMemoryStoryStore::new())))
}

/// Send `body` as the app's own client does: JSON with its length declared.
async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    body: Vec<u8>,
) -> (StatusCode, serde_json::Value) {
    let length = body.len();
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::CONTENT_LENGTH, length)
                .body(Body::from(body))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
        serde_json::Value::String(String::from_utf8_lossy(&bytes).into_owned())
    });
    (status, json)
}

/// One finding as the review screen saves it (made up).
fn finding(i: usize) -> serde_json::Value {
    serde_json::json!({
        "repo": "acme/portal",
        "path": format!("src/module_{:03}/file_{i:05}.ts", i % 400),
        "line": 10 + i % 900,
        "rule_id": "SEC-NO-RAW-SQL-1",
        "severity": "high",
        "snippet": format!("db.query(`select * from orders where id = ${{id{i}}}`)"),
        "detail": "A query is built from request input without parameters.",
        "status": "active",
        "kind": "defect",
        "site_key": format!("acme/portal\u{0}src/module_{:03}/file_{i:05}.ts\u{0}f{i:08x}\u{0}0", i % 400),
    })
}

/// A draft of an inspection of `n` findings: the scan, the review, each row decided and timed.
fn draft_of(n: usize) -> serde_json::Value {
    let findings: Vec<serde_json::Value> = (0..n).map(finding).collect();
    let report = serde_json::json!({
        "repos": ["acme/portal"], "files_scanned": n, "findings": findings,
        "proposed_rules": [], "gated": false
    });
    let mut last_known = serde_json::Map::new();
    let mut rows = serde_json::Map::new();
    for f in &findings {
        let key = f["site_key"].as_str().unwrap().to_string();
        last_known.insert(
            key.clone(),
            serde_json::json!({ "state": "FalsePositive", "reason": "test fixture only", "bucket": "Later" }),
        );
        rows.insert(
            key,
            serde_json::json!({ "reviewed_by": "local", "reviewed_at_ms": 1_766_000_000_000_u64, "review_decision_ms": 4200 }),
        );
    }
    serde_json::json!({
        "scan": report.clone(),
        "audit": report,
        "dispositions": {},
        "last_known": last_known,
        "viewed_repo": "acme/portal",
        "triage_view": "Unresolved",
        "order_preset": "by_file",
        "review_log": { "review_groups": {}, "review_rows": rows, "review_samples": [4200, 3900] },
    })
}

/// The Done-when of #1579: an inspection of 20,000 findings saves its draft whole and the draft
/// reads back unchanged.
#[tokio::test]
async fn a_draft_of_twenty_thousand_findings_saves_and_reads_back_whole() {
    let app = app();
    let draft = draft_of(20_000);
    let body = serde_json::to_vec(&draft).unwrap();
    assert!(
        body.len() > AXUM_DEFAULT,
        "the draft must be over axum's default to prove anything: {} bytes",
        body.len()
    );
    assert!(body.len() < body_limit::DRAFT.bytes);

    let (status, answer) = send(&app, "POST", "/api/onboard/draft?project_id=", body).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["ok"], true, "{answer}");

    let (status, read) = send(&app, "GET", "/api/onboard/draft", Vec::new()).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(read, draft, "the draft read back is the one saved");
}

/// A draft over the limit is refused with a 413 whose message names its size and the limit.
#[tokio::test]
async fn a_draft_over_its_limit_is_refused_naming_the_size_and_the_limit() {
    let app = app();
    let over = body_limit::DRAFT.bytes + 5 * MIB;
    let (status, answer) = send(
        &app,
        "POST",
        "/api/onboard/draft?project_id=",
        vec![b' '; over],
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{answer}");
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(answer["code"], "body_too_large", "{answer}");
    let message = answer["message"].as_str().unwrap_or_default();
    assert!(message.contains("101 MB"), "names the size: {message}");
    assert!(message.contains("96 MB"), "names the limit: {message}");
    assert!(message.contains("review draft"), "names what: {message}");
    // Nothing was saved.
    let (_, read) = send(&app, "GET", "/api/onboard/draft", Vec::new()).await;
    assert!(read.is_null(), "{read}");
}

/// The other routes that carry a whole review: every one takes a body over axum's default and
/// refuses one over its own limit by name.
#[tokio::test]
async fn every_route_that_carries_a_review_takes_more_than_two_mb_and_refuses_past_its_limit() {
    // An internal project, active: the ignore route's delivery gate lets it through to the body.
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state.projects.create("Own project", Vec::new()).unwrap();
    state
        .projects
        .update(&project.id, |p| p.client_engagement = false)
        .unwrap();
    assert!(state.projects.set_active(&project.id));
    let app = router(state);
    let id = project.id;
    let mut dispositions = serde_json::Map::new();
    for i in 0..20_000 {
        dispositions.insert(
            format!("acme/portal\u{0}src/file_{i:05}.ts\u{0}f{i:08x}\u{0}0"),
            serde_json::json!({
                "state": "Ignored",
                "reason": "Accepted: covered by the gateway's own check, made up for this test.",
                "bucket": "Later"
            }),
        );
    }
    let dispositions = serde_json::Value::Object(dispositions);
    let findings: Vec<serde_json::Value> = (0..8_000).map(finding).collect();
    let routes: Vec<(String, BodyLimit, serde_json::Value)> = vec![
        (
            format!("/api/projects/{id}/audit-report"),
            body_limit::DISPOSITIONS,
            serde_json::json!({ "dispositions": dispositions }),
        ),
        (
            format!("/api/projects/{id}/product-export"),
            body_limit::DISPOSITIONS,
            serde_json::json!({ "dispositions": dispositions }),
        ),
        (
            format!("/api/projects/{id}/remediation/plan"),
            body_limit::DISPOSITIONS,
            serde_json::json!({ "dispositions": dispositions }),
        ),
        (
            format!("/api/projects/{id}/remediation/create"),
            body_limit::DISPOSITIONS,
            serde_json::json!({ "dispositions": dispositions }),
        ),
        (
            format!("/api/projects/{id}/decisions"),
            body_limit::DISPOSITIONS,
            serde_json::json!({ "migrated_from_draft": true, "dispositions": dispositions }),
        ),
        (
            "/api/onboard/ignore".to_string(),
            body_limit::IGNORED_FINDINGS,
            serde_json::json!({ "repo": "acme/portal", "findings": findings, "reason": "made up" }),
        ),
    ];
    for (uri, limit, body) in routes {
        let body = serde_json::to_vec(&body).unwrap();
        assert!(body.len() > AXUM_DEFAULT, "{uri}: {} bytes", body.len());
        let (status, answer) = send(&app, "POST", &uri, body).await;
        assert_ne!(
            status,
            StatusCode::PAYLOAD_TOO_LARGE,
            "{uri} refused a body under its limit: {answer}"
        );
        assert_ne!(
            answer["refused"], "client_delivery",
            "{uri} must reach its handler: {answer}"
        );

        let (status, answer) = send(&app, "POST", &uri, vec![b' '; limit.bytes + 1]).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{uri}: {answer}");
        let message = answer["message"].as_str().unwrap_or_default();
        let limit_words = format!("{} MB", limit.bytes / MIB);
        assert!(
            message.contains(&limit_words),
            "{uri} names the limit: {message}"
        );
    }
}

/// The larger limits are each route's own: a route that carries no review keeps axum's limit, just
/// above it, while the draft takes the very same body.
#[tokio::test]
async fn another_route_keeps_the_ordinary_limit() {
    let app = app();
    let body = serde_json::to_vec(&serde_json::json!({ "pad": "x".repeat(AXUM_DEFAULT) })).unwrap();
    let (status, _) = send(&app, "POST", "/api/repo-path", body.clone()).await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let (status, answer) = send(&app, "POST", "/api/onboard/draft?project_id=", body).await;
    assert_ne!(status, StatusCode::PAYLOAD_TOO_LARGE, "{answer}");
}

/// A route under a small limit, to drive the guard without a 100 MB body.
fn tiny(limit: usize) -> Router {
    Router::new().route(
        "/echo",
        body_limit::limited(
            post(|body: String| async move { body }),
            BodyLimit {
                bytes: limit,
                what: "The test body",
                verb: "is",
                ending: body_limit::ONE_SAVE,
            },
        ),
    )
}

/// A body sent in pieces with no declared length is counted as it arrives: past the limit it is
/// refused with the same message, saying it is more than the limit.
#[tokio::test]
async fn a_body_with_no_declared_length_is_counted_as_it_arrives() {
    let chunks: Vec<Result<Vec<u8>, std::io::Error>> =
        vec![Ok(vec![b'a'; 600]), Ok(vec![b'b'; 600])];
    let resp = tiny(1_000)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/echo")
                .body(Body::from_stream(futures::stream::iter(chunks)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::PAYLOAD_TOO_LARGE);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let answer: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let message = answer["message"].as_str().unwrap();
    assert!(
        message.contains("The test body is over the limit of 1,000 bytes for one save"),
        "{message}"
    );
}

/// Under the limit, a body with no declared length reaches the handler whole.
#[tokio::test]
async fn a_body_under_the_limit_reaches_the_handler_whole() {
    let chunks: Vec<Result<Vec<u8>, std::io::Error>> =
        vec![Ok(b"hello ".to_vec()), Ok(b"world".to_vec())];
    let resp = tiny(1_000)
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/echo")
                .body(Body::from_stream(futures::stream::iter(chunks)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&bytes[..], b"hello world");
}

/// The limits are the arithmetic in `body_limit`: the largest supported inspection's body fits,
/// with the stated headroom.
#[test]
fn each_limit_holds_the_largest_supported_inspection() {
    use body_limit::{
        DECISION_BYTES, FINDING_BYTES, LARGEST_INSPECTION_FINDINGS, REVIEW_ROW_BYTES,
    };
    let n = LARGEST_INSPECTION_FINDINGS;
    assert!(n >= 20_000);
    let draft = n * (2 * FINDING_BYTES + DECISION_BYTES + REVIEW_ROW_BYTES) + MIB;
    assert!(draft <= body_limit::DRAFT.bytes, "{draft}");
    let decisions = n * DECISION_BYTES + MIB;
    assert!(decisions <= body_limit::DISPOSITIONS.bytes, "{decisions}");
    let ignored = n * FINDING_BYTES + MIB;
    assert!(ignored <= body_limit::IGNORED_FINDINGS.bytes, "{ignored}");
}

/// The per-finding budget holds a heavy finding as the server writes it, every field present.
#[test]
fn a_heavy_finding_fits_its_budget() {
    let mut f: crate::onboard::Finding = serde_json::from_value(serde_json::json!({
        "repo": "acme-holdings/customer-portal-monorepo",
        "path": "packages/billing/src/server/handlers/invoices/reconcile_payments_handler.ts",
        "line": 1234,
        "rule_id": "SEC-AUTHZ-TENANT-SCOPE-1",
        "severity": "critical",
        "snippet": "x".repeat(200),
        "detail": "d".repeat(600),
    }))
    .unwrap();
    f.fix_specific = Some("f".repeat(500));
    f.calibration_rationale = Some("c".repeat(150));
    f.also_matches = vec!["ARCH-LAYERING-1".into(), "SEC-INPUT-VALIDATION-2".into()];
    let bytes = serde_json::to_vec(&f).unwrap().len();
    assert!(
        bytes <= body_limit::FINDING_BYTES,
        "{bytes} bytes for one heavy finding"
    );
}

/// A draft the server took but could not write to its file is refused with the reason, so the
/// screen does not say it was saved: it would be gone after the app is closed. The next save that
/// reaches the file is a saved one again.
#[tokio::test]
async fn a_draft_that_does_not_reach_the_disk_is_not_answered_as_saved() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("data");
    std::fs::create_dir_all(&folder).unwrap();
    let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/api".to_string()])
        .unwrap();
    assert!(state.projects.set_active(&project.id));
    state.draft = crate::draft::DraftStore::at(
        folder.join("onboarding-draft.json"),
        std::slice::from_ref(&project.id),
    );
    let app = router(state);
    let save = format!("/api/onboard/draft?project_id={}", project.id);
    let draft = || br#"{"scan":null}"#.to_vec();

    // The folder is gone, as with a disk that was taken out.
    std::fs::remove_dir_all(&folder).unwrap();
    let (status, body) = send(&app, "POST", &save, draft()).await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(body["ok"], false, "{body}");
    assert_eq!(body["code"], "draft_not_written", "{body}");
    let said = body["message"].as_str().unwrap();
    assert!(
        said.contains("could not be written to disk") && said.contains("lost when Camerata closes"),
        "{said}"
    );

    std::fs::create_dir_all(&folder).unwrap();
    let (status, body) = send(&app, "POST", &save, draft()).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ok"], true, "{body}");
}

/// A refusal reads as a sentence whatever the body is called: one draft "is" too large, the
/// decisions "are", and a route that saves nothing does not say that something was not saved.
#[test]
fn a_refusal_agrees_with_what_was_sent() {
    let said = |limit: BodyLimit| body_limit::refusal_message(limit, Some(200 * MIB as u64));
    assert_eq!(
        said(body_limit::DRAFT),
        "The review draft is 200 MB, over the limit of 96 MB for one save. It was not saved."
    );
    assert_eq!(
        said(body_limit::DISPOSITIONS),
        "The review decisions are 200 MB, over the limit of 16 MB for one request. Nothing was \
         changed."
    );
    assert_eq!(
        said(body_limit::IGNORED_FINDINGS),
        "The findings to ignore are 200 MB, over the limit of 48 MB for one request. Nothing was \
         changed."
    );
}
