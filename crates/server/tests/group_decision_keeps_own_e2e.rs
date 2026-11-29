#![allow(clippy::unwrap_used)]
//! A group or Fix decision never changes a row the reviewer decided alone, whatever its severity
//! (PO ruling on #611). The app says how many rows kept their own decision, and an explicit action
//! applies the group decision to them too; only that action changes them, and each row's record
//! says what it replaced. Through the real HTTP routes.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::decisions::{
    effective_by_key, DecisionRecorded, DecisionState, NewDecisionReq, Scope,
};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use tower::ServiceExt;

fn row(path: &str, line: usize) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: "PLAIN-1".to_string(),
        severity: "medium".to_string(),
        snippet: format!("run({line})"),
        detail: format!("Title {line} \u{2014} The call trusts the caller here."),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    }
}

async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut req = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(b) => {
            req = req.header("content-type", "application/json");
            Body::from(b.to_string())
        }
        None => Body::empty(),
    };
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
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
async fn a_fix_decision_keeps_a_row_decided_alone_until_the_reviewer_applies_it() {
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
    let fix = entry.report.tree.as_ref().unwrap().fixes[0].node_id();
    let app = router(state.clone());
    let decisions = format!("/api/projects/{}/decisions", project.id);

    // A non-critical row decided on its own.
    let (status, _) = call(
        &app,
        "POST",
        &decisions,
        Some(decision(
            Scope::Site,
            &alone,
            DecisionState::Ignored,
            "accepted risk",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let own_id = state
        .decisions()
        .list(&project.id)
        .iter()
        .find(|d| d.key == alone)
        .unwrap()
        .id
        .clone();

    // The Fix decision covers the other row and leaves this one with its own decision.
    let (status, body) = call(
        &app,
        "POST",
        &decisions,
        Some(decision(
            Scope::Node(fix),
            "",
            DecisionState::Confirmed,
            "the group is real",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let recorded: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(recorded.decision.kept_own, vec![alone.clone()]);
    let records = state.decisions().list(&project.id);
    let effective = effective_by_key(&records);
    let kept = effective.get(alone.as_str()).unwrap();
    assert_eq!(kept.state, DecisionState::Ignored, "{kept:?}");
    assert!(kept.inherited_from.is_none());
    assert_eq!(
        effective.get(other.as_str()).unwrap().state,
        DecisionState::Confirmed
    );
    // Only the explicit action changes it, and the record says what it replaced.
    let node_id = recorded.decision.id.clone();
    let (status, body) = call(
        &app,
        "POST",
        &format!("{decisions}/{node_id}/apply-to-kept"),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let applied: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(applied.inherited_count, 1);
    assert!(applied.decision.kept_own.is_empty());
    let records = state.decisions().list(&project.id);
    let effective = effective_by_key(&records);
    let now = effective.get(alone.as_str()).unwrap();
    assert_eq!(now.state, DecisionState::Confirmed, "{now:?}");
    assert_eq!(now.inherited_from.as_deref(), Some(node_id.as_str()));
    assert_eq!(now.replaces.as_deref(), Some(own_id.as_str()), "{now:?}");
    assert!(
        records.iter().any(|d| d.id == own_id && d.is_active()),
        "the row's own record stays in the trail"
    );
}

/// A rule group decision: the tree's node head says how many rows kept their own decision, and
/// the explicit action brings the count to zero.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_tree_says_how_many_rows_kept_their_own_decision() {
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
    let alone = entry
        .report
        .findings
        .iter()
        .find(|f| f.path == "src/alone.rs")
        .unwrap()
        .site_key
        .clone();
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
    let decisions = format!("/api/projects/{}/decisions", project.id);
    call(
        &app,
        "POST",
        &decisions,
        Some(decision(
            Scope::Site,
            &alone,
            DecisionState::Ignored,
            "accepted risk",
        )),
    )
    .await;
    let (_, body) = call(
        &app,
        "POST",
        &decisions,
        Some(decision(
            Scope::Node(group.clone()),
            "",
            DecisionState::Confirmed,
            "real",
        )),
    )
    .await;
    let recorded: DecisionRecorded = serde_json::from_value(body).unwrap();
    let kept = |tree: &serde_json::Value| -> Option<u64> {
        tree["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == group.as_str())
            .and_then(|n| n["decision"]["kept_own"].as_u64())
    };
    let tree_uri = format!("/api/projects/{}/review/tree", project.id);
    let (_, tree) = call(&app, "GET", &tree_uri, None).await;
    assert_eq!(kept(&tree), Some(1));
    call(
        &app,
        "POST",
        &format!("{decisions}/{}/apply-to-kept", recorded.decision.id),
        None,
    )
    .await;
    let (_, tree) = call(&app, "GET", &tree_uri, None).await;
    assert_eq!(kept(&tree), Some(0));
}
