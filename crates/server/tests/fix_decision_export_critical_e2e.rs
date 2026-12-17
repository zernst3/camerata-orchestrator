#![allow(clippy::unwrap_used)]
//! A decision on a rule group never overwrites a row the reviewer decided alone, including a row
//! that is critical only at export (#611, #615). Through the real HTTP route and real rule files
//! whose rule raises a medium row to critical, kept as the rules the inspection ran with (its rule
//! snapshot, #560): the route reads the same rules the review screens and the release gate read,
//! so the route and the gate agree on which rows need a decision of their own. Rules that are not
//! kept, do not verify or hold no rule refuse a group decision, as a corpus that could not be read
//! did before the snapshot.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_api_types::decisions::{effective_by_key, DecisionState, NewDecisionReq, Scope};
use camerata_server::inspections::{InspectionEntry, InspectionKind};
use camerata_server::onboard::{Finding, ScanReport};
use camerata_server::{router, AppState};
use tower::ServiceExt;

#[path = "common/seen_members.rs"]
mod seen_members;

const RULE: &str = "EXPORT-RAISED-1";

/// The rules in the rule files of `dir`, loaded the way an inspection loads its library.
async fn rules_in(dir: &std::path::Path) -> camerata_rules::RuleSet {
    let (rules, errors) = camerata_rules::load_corpus_lenient(dir).await;
    assert!(errors.is_empty(), "the rule files load: {errors:?}");
    rules
}

/// One plain rule with no floor.
async fn plain_rules() -> camerata_rules::RuleSet {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("a-1.toml"),
        "id = \"A-1\"\ntitle = \"T\"\ndomain = \"universal\"\nenforcement = \"prose\"\n\
         directive = \"Do it.\"\n",
    )
    .unwrap();
    rules_in(dir.path()).await
}

/// Keep `rules` as the rules the project's current inspection ran with (#560).
fn keep_rules(state: &AppState, project: &str, rules: &camerata_rules::RuleSet) {
    assert!(
        state
            .inspections()
            .attach_rule_snapshot(project, rules)
            .unwrap(),
        "the project has an inspection"
    );
}

/// Change one byte of the rules the project's current inspection kept, so they no longer verify.
fn corrupt_kept_rules(state: &AppState, project: &str) {
    let digest = state
        .inspections()
        .latest(project)
        .unwrap()
        .rule_digest
        .unwrap();
    let mut bytes = state
        .inspections()
        .rule_snapshot_bytes(&digest)
        .unwrap()
        .unwrap()
        .to_vec();
    let at = bytes.len() / 2;
    bytes[at] = if bytes[at] == b'x' { b'y' } else { b'x' };
    state
        .inspections()
        .keep_rule_snapshot(&digest, &bytes)
        .unwrap();
}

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

async fn post_body(
    app: &axum::Router,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let body = seen_members::with_seen_members(app, uri, body).await;
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = resp.status();
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
    )
}

fn decision(scope: Scope, key: &str, state: DecisionState, reason: &str) -> serde_json::Value {
    serde_json::to_value(NewDecisionReq {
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

/// The corpus decides the outcome: a row stored at medium that a rule raises to critical at export
/// is one the reviewer decides by name, so when it is an outlier of its group a group decision
/// leaves it out and the gate still holds it. Without the corpus it would be an ordinary row and
/// the decision would cover it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_group_decision_leaves_out_an_outlier_that_the_corpus_raises_to_critical_at_export() {
    for with_corpus in [true, false] {
        let corpus = tempfile::tempdir().unwrap();
        if with_corpus {
            std::fs::write(
                corpus.path().join("export-raised-1.toml"),
                format!(
                    "id = \"{RULE}\"\ntitle = \"T\"\ndomain = \"universal\"\nenforcement = \"prose\"\n\
                     directive = \"Do it.\"\nmin_severity = \"critical\"\n"
                ),
            )
            .unwrap();
        } else {
            // A corpus whose one rule has no floor: the same row is an ordinary medium.
            std::fs::write(
                corpus.path().join("plain-1.toml"),
                "id = \"OTHER-1\"\ntitle = \"T\"\ndomain = \"universal\"\nenforcement = \"prose\"\n\
                 directive = \"Do it.\"\n",
            )
            .unwrap();
        }
        let state = AppState::seeded();
        let project = state
            .projects()
            .create("P", vec!["acme/app".to_string()])
            .unwrap();
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        report.findings = vec![row("src/plain.rs", 1), row("src/odd.rs", 2)];
        report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
        report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
        let mut entry = InspectionEntry::from_report(&project.id, report, InspectionKind::Full);
        let odd = entry
            .report
            .findings
            .iter()
            .find(|f| f.path == "src/odd.rs")
            .unwrap()
            .site_key
            .clone();
        let tree = entry.report.tree.as_mut().unwrap();
        let group = tree
            .nodes
            .iter_mut()
            .find(|n| n.level == camerata_server::review_tree::NodeLevel::Subgroup)
            .unwrap();
        group.outliers.push(camerata_server::review_tree::Outlier {
            key: odd.clone(),
            reason: camerata_api_types::review::OutlierReason::DifferentObject,
            by: camerata_server::review_tree::OutlierBy::Model,
            why: "a different object".to_string(),
        });
        let group_id = group.id.clone();
        state.inspections().append(entry).unwrap();
        keep_rules(&state, &project.id, &rules_in(corpus.path()).await);
        let app = router(state.clone());
        let status = post(
            &app,
            &format!("/api/projects/{}/decisions", project.id),
            decision(
                Scope::Node(group_id),
                "",
                DecisionState::Confirmed,
                "the group",
            ),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let records = state.decisions().list(&project.id);
        let effective = effective_by_key(&records);
        if with_corpus {
            assert!(!effective.contains_key(odd.as_str()), "left out");
            assert_eq!(held_for_a_decision(&app, &project.id).await, vec![odd]);
        } else {
            assert!(
                effective.contains_key(odd.as_str()),
                "an ordinary row is covered"
            );
            assert!(held_for_a_decision(&app, &project.id).await.is_empty());
        }
    }
}

// ── the server enforces critical outliers itself (#611) ─────────────────────────────────────────

async fn get_json(app: &axum::Router, uri: &str) -> serde_json::Value {
    let resp = app
        .clone()
        .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK, "{uri}");
    let bytes = http_body_util::BodyExt::collect(resp.into_body())
        .await
        .unwrap()
        .to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// The keys the export gate lists as held for a missing decision on a critical or unsure row.
async fn held_for_a_decision(app: &axum::Router, project: &str) -> Vec<String> {
    let gate = get_json(app, &format!("/api/projects/{project}/review/export-gate")).await;
    let mut keys: Vec<String> = gate["held"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|h| {
            matches!(
                h["reason"].as_str(),
                Some("critical_without_decision" | "unsure_without_decision")
            )
        })
        .map(|h| h["key"].as_str().unwrap().to_string())
        .collect();
    keys.sort();
    keys
}

fn critical(path: &str, line: usize) -> Finding {
    Finding {
        severity: "critical".to_string(),
        ..row(path, line)
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_empty_except_does_not_cover_a_critical_outlier_of_a_rule_group() {
    let state = AppState::seeded();
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap();
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![critical("src/a.rs", 1), critical("src/odd.rs", 2)];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    let mut entry = InspectionEntry::from_report(&project.id, report, InspectionKind::Full);
    let key_of = |entry: &InspectionEntry, path: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    let (plain, odd) = (key_of(&entry, "src/a.rs"), key_of(&entry, "src/odd.rs"));
    // The group reviewer marked the second row an outlier of its rule group.
    let tree = entry.report.tree.as_mut().unwrap();
    let group = tree
        .nodes
        .iter_mut()
        .find(|n| n.level == camerata_server::review_tree::NodeLevel::Subgroup)
        .unwrap();
    group.outliers.push(camerata_server::review_tree::Outlier {
        key: odd.clone(),
        reason: camerata_api_types::review::OutlierReason::DifferentObject,
        by: camerata_server::review_tree::OutlierBy::Model,
        why: "a different object".to_string(),
    });
    let group_id = group.id.clone();
    state.inspections().append(entry).unwrap();
    keep_rules(&state, &project.id, &plain_rules().await);
    let app = router(state.clone());

    // The POST names no exception: the server still leaves the critical outlier out.
    let status = post(
        &app,
        &format!("/api/projects/{}/decisions", project.id),
        decision(
            Scope::Node(group_id),
            "",
            DecisionState::Confirmed,
            "the group is real",
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let records = state.decisions().list(&project.id);
    let effective = effective_by_key(&records);
    assert!(effective.contains_key(plain.as_str()));
    assert!(
        !effective.contains_key(odd.as_str()),
        "the outlier has no record"
    );
    // And the gate still holds it for a decision of its own; the covered row is decided.
    assert_eq!(held_for_a_decision(&app, &project.id).await, vec![odd]);
}

// ── a corpus that cannot be read never lets a group decision overwrite (#611) ──────────────────

/// One project with two critical rows of one rule, and the group's node id.
fn two_rows(state: &AppState) -> (String, String, Vec<String>) {
    let project = state
        .projects()
        .create("P", vec!["acme/app".to_string()])
        .unwrap();
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![critical("src/a.rs", 1), critical("src/b.rs", 2)];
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
    let keys = entry
        .report
        .findings
        .iter()
        .map(|f| f.site_key.clone())
        .collect();
    (project.id, group, keys)
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_missing_corpus_refuses_a_group_decision_and_writes_nothing() {
    // The inspection kept no rules: there is nothing to check the rows against.
    let state = AppState::seeded();
    let (project, group, _) = two_rows(&state);
    let app = router(state.clone());
    let status = post(
        &app,
        &format!("/api/projects/{project}/decisions"),
        decision(Scope::Node(group), "", DecisionState::Confirmed, "real"),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(state.decisions().list(&project).is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_corpus_rule_that_does_not_parse_refuses_a_group_decision_and_writes_nothing() {
    // The kept rules no longer read back as the rules the inspection ran with.
    let state = AppState::seeded();
    let (project, group, _) = two_rows(&state);
    keep_rules(&state, &project, &plain_rules().await);
    corrupt_kept_rules(&state, &project);
    let app = router(state.clone());
    let status = post(
        &app,
        &format!("/api/projects/{project}/decisions"),
        decision(Scope::Node(group), "", DecisionState::Confirmed, "real"),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(state.decisions().list(&project).is_empty());
}

// ── every kind of group node, with the gate checked after each (#611) ───────────────────────────

/// A corpus whose rule raises every row of `RULE` to critical at export, and a project with two
/// such rows (stored medium): `alone` the reviewer decides by name first, `other` left undecided.
struct Raised {
    state: AppState,
    app: axum::Router,
    project: String,
    alone: String,
    other: String,
    entry: InspectionEntry,
}

async fn raised_rows() -> Raised {
    let corpus = tempfile::tempdir().unwrap();
    std::fs::write(
        corpus.path().join("export-raised-1.toml"),
        format!(
            "id = \"{RULE}\"\ntitle = \"T\"\ndomain = \"universal\"\nenforcement = \"prose\"\n\
             directive = \"Do it.\"\nmin_severity = \"critical\"\n"
        ),
    )
    .unwrap();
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
    keep_rules(&state, &project.id, &rules_in(corpus.path()).await);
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
    let app = router(state.clone());
    let status = post(
        &app,
        &format!("/api/projects/{}/decisions", project.id),
        decision(Scope::Site, &alone, DecisionState::Ignored, "accepted risk"),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    Raised {
        state,
        app,
        project: project.id,
        alone,
        other,
        entry,
    }
}

impl Raised {
    async fn decide_node(&self, node: String) -> (StatusCode, serde_json::Value) {
        let members = self
            .entry
            .report
            .tree
            .as_ref()
            .unwrap()
            .batch_members(&node)
            .into_iter()
            .map(|key| camerata_api_types::decisions::SeenMember {
                held: key == self.other,
                key,
            })
            .collect();
        post_body(
            &self.app,
            &format!("/api/projects/{}/decisions", self.project),
            seen_members::with_members(
                decision(
                    Scope::Node(node.clone()),
                    "",
                    DecisionState::Confirmed,
                    "the group is real",
                ),
                members,
            ),
        )
        .await
    }
}

fn state_of(fx: &Raised, key: &str) -> Option<(DecisionState, bool)> {
    let records = fx.state.decisions().list(&fx.project);
    effective_by_key(&records)
        .get(key)
        .map(|d| (d.state.clone(), d.inherited_from.is_some()))
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_fix_decision_covers_the_undecided_row_leaves_the_decided_one_and_the_gate_agrees() {
    let fx = raised_rows().await;
    // Before the Fix decision the gate holds the row a rule raises to critical at export.
    assert_eq!(
        held_for_a_decision(&fx.app, &fx.project).await,
        vec![fx.other.clone()]
    );
    let fix = fx.entry.report.tree.as_ref().unwrap().fixes[0].node_id();
    assert_eq!(fx.decide_node(fix).await.0, StatusCode::OK);
    assert_eq!(
        state_of(&fx, &fx.alone),
        Some((DecisionState::Ignored, false))
    );
    assert_eq!(
        state_of(&fx, &fx.other),
        Some((DecisionState::Confirmed, true))
    );
    assert!(held_for_a_decision(&fx.app, &fx.project).await.is_empty());
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_or_area_decision_covers_neither_row_and_the_gate_still_holds_the_other() {
    use camerata_server::review_tree::NodeLevel;
    for level in [NodeLevel::Rule, NodeLevel::Category] {
        let fx = raised_rows().await;
        let node = fx
            .entry
            .report
            .tree
            .as_ref()
            .unwrap()
            .nodes
            .iter()
            .find(|n| n.level == level)
            .unwrap()
            .id
            .clone();
        // Every row of the node is one the reviewer decides by name or already decided, so the
        // node covers none and the store refuses it as empty.
        let (status, body) = fx.decide_node(node).await;
        assert_eq!(status, StatusCode::CONFLICT, "{level:?}: {body}");
        assert_eq!(body["code"], "empty_node", "{level:?}: {body}");
        assert_eq!(
            state_of(&fx, &fx.alone),
            Some((DecisionState::Ignored, false))
        );
        assert_eq!(state_of(&fx, &fx.other), None, "{level:?}");
        assert_eq!(
            held_for_a_decision(&fx.app, &fx.project).await,
            vec![fx.other.clone()],
            "{level:?}"
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_reviewed_report_counts_the_export_critical_row_as_awaiting_a_ruling() {
    let fx = raised_rows().await;
    let report = get_json(
        &fx.app,
        &format!("/api/projects/{}/reviewed-report", fx.project),
    )
    .await;
    let held: Vec<&str> = report["held"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k.as_str().unwrap())
        .collect();
    assert_eq!(held, vec![fx.other.as_str()]);
}

// ── a gate read on a short corpus says so (round 2 review) ──────────────────────────────────────

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_export_gate_says_when_the_rule_corpus_could_not_be_read_in_full() {
    // Rules not kept, kept rules that no longer verify, and kept rules that hold no rule each mark
    // the gate incomplete.
    for what in ["missing", "broken", "empty"] {
        let state = AppState::seeded();
        let (project, _, _) = two_rows(&state);
        match what {
            "missing" => {}
            "broken" => {
                keep_rules(&state, &project, &plain_rules().await);
                corrupt_kept_rules(&state, &project);
            }
            _ => keep_rules(&state, &project, &camerata_rules::RuleSet::default()),
        }
        let app = router(state);
        let gate = get_json(&app, &format!("/api/projects/{project}/review/export-gate")).await;
        assert!(
            gate["corpus_problem"].is_string(),
            "{what}: the gate says its corpus is incomplete: {gate}"
        );
    }
    // Readable kept rules leave the gate complete.
    let state = AppState::seeded();
    let (project, _, _) = two_rows(&state);
    keep_rules(&state, &project, &plain_rules().await);
    let app = router(state);
    let gate = get_json(&app, &format!("/api/projects/{project}/review/export-gate")).await;
    assert!(gate["corpus_problem"].is_null(), "{gate}");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_empty_corpus_folder_refuses_a_group_decision() {
    // Kept rules that hold no rule.
    let state = AppState::seeded();
    let (project, group, _) = two_rows(&state);
    keep_rules(&state, &project, &camerata_rules::RuleSet::default());
    let app = router(state.clone());
    let status = post(
        &app,
        &format!("/api/projects/{project}/decisions"),
        decision(Scope::Node(group), "", DecisionState::Confirmed, "real"),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(state.decisions().list(&project).is_empty());
}
