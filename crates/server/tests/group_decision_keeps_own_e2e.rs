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
    let body = match body {
        Some(b) if method == "POST" => Some(seen_members::with_seen_members(app, uri, b).await),
        other => other,
    };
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
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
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

/// The apply as the app sends it: with the kept rows of the offer and the decision each showed.
fn as_offered(recorded: &DecisionRecorded) -> Option<serde_json::Value> {
    Some(serde_json::json!({ "seen": recorded.kept }))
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
    keep_bundled_rules(&state, &project.id);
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
        Some(
            seen_members::with_list(
                &app,
                &project.id,
                decision(
                    Scope::Node(fix.clone()),
                    "",
                    DecisionState::Confirmed,
                    "the group is real",
                ),
                entry.report.tree.as_ref().unwrap().batch_members(&fix),
            )
            .await,
        ),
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
        as_offered(&recorded),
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
    keep_bundled_rules(&state, &project.id);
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
        as_offered(&recorded),
    )
    .await;
    let (_, tree) = call(&app, "GET", &tree_uri, None).await;
    assert_eq!(kept(&tree), Some(0));
}

// ── apply-to-kept applies only to rows it may change (round 2 review) ───────────────────────────

struct World {
    state: AppState,
    app: axum::Router,
    project: String,
    alone: String,
    other: String,
    entry: InspectionEntry,
}

impl World {
    fn new(rows: Vec<Finding>, alone_path: &str, other_path: &str) -> Self {
        let state = AppState::seeded();
        let project = state
            .projects()
            .create("P", vec!["acme/app".to_string()])
            .unwrap();
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        report.findings = rows;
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
        keep_bundled_rules(&state, &project.id);
        let key = |path: &str| {
            entry
                .report
                .findings
                .iter()
                .find(|f| f.path == path)
                .unwrap()
                .site_key
                .clone()
        };
        let (alone, other) = (key(alone_path), key(other_path));
        let app = router(state.clone());
        World {
            state,
            app,
            project: project.id,
            alone,
            other,
            entry,
        }
    }

    fn two_rows() -> Self {
        Self::new(
            vec![row("src/alone.rs", 1), row("src/other.rs", 2)],
            "src/alone.rs",
            "src/other.rs",
        )
    }

    fn uri(&self) -> String {
        format!("/api/projects/{}/decisions", self.project)
    }

    async fn decide_alone(&self, state: DecisionState) {
        let (status, body) = call(
            &self.app,
            "POST",
            &self.uri(),
            Some(decision(Scope::Site, &self.alone, state, "my call")),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    async fn decide_node(&self, node: String) -> DecisionRecorded {
        let (status, body) = call(
            &self.app,
            "POST",
            &self.uri(),
            Some(
                seen_members::with_list(
                    &self.app,
                    &self.project,
                    decision(
                        Scope::Node(node.clone()),
                        "",
                        DecisionState::Confirmed,
                        "the group",
                    ),
                    self.entry
                        .report
                        .tree
                        .as_ref()
                        .unwrap()
                        .batch_members(&node),
                )
                .await,
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        serde_json::from_value(body).unwrap()
    }

    async fn apply(&self, recorded: &DecisionRecorded) -> (StatusCode, serde_json::Value) {
        let id = &recorded.decision.id;
        call(
            &self.app,
            "POST",
            &format!("{}/{id}/apply-to-kept", self.uri()),
            as_offered(recorded),
        )
        .await
    }

    fn effective_state(&self, key: &str) -> Option<DecisionState> {
        let records = self.state.decisions().list(&self.project);
        effective_by_key(&records).get(key).map(|d| d.state.clone())
    }

    fn fix(&self) -> String {
        self.entry.report.tree.as_ref().unwrap().fixes[0].node_id()
    }

    fn group(&self) -> String {
        self.entry
            .report
            .tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.level == camerata_server::review_tree::NodeLevel::Subgroup)
            .unwrap()
            .id
            .clone()
    }
}

/// The path segment for a site key in the Engine Check route.
fn path_key(key: &str) -> String {
    key.bytes().map(|b| format!("%{b:02X}")).collect()
}

/// The reviewer merges a kept row after the group decision: the merge stands, and an apply that
/// offered the row as it was before is refused (#1713).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_does_not_overwrite_a_merge_made_after_the_group_decision() {
    let w = World::two_rows();
    w.decide_alone(DecisionState::Ignored).await;
    let recorded = w.decide_node(w.fix()).await;
    let (status, body) = call(
        &w.app,
        "POST",
        &w.uri(),
        Some(decision(
            Scope::Site,
            &w.alone,
            DecisionState::MergedInto(w.other.clone()),
            "the same problem",
        )),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = w.apply(&recorded).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "decision_changed", "{body}");
    let said = body["message"].as_str().unwrap();
    assert!(
        said.contains("src/alone.rs:1 is"),
        "the row is named: {said}"
    );
    assert_eq!(
        w.effective_state(&w.alone),
        Some(DecisionState::MergedInto(w.other.clone()))
    );
}

/// A row the reviewer decided again after the group decision keeps that newer decision, and the apply
/// says so.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_leaves_a_row_decided_again_since_the_group_decision() {
    let w = World::two_rows();
    w.decide_alone(DecisionState::Ignored).await;
    let recorded = w.decide_node(w.fix()).await;
    w.decide_alone(DecisionState::TechDebtLater).await;
    let (status, body) = w.apply(&recorded).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "decision_changed", "{body}");
    let said = body["message"].as_str().unwrap();
    assert!(
        said.contains("src/alone.rs:1 is"),
        "the row is named: {said}"
    );
    assert_eq!(
        w.effective_state(&w.alone),
        Some(DecisionState::TechDebtLater)
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_refuses_an_unknown_or_revoked_decision_and_is_idempotent() {
    let w = World::two_rows();
    w.decide_alone(DecisionState::Ignored).await;
    let recorded = w.decide_node(w.fix()).await;
    let mut unknown = recorded.clone();
    unknown.decision.id = "dec-999999".to_string();
    let (status, body) = w.apply(&unknown).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    // The first apply changes the row; the second changes nothing and answers the same way.
    let (status, _) = w.apply(&recorded).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(w.effective_state(&w.alone), Some(DecisionState::Confirmed));
    let records_after_first = w.state.decisions().list(&w.project).len();
    let (status, body) = w.apply(&recorded).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let again: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(again.inherited_count, 0);
    assert_eq!(
        w.state.decisions().list(&w.project).len(),
        records_after_first
    );
    // A revoked group decision cannot be applied.
    let (status, _) = call(
        &w.app,
        "POST",
        &format!("{}/{}/revoke", w.uri(), recorded.decision.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = w.apply(&recorded).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
}

/// Every kind of group node names its kept rows and applies to them.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_area_and_place_decision_keep_a_row_decided_alone_and_apply_to_it() {
    use camerata_server::review_tree::NodeLevel;
    for kind in ["rule", "area", "place"] {
        let rows = if kind == "place" {
            // Two rules at one line make a place of two rows.
            let mut second = row("src/alone.rs", 1);
            second.rule_id = "PLAIN-2".to_string();
            second.snippet = "other()".to_string();
            vec![row("src/alone.rs", 1), second]
        } else {
            vec![row("src/alone.rs", 1), row("src/other.rs", 2)]
        };
        let w = if kind == "place" {
            let mut w = World::new(rows, "src/alone.rs", "src/alone.rs");
            let keys: Vec<String> = w
                .entry
                .report
                .findings
                .iter()
                .map(|f| f.site_key.clone())
                .collect();
            let first = keys
                .iter()
                .find(|k| {
                    w.entry
                        .report
                        .findings
                        .iter()
                        .any(|f| &f.site_key == *k && f.rule_id == "PLAIN-1")
                })
                .unwrap()
                .clone();
            let second = keys.iter().find(|k| **k != first).unwrap().clone();
            w.alone = first;
            w.other = second;
            w
        } else {
            World::new(rows, "src/alone.rs", "src/other.rs")
        };
        let tree = w.entry.report.tree.as_ref().unwrap();
        let node = match kind {
            "rule" => tree
                .nodes
                .iter()
                .find(|n| n.level == NodeLevel::Rule)
                .unwrap()
                .id
                .clone(),
            "area" => tree
                .nodes
                .iter()
                .find(|n| n.level == NodeLevel::Category)
                .unwrap()
                .id
                .clone(),
            _ => tree.places[0].id.clone(),
        };
        let node = if kind == "place" {
            format!("place:{node}")
        } else {
            node
        };
        w.decide_alone(DecisionState::Ignored).await;
        let recorded = w.decide_node(node).await;
        assert_eq!(recorded.decision.kept_own, vec![w.alone.clone()], "{kind}");
        assert_eq!(
            w.effective_state(&w.alone),
            Some(DecisionState::Ignored),
            "{kind}"
        );
        let (status, body) = w.apply(&recorded).await;
        assert_eq!(status, StatusCode::OK, "{kind}: {body}");
        assert_eq!(
            w.effective_state(&w.alone),
            Some(DecisionState::Confirmed),
            "{kind}"
        );
    }
}

/// A row decided alone only by a severity edit has no record for the action to replace: the group
/// decision leaves it out but does not offer it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_row_decided_alone_by_a_severity_edit_is_left_out_but_not_offered() {
    use camerata_api_types::edits::{EditField, NewEditReq};
    let w = World::two_rows();
    let edit = NewEditReq {
        key: w.alone.clone(),
        field: EditField::Severity,
        new: "high".to_string(),
        reason: "worse than the engine said".to_string(),
        by: "zach".to_string(),
        run_id: String::new(),
    };
    let (status, body) = call(
        &w.app,
        "POST",
        &format!("/api/projects/{}/edits", w.project),
        Some(serde_json::to_value(edit).unwrap()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let recorded = w.decide_node(w.fix()).await;
    assert!(
        recorded.decision.kept_own.is_empty(),
        "{:?}",
        recorded.decision
    );
    assert_eq!(w.effective_state(&w.alone), None, "left out, not covered");
    assert_eq!(w.effective_state(&w.other), Some(DecisionState::Confirmed));
}

/// The tree counts only the rows apply would change: revoking a kept row's own decision after the
/// group decision takes it out of the count.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_tree_counts_only_the_rows_apply_would_change() {
    let w = World::two_rows();
    w.decide_alone(DecisionState::Ignored).await;
    let group = w
        .entry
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
    w.decide_node(group.clone()).await;
    let tree_uri = format!("/api/projects/{}/review/tree", w.project);
    let kept = |tree: &serde_json::Value| {
        tree["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == group.as_str())
            .and_then(|n| n["decision"]["kept_own"].as_u64())
    };
    let (_, tree) = call(&w.app, "GET", &tree_uri, None).await;
    assert_eq!(kept(&tree), Some(1));
    let own_id = w
        .state
        .decisions()
        .list(&w.project)
        .iter()
        .find(|d| d.key == w.alone && d.inherited_from.is_none())
        .unwrap()
        .id
        .clone();
    let (status, _) = call(
        &w.app,
        "POST",
        &format!("{}/{own_id}/revoke", w.uri()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (_, tree) = call(&w.app, "GET", &tree_uri, None).await;
    assert_eq!(kept(&tree), Some(0));
}

/// A kept row that later gets an Engine Check No is held: the tree stops counting it as kept
/// own, and the explicit apply leaves it as it is.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_leaves_a_row_held_by_an_engine_check_no_and_the_tree_does_not_count_it() {
    let w = World::two_rows();
    w.decide_alone(DecisionState::Ignored).await;
    let group = w.group();
    let recorded = w.decide_node(group.clone()).await;
    assert_eq!(recorded.decision.kept_own, vec![w.alone.clone()]);
    let tree_uri = format!("/api/projects/{}/review/tree", w.project);
    let kept = |tree: &serde_json::Value| {
        tree["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == group.as_str())
            .and_then(|n| n["decision"]["kept_own"].as_u64())
    };
    let (_, tree) = call(&w.app, "GET", &tree_uri, None).await;
    assert_eq!(kept(&tree), Some(1));

    // The Engine Check says No to the kept row after the group decision.
    let (status, body) = call(
        &w.app,
        "POST",
        &format!(
            "/api/projects/{}/review/engine-check/{}",
            w.project,
            path_key(&w.alone)
        ),
        Some(serde_json::json!({ "right": false, "wrong": "not_a_real_issue" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let (_, tree) = call(&w.app, "GET", &tree_uri, None).await;
    assert_eq!(
        kept(&tree),
        Some(0),
        "a kept row held since the group decision is not counted: {tree}"
    );
    let (status, body) = w.apply(&recorded).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let applied: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(applied.inherited_count, 0);
    assert_eq!(
        w.effective_state(&w.alone),
        Some(DecisionState::Ignored),
        "the held row keeps its own decision"
    );
}

/// A short corpus stops apply-to-kept before anything is written, as it stops the decision route.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn apply_to_kept_answers_503_corpus_unavailable_on_a_short_corpus() {
    const RULE: &str = "MADE-UP-RAISED-1";
    const BROKEN_FILE: &str = "made-up/made-up-raised-1.toml";
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("principles");
    std::fs::create_dir_all(dir.join("made-up")).unwrap();
    std::fs::write(
        dir.join("made-up/made-up-plain-1.toml"),
        "id = \"MADE-UP-PLAIN-1\"\ntitle = \"T\"\nenforcement = \"prose\"\n\
         directive = \"Do it.\"\n",
    )
    .unwrap();
    std::fs::write(
        dir.join(BROKEN_FILE),
        format!(
            "id = \"{RULE}\"\ntitle = \"T\nenforcement = \"prose\"\n\
             directive = \"Do it.\"\nmin_severity = \"critical\"\n"
        ),
    )
    .unwrap();
    let (rules, failures) = camerata_server::load_corpus_for_scan(&dir).await;
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap();
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    let mut alone_row = row("src/alone.rs", 1);
    alone_row.rule_id = RULE.to_string();
    let mut other_row = row("src/other.rs", 2);
    other_row.rule_id = RULE.to_string();
    report.findings = vec![alone_row, other_row];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    camerata_server::record_corpus_load_failures(&mut report, &failures);
    let entry = state
        .inspections()
        .append(InspectionEntry::from_report(
            &project.id,
            report,
            InspectionKind::Full,
        ))
        .unwrap();
    assert!(state
        .inspections()
        .attach_rule_snapshot(&project.id, rules.as_ref().expect("short rules kept"))
        .unwrap());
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
    let alone = key_of("src/alone.rs");
    let other = key_of("src/other.rs");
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
    // The decision route refuses on this corpus, so the records are written directly.
    let ctx = camerata_server::decisions::DecisionCtx {
        run_id: &entry.id,
        engine_version: "0.0.0-test",
        now: "2026-12-01T10:00:00Z",
    };
    let site_req = camerata_server::decisions::NewDecisionReq {
        seen_severity: None,
        seen_members: None,
        seen_decision: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Site,
        key: alone.clone(),
        state: DecisionState::Ignored,
        reason: "accepted risk".to_string(),
        decided_by: "zach".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    };
    state
        .decisions()
        .record_site(&project.id, &site_req, ctx)
        .unwrap();
    let node_req = camerata_server::decisions::NewDecisionReq {
        seen_severity: None,
        seen_members: None,
        seen_decision: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Node(group.clone()),
        key: String::new(),
        state: DecisionState::Confirmed,
        reason: "the group is real".to_string(),
        decided_by: "zach".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: vec![alone.clone()],
        run_id: String::new(),
        decided_at: String::new(),
    };
    let (node, _) = state
        .decisions()
        .record_node_keeping(
            &project.id,
            &group,
            &[alone.clone(), other],
            std::slice::from_ref(&alone),
            &node_req,
            ctx,
        )
        .unwrap();
    assert_eq!(node.kept_own, vec![alone.clone()]);
    let before = state.decisions().list(&project.id).len();
    let app = router(state.clone());
    let (status, body) = call(
        &app,
        "POST",
        &format!(
            "/api/projects/{}/decisions/{}/apply-to-kept",
            project.id, node.id
        ),
        Some(serde_json::json!({ "seen": [] })),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["code"], "corpus_unavailable", "{body}");
    let message = body["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(&dir.join(BROKEN_FILE).display().to_string()),
        "{message}"
    );
    assert!(message.ends_with(" Nothing was recorded."), "{message}");
    assert_eq!(
        state.decisions().list(&project.id).len(),
        before,
        "a refused apply writes nothing"
    );
    let records = state.decisions().list(&project.id);
    assert_eq!(
        effective_by_key(&records)
            .get(alone.as_str())
            .unwrap()
            .state,
        DecisionState::Ignored
    );
}
