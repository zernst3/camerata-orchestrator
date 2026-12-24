//! #1189: the project's inspections survive a new Propose rules, and the list shows them.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_test_env::EnvGuard;
use http_body_util::BodyExt;
use tower::ServiceExt;

use crate::client_source::test_support::{fixture, report_at, Fx, REPO};
use crate::onboard::Finding;

mod as_of;
mod export;
mod list;
mod rows;

/// One HTTP round trip against a fresh router over `state`.
pub(super) async fn call(
    state: &crate::AppState,
    method: &str,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method(method)
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

/// A finding rated `severity` at `line` of `src/app.rs`.
pub(super) fn finding(line: usize, severity: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: "src/app.rs".to_string(),
        line,
        rule_id: "SEC-1".to_string(),
        severity: severity.to_string(),
        snippet: format!("let row{line} = query(input);"),
        ..Finding::default()
    }
}

/// Record a finished inspection of `REPO` that started at `started` and has `severities` rows,
/// the way the app's own scan records one (`set_last_scan`).
pub(super) fn inspect(fx: &Fx, started: &str, severities: &[&str]) {
    let mut report = report_at(REPO, "1111111111111111111111111111111111111111");
    report.provenance.started_at = started.to_string();
    report.provenance.finished_at = started.to_string();
    report.findings = severities
        .iter()
        .enumerate()
        .map(|(i, s)| finding(i + 1, s))
        .collect();
    fx.state.set_last_scan(fx.project_id.clone(), report);
}

pub(super) fn ids(fx: &Fx) -> Vec<String> {
    fx.state
        .inspections
        .list(&fx.project_id)
        .into_iter()
        .map(|e| e.id)
        .collect()
}

/// The sandbox a scan reads under: the CLI's state folder inside the fixture, and no download.
fn sandbox(fx: &Fx) -> Vec<EnvGuard> {
    vec![
        EnvGuard::set("CAMERATA_STATE_DIR", fx.root.join("cli-state")),
        EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        EnvGuard::set(crate::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
    ]
}

/// A new Propose rules (the floor scan the "Propose rules" button starts) and the draft it clears
/// must leave the project's current inspection as it was: the one every export and the review read.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_new_propose_rules_leaves_the_current_inspection_in_place() {
    let fx = fixture();
    let _env = sandbox(&fx);
    fx.state.projects.set_active(&fx.project_id);
    inspect(&fx, "2026-12-01T10:00:00Z", &["high", "low"]);
    inspect(&fx, "2026-12-02T10:00:00Z", &["critical", "high", "medium"]);
    let saved = ids(&fx);
    assert_eq!(saved.len(), 2);
    let before = fx.state.get_last_scan(&fx.project_id).expect("a scan");
    assert_eq!(before.findings.len(), 3);

    let (status, _) = call(
        &fx.state,
        "POST",
        "/api/onboard/scan",
        serde_json::json!({ "repos": [REPO] }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &fx.state,
        "POST",
        "/api/onboard/draft/clear",
        serde_json::json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    assert_eq!(ids(&fx), saved, "no saved inspection was removed");
    let after = fx.state.get_last_scan(&fx.project_id).expect("a scan");
    assert_eq!(
        after.findings.len(),
        3,
        "the project's current inspection is still the one that ran, not the proposal's floor scan"
    );
    assert!(
        !after.provenance.audited_refs.is_empty(),
        "the current scan is the inspection, not the proposal"
    );
}

/// The list the Saved inspections screen reads: every inspection of the project, newest first,
/// before and after a new Propose rules.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_list_holds_every_inspection_before_and_after_a_new_propose_rules() {
    let fx = fixture();
    let _env = sandbox(&fx);
    fx.state.projects.set_active(&fx.project_id);
    inspect(&fx, "2026-12-01T10:00:00Z", &["high", "low"]);
    inspect(&fx, "2026-12-02T10:00:00Z", &["critical", "high", "medium"]);
    let uri = format!("/api/projects/{}/inspection-history", fx.project_id);

    let (status, before) = call(&fx.state, "GET", &uri, serde_json::json!(null)).await;
    assert_eq!(status, StatusCode::OK, "{before}");
    assert_eq!(before["total"], 2, "{before}");

    call(
        &fx.state,
        "POST",
        "/api/onboard/scan",
        serde_json::json!({ "repos": [REPO] }),
    )
    .await;
    call(
        &fx.state,
        "POST",
        "/api/onboard/draft/clear",
        serde_json::json!({}),
    )
    .await;

    let (_, after) = call(&fx.state, "GET", &uri, serde_json::json!(null)).await;
    assert_eq!(after, before, "a new Propose rules changed the list");
}
