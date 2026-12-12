#![allow(clippy::unwrap_used)]
//! #762: `GET /api/projects/:id/review/framework-references`, through the real router.
//!
//! The Queue, its full detail modal and the Rule Hub read the scan's own rows, and take their
//! framework references from this route. These tests hold the route to three things:
//!
//! - its `run_id` is the run id of the inspection's report, the value the Queue holds as
//!   `ScanReportView::run_id` (the scan job and the saved draft send that report as it is), so the
//!   Queue's comparison of the two never silently drops the references;
//! - its references come from the rule snapshot of the inspection served, and an earlier
//!   inspection opened by `inspection=` answers with its own snapshot, never the current library;
//! - rules that cannot be used (no snapshot kept, or a snapshot holding no rules) are answered
//!   with the problem in plain words, never an empty answer that reads as "nothing mapped".
//!
//! No model call, no network, no spawned program.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::review_view::SnapshotFrameworkReferences;
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use tower::ServiceExt;

const MAPPED: &str = "LIB-MAPPED-1";
const PLAIN: &str = "LIB-PLAIN-1";

fn mapping(reference: &str, title: &str) -> camerata_rules::FrameworkRef {
    camerata_rules::FrameworkRef {
        framework: "eu-ai-act".to_string(),
        reference: reference.to_string(),
        title: title.to_string(),
        url: "https://eur-lex.europa.eu/eli/reg/2024/1689/oj".to_string(),
        relation: "relates to".to_string(),
        confirmed: "2026-12-01".to_string(),
    }
}

/// A rule snapshot in which `MAPPED` maps to the EU AI Act item `reference`, and `PLAIN` maps to
/// nothing.
fn snapshot(reference: &str) -> camerata_rules::RuleSet {
    let mut mapped = camerata_rules::bare_rule(MAPPED, "universal");
    mapped.frameworks = vec![mapping(reference, "An item of the act")];
    let mut set = camerata_rules::RuleSet::default();
    set.push(mapped);
    set.push(camerata_rules::bare_rule(PLAIN, "universal"));
    set
}

fn row(path: &str, line: usize, rule: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: format!("run({line})"),
        detail: format!("Title {line}: the call trusts the caller here."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

/// What the Queue holds as its scan report's run id: the report serialized as the scan job and
/// the saved draft send it, read back for its `run_id` field.
fn queue_run_id(report: &ScanReport) -> Option<String> {
    let sent = serde_json::to_value(report).unwrap();
    sent["run_id"].as_str().map(str::to_string)
}

/// Append an inspection of run `run_id` (a mapped row and a plain row), kept with `rules` when
/// given. Returns the stored entry.
fn inspect(
    state: &AppState,
    project: &str,
    run_id: Option<&str>,
    rules: Option<&camerata_rules::RuleSet>,
    started_at: &str,
) -> InspectionEntry {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.run_id = run_id.map(str::to_string);
    report.findings = vec![row("src/a.rs", 1, MAPPED), row("src/b.rs", 2, PLAIN)];
    report.provenance.started_at = started_at.to_string();
    report.provenance.finished_at = started_at.to_string();
    let entry = state
        .inspections()
        .append(InspectionEntry::from_report(
            project,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    if let Some(rules) = rules {
        assert!(state
            .inspections()
            .attach_rule_snapshot(project, rules)
            .unwrap());
    }
    entry
}

fn key_of(entry: &InspectionEntry, rule: &str) -> String {
    entry
        .report
        .findings
        .iter()
        .find(|f| f.rule_id == rule)
        .unwrap()
        .site_key
        .clone()
}

async fn get(app: &axum::Router, uri: &str) -> SnapshotFrameworkReferences {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    assert_eq!(
        status,
        StatusCode::OK,
        "{uri}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes)
        .unwrap_or_else(|e| panic!("{uri}: {e}: {}", String::from_utf8_lossy(&bytes)))
}

fn route(project: &str) -> String {
    format!("/api/projects/{project}/review/framework-references")
}

fn references_of(view: &SnapshotFrameworkReferences, rule: &str) -> Vec<String> {
    view.rules
        .get(rule)
        .map(|refs| refs.iter().map(|r| r.reference.clone()).collect())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_route_answers_for_the_run_the_queue_holds_from_the_snapshot_it_ran_with() {
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    let earlier = inspect(
        &state,
        &project,
        Some("run-earlier"),
        Some(&snapshot("Article 9")),
        "2026-12-01T10:00:00Z",
    );
    let latest = inspect(
        &state,
        &project,
        Some("run-latest"),
        Some(&snapshot("Article 50")),
        "2026-12-02T10:00:00Z",
    );
    let app = router(state.clone());

    // The served inspection: the latest, with the run id the Queue compares with.
    let view = get(&app, &route(&project)).await;
    assert_eq!(
        Some(view.run_id.clone()),
        queue_run_id(&latest.report),
        "the run id the route answers with is the one the Queue holds"
    );
    assert_eq!(view.run_id, "run-latest");
    assert_eq!(view.problem, None, "{view:?}");
    assert_eq!(references_of(&view, MAPPED), ["Article 50"], "{view:?}");
    assert!(!view.rules.contains_key(PLAIN), "{view:?}");
    assert_eq!(
        view.sites.get(&key_of(&latest, MAPPED)).map(String::as_str),
        Some(MAPPED),
        "{view:?}"
    );
    assert!(
        !view.sites.contains_key(&key_of(&latest, PLAIN)),
        "{view:?}"
    );
    assert_eq!(view.note, camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER);

    // An earlier inspection opened by its id answers with its own run and its own snapshot.
    let before = get(
        &app,
        &format!("{}?inspection={}", route(&project), earlier.id),
    )
    .await;
    assert_eq!(
        Some(before.run_id.clone()),
        queue_run_id(&earlier.report),
        "{before:?}"
    );
    assert_eq!(references_of(&before, MAPPED), ["Article 9"], "{before:?}");
    assert_eq!(before.problem, None, "{before:?}");
}

#[tokio::test]
async fn an_inspection_without_its_rules_answers_with_the_problem_not_an_empty_view() {
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    // No run id and no kept snapshot: the rules it ran with cannot be found.
    inspect(&state, &project, None, None, "2026-12-01T10:00:00Z");
    let app = router(state.clone());
    let view = get(&app, &route(&project)).await;
    let problem = view
        .problem
        .clone()
        .unwrap_or_else(|| panic!("the problem is named: {view:?}"));
    assert!(
        problem.contains("The rules this inspection ran with could not be read"),
        "{problem}"
    );
    assert!(view.rules.is_empty() && view.sites.is_empty(), "{view:?}");
    assert!(
        camerata_server::framework_refs::app_text_problems(&problem).is_empty(),
        "{problem}"
    );
}

#[tokio::test]
async fn a_snapshot_holding_no_rules_answers_with_the_problem() {
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap()
        .id;
    inspect(
        &state,
        &project,
        Some("run-empty"),
        Some(&camerata_rules::RuleSet::default()),
        "2026-12-01T10:00:00Z",
    );
    let app = router(state.clone());
    let view = get(&app, &route(&project)).await;
    let problem = view
        .problem
        .clone()
        .unwrap_or_else(|| panic!("the problem is named: {view:?}"));
    assert!(problem.contains("hold no rules"), "{problem}");
    assert!(view.rules.is_empty() && view.sites.is_empty(), "{view:?}");
}
