//! #1556: a project with a finished saved inspection and NO onboarding draft opens on that
//! inspection. `GET /api/onboard/draft` answers the latest inspection as the draft (its report as
//! both the scan and the review, and `from_inspection` naming it), so
//! the Inspection screen shows its Findings and the Review button with no further step. Before the
//! fix it answered `null` and the project opened on the empty setup screen.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tempfile::TempDir;
use tower::ServiceExt;

use crate::onboard::{AuditedRef, Finding, ScanReport};
use crate::AppState;

const REPO: &str = "acme/app";

/// A finished inspection of [`REPO`] with `findings` rows, finished at `at`.
fn finished(at: &str, findings: usize) -> ScanReport {
    let mut r = ScanReport::gated(&[REPO.to_string()]);
    r.gated = false;
    r.message = None;
    r.run_id = Some(format!("run-{at}"));
    r.provenance.audited_refs = vec![AuditedRef {
        repo: REPO.to_string(),
        sha: Some("abc".to_string()),
        branch: Some("main".to_string()),
        ..AuditedRef::default()
    }];
    r.provenance.started_at = at.to_string();
    r.provenance.finished_at = at.to_string();
    r.findings = (0..findings)
        .map(|i| Finding {
            repo: REPO.to_string(),
            path: "src/a.rs".to_string(),
            line: i + 1,
            rule_id: "SEC-1".to_string(),
            snippet: format!("row {i}"),
            ..Finding::default()
        })
        .collect();
    r
}

/// A state over a fresh folder with one project, active, holding the inspections `runs`
/// (oldest first). Returns the state, the project id and the folder (kept alive by the caller).
fn project_with(runs: &[ScanReport]) -> (AppState, String, TempDir) {
    let dir = TempDir::new().unwrap();
    let state = AppState::from_data_dir(dir.path());
    let project = state.projects.create("P", vec![REPO.to_string()]).unwrap();
    assert!(state.projects.set_active(&project.id));
    for run in runs {
        state.set_last_scan(project.id.clone(), run.clone());
    }
    (state, project.id, dir)
}

/// `GET /api/onboard/draft` against a fresh router over `state`.
async fn read_draft(state: &AppState) -> serde_json::Value {
    let resp = crate::router(state.clone())
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/onboard/draft")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn a_finished_inspection_with_no_draft_is_the_draft_the_project_opens_on() {
    let (state, pid, _dir) = project_with(&[finished("2026-12-01T10:00:00Z", 3)]);
    assert!(state.draft.load(&pid).is_none(), "no draft to begin with");

    let draft = read_draft(&state).await;
    let entry = state.inspections.latest(&pid).unwrap();
    assert_eq!(draft["from_inspection"], entry.id.as_str());
    assert_eq!(draft["audit"]["findings"].as_array().map(Vec::len), Some(3));
    assert_eq!(draft["audit"]["run_id"], "run-2026-12-01T10:00:00Z");
    assert_eq!(draft["audit_adopted"], true);
    // The scan the screen shows is the same report, with the rule library's proposal as its
    // rules (#1602).
    let mut scan = draft["scan"].clone();
    scan["proposed_rules"] = draft["audit"]["proposed_rules"].clone();
    assert_eq!(scan, draft["audit"]);
    assert_eq!(draft["scan"]["repos"], serde_json::json!([REPO]));
    // Reading it stores nothing: the screen saves it as its own.
    assert!(state.draft.load(&pid).is_none());
}

#[tokio::test]
async fn several_inspections_open_on_the_latest() {
    let (state, pid, _dir) = project_with(&[
        finished("2026-12-01T10:00:00Z", 1),
        finished("2026-12-02T10:00:00Z", 2),
    ]);
    let draft = read_draft(&state).await;
    assert_eq!(state.inspections.list(&pid).len(), 2);
    let latest = state.inspections.latest(&pid).unwrap();
    assert_eq!(draft["from_inspection"], latest.id.as_str());
    assert_eq!(draft["audit"]["run_id"], "run-2026-12-02T10:00:00Z");
    assert_eq!(draft["audit"]["findings"].as_array().map(Vec::len), Some(2));
}

#[tokio::test]
async fn a_project_with_no_inspection_still_has_no_draft() {
    let (state, _pid, _dir) = project_with(&[]);
    assert!(read_draft(&state).await.is_null());
}

#[tokio::test]
async fn another_projects_inspection_is_never_opened() {
    let (state, _pid, _dir) = project_with(&[finished("2026-12-01T10:00:00Z", 1)]);
    let other = state
        .projects
        .create("Q", vec!["acme/other".into()])
        .unwrap();
    assert!(state.projects.set_active(&other.id));
    assert!(read_draft(&state).await.is_null());
}

#[tokio::test]
async fn a_draft_the_project_has_is_answered_as_it_is() {
    let (state, pid, _dir) = project_with(&[finished("2026-12-01T10:00:00Z", 1)]);
    let mine = serde_json::json!({ "scan": { "repos": ["acme/elsewhere"] }, "audit": null });
    state.draft.save(&pid, mine.clone());
    assert_eq!(read_draft(&state).await, mine);
}

#[tokio::test]
async fn start_over_after_the_inspection_is_not_undone() {
    let (state, pid, _dir) = project_with(&[finished("2026-12-01T10:00:00Z", 1)]);
    state.draft.clear_at(&pid, "2026-12-01T11:00:00Z");
    assert!(read_draft(&state).await.is_null());
    // A discard before the inspection finished does not hide it.
    state.draft.clear_at(&pid, "2026-12-01T09:00:00Z");
    assert!(read_draft(&state).await["from_inspection"].is_string());
}

#[tokio::test]
async fn nothing_is_opened_while_a_run_of_the_project_is_in_flight() {
    let (state, pid, _dir) = project_with(&[finished("2026-12-01T10:00:00Z", 1)]);
    let running = state.jobs.create("rerun", Some(pid.clone()));
    assert!(read_draft(&state).await.is_null());
    state.jobs.fail(&running, "stopped by the test");
    assert!(read_draft(&state).await["from_inspection"].is_string());
}
