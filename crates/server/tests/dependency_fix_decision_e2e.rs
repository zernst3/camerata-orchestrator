#![allow(clippy::unwrap_used)]
//! A decision on a dependency Fix lands on the rows of that upgrade after the regroup, and only
//! on them (#610 with #611). Through the real HTTP route: the advisories are regrouped by
//! `settle_dependency_upgrades` as a scan does, so the Fix id is the one the regroup makes.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::decisions::{
    effective_by_key, DecisionState, NewDecisionReq, Scope, SeenMember,
};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use tower::ServiceExt;

#[path = "common/seen_members.rs"]
mod seen_members;

/// The bundled rule library, kept as the rules the project's current inspection ran with: the
/// decision routes and the release gate read an inspection's own rules (#560).
fn keep_bundled_rules(state: &AppState, project: &str) {
    static RULES: std::sync::OnceLock<camerata_rules::RuleSet> = std::sync::OnceLock::new();
    let rules = RULES.get_or_init(|| {
        std::thread::spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap()
                .block_on(camerata_rules::load_corpus_lenient(
                    &camerata_rules::corpus_path(),
                ))
                .0
        })
        .join()
        .unwrap()
    });
    assert!(state
        .inspections()
        .attach_rule_snapshot(project, rules)
        .unwrap());
}

fn advisory(coord: &str, id: &str) -> Finding {
    let mut f = Finding {
        repo: "acme/app".to_string(),
        path: "package-lock.json".to_string(),
        line: 0,
        rule_id: "DEP-AUDIT-1".to_string(),
        severity: "critical".to_string(),
        snippet: coord.to_string(),
        detail: format!("{id} affects {coord}"),
        status: "active".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        located: true,
        ..Finding::default()
    };
    f.captures.insert("advisory".to_string(), id.to_string());
    f.captures
        .insert("osv_fixed_version".to_string(), "9.9.9".to_string());
    f
}

async fn post(app: &axum::Router, uri: &str, body: serde_json::Value) -> StatusCode {
    let body = seen_members::with_seen_members(app, uri, body).await;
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

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_decision_on_a_dependency_fix_covers_its_advisories_and_no_other_upgrade() {
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap();
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![
        advisory("qs@6.0.1", "GHSA-1"),
        advisory("qs@6.0.1", "GHSA-2"),
        advisory("lodash@4.17.0", "GHSA-3"),
    ];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    camerata_server::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let entry = InspectionEntry::from_report(&project.id, report, InspectionKind::Full);
    let key_of = |snippet: &str, advisory: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| {
                f.snippet == snippet
                    && f.captures.get("advisory").map(String::as_str) == Some(advisory)
            })
            .unwrap()
            .site_key
            .clone()
    };
    let (qs1, qs2, lodash) = (
        key_of("qs@6.0.1", "GHSA-1"),
        key_of("qs@6.0.1", "GHSA-2"),
        key_of("lodash@4.17.0", "GHSA-3"),
    );
    let tree = entry.report.tree.as_ref().unwrap();
    let qs_sub = entry
        .report
        .findings
        .iter()
        .find(|f| f.site_key == qs1)
        .unwrap()
        .group_path[2]
        .clone();
    let fix = tree
        .fixes
        .iter()
        .find(|f| f.members.contains(&qs_sub))
        .expect("the qs upgrade is a Fix");
    assert_eq!(fix.members.len(), 1, "one upgrade, one Fix");
    let fix_node = fix.node_id();
    // A Fix is not one of the tree's own nodes (no page of sites): the list is the tree's. Both
    // advisories are critical and undecided, so the screen reads them as held.
    let seen: Vec<SeenMember> = tree
        .batch_members(&fix_node)
        .into_iter()
        .map(|key| SeenMember { key, held: true })
        .collect();
    state.inspections().append(entry).unwrap();
    keep_bundled_rules(&state, &project.id);
    let app = router(state.clone());
    let status = post(
        &app,
        &format!("/api/projects/{}/decisions", project.id),
        serde_json::to_value(NewDecisionReq {
            seen_members: Some(seen),
            replaces: None,
            ruling_scope: None,
            scope: Scope::Node(fix_node),
            key: String::new(),
            state: DecisionState::Confirmed,
            reason: "upgrade qs".to_string(),
            decided_by: "zach".to_string(),
            needed_me: None,
            sample_verdict: None,
            except: Vec::new(),
            run_id: String::new(),
            decided_at: String::new(),
        })
        .unwrap(),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let records = state.decisions().list(&project.id);
    let effective = effective_by_key(&records);
    assert!(
        effective.contains_key(qs1.as_str()),
        "the first qs advisory is decided"
    );
    assert!(
        effective.contains_key(qs2.as_str()),
        "the second qs advisory is decided"
    );
    assert!(
        !effective.contains_key(lodash.as_str()),
        "another upgrade's advisory is not decided by this Fix"
    );
}
