#![allow(clippy::unwrap_used)]
//! A decision on a rule group never overwrites a row the reviewer decided alone, including a row
//! that is critical only at export (#611, #615). Through the real HTTP route and a real on-disk
//! corpus whose rule raises a medium row to critical: the route loads the same corpus the review
//! screens and the release gate read, so the route and the gate agree on which rows need a
//! decision of their own.
//!
//! Its own test binary because it points `CAMERATA_CORPUS_PATH` at a temp corpus.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::decisions::{effective_by_key, DecisionState, NewDecisionReq, Scope};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use tower::ServiceExt;

const RULE: &str = "EXPORT-RAISED-1";

fn row(path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: RULE.to_string(),
        severity: "medium".to_string(),
        snippet: format!("run({line})"),
        detail: format!("Title {line} \u{2014} The call trusts the caller here."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

async fn post(app: &axum::Router, uri: &str, body: serde_json::Value) -> StatusCode {
    app.clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

fn decision(scope: Scope, key: &str, state: DecisionState, reason: &str) -> serde_json::Value {
    serde_json::to_value(NewDecisionReq {
        scope,
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        decided_by: "zach".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    })
    .unwrap()
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_leaves_a_row_decided_alone_that_is_critical_only_at_export() {
    // A rule that raises every row to critical when the package is built.
    let corpus = tempfile::tempdir().unwrap();
    std::fs::write(
        corpus.path().join("export-raised-1.toml"),
        format!(
            "id = \"{RULE}\"\ntitle = \"T\"\ndomain = \"universal\"\nenforcement = \"prose\"\n\
             directive = \"Do it.\"\nmin_severity = \"critical\"\n"
        ),
    )
    .unwrap();
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", corpus.path());

    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap();
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![row("src/alone.rs", 1), row("src/other.rs", 2)];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    let entry = state
        .inspections()
        .append(InspectionEntry::from_report(
            &project.id,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    let key_of = |path: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    let (alone, other) = (key_of("src/alone.rs"), key_of("src/other.rs"));
    let group = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .find(|n| n.level == camerata_server::review_tree::NodeLevel::Subgroup)
        .unwrap()
        .id
        .clone();
    let app = router(state.clone());
    let uri = format!("/api/projects/{}/decisions", project.id);

    // The reviewer decides one row alone.
    let status = post(
        &app,
        &uri,
        decision(Scope::Site, &alone, DecisionState::Ignored, "accepted risk"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // Then decides the whole rule group.
    let status = post(
        &app,
        &uri,
        decision(
            Scope::Node(group),
            "",
            DecisionState::Confirmed,
            "the pattern is real",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let records = state.decisions().list(&project.id);
    let effective = effective_by_key(&records);
    let own = effective.get(alone.as_str()).unwrap();
    assert_eq!(own.state, DecisionState::Ignored, "{own:?}");
    assert!(own.inherited_from.is_none(), "{own:?}");
    let covered = effective.get(other.as_str()).unwrap();
    assert_eq!(covered.state, DecisionState::Confirmed, "{covered:?}");
}
