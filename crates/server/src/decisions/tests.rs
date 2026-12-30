//! The decision store, its application on a rerun, the routes and the draft migration (design
//! 3.5 to 3.7).

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use camerata_worktracker::InMemoryStoryStore;
use http_body_util::BodyExt;
use tower::ServiceExt;

use super::*;
use crate::inspections::{InspectionEntry, InspectionKind};
use crate::onboard::{Finding, ScanReport};
use crate::release_gate::evidence::{unverified_without_decision, ReviewerDecisions};
use crate::review_tree::{match_runs, FixNode, NodeLevel, ReviewTree};
use crate::{router, AppState};

// ── fixtures ──────────────────────────────────────────────────────────────────────────────

pub(super) fn row(rule_id: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "medium".to_string(),
        snippet: snippet.to_string(),
        detail: format!("detail for {rule_id}"),
        ..Finding::default()
    }
}

/// A report holding `rows`, with every row keyed and the tree built, the way a stored
/// inspection is.
pub(super) fn entry_of(project: &str, rows: Vec<Finding>, started: &str) -> InspectionEntry {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = rows;
    report.provenance.started_at = started.to_string();
    report.provenance.finished_at = started.to_string();
    InspectionEntry::from_report(project, report, InspectionKind::Full)
}

fn tree_of(rows: Vec<Finding>) -> (Vec<Finding>, ReviewTree) {
    let e = entry_of("p", rows, "2026-11-02T10:00:00Z");
    let tree = e.report.tree.clone().expect("a loaded report has a tree");
    (e.report.findings, tree)
}

/// The rule node that holds `rule_id`.
pub(super) fn rule_node(tree: &ReviewTree, rule_id: &str) -> String {
    tree.nodes
        .iter()
        .find(|n| n.level == NodeLevel::Rule && n.rule_ids.iter().any(|r| r == rule_id))
        .unwrap_or_else(|| panic!("no rule node for {rule_id}"))
        .id
        .clone()
}

fn key_at(rows: &[Finding], path: &str) -> String {
    rows.iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no row in {path}"))
        .site_key
        .clone()
}

pub(super) const NOW: &str = "2026-11-04T09:00:00Z";

pub(super) fn ctx(run_id: &str) -> DecisionCtx<'_> {
    DecisionCtx {
        run_id,
        engine_version: "0.0.0-test",
        now: NOW,
    }
}

pub(super) fn node_req(node_id: &str, state: DecisionState, reason: &str) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Node(node_id.to_string()),
        key: String::new(),
        state,
        reason: reason.to_string(),
        decided_by: "zach".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    }
}

/// [`node_req`] with the members the screen showed: each member's key and held flag.
pub(super) fn node_req_seen(
    seen: Vec<SeenMember>,
    node_id: &str,
    state: DecisionState,
    reason: &str,
) -> NewDecisionReq {
    let mut req = node_req(node_id, state, reason);
    req.seen_members = Some(seen);
    req
}

pub(super) fn site_req(key: &str, state: DecisionState, reason: &str) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: None,
        seen_decision: None,
        seen_members: None,
        replaces: None,
        ruling_scope: None,
        scope: Scope::Site,
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        decided_by: "zach".to_string(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: String::new(),
        decided_at: String::new(),
    }
}

/// Three SEC-1 rows in three files, so the rule node has three members.
fn three_rows() -> Vec<Finding> {
    vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-1", "src/c.rs", 30, "let c = secret_c();"),
    ]
}

// ── node decisions ────────────────────────────────────────────────────────────────────────

#[test]
fn node_decision_writes_one_record_per_member_with_the_reason() {
    let (rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let members = tree.batch_members(&node);
    assert_eq!(members.len(), 3);

    let store = DecisionStore::new();
    let (record, written) = store
        .record_node(
            "p",
            &node,
            &members,
            &node_req(&node, DecisionState::Ignored, "all three are test fixtures"),
            ctx("insp-1"),
        )
        .unwrap();

    assert_eq!(written, 3, "one per-site record per member");
    assert_eq!(record.scope, Scope::Node(node));
    assert_eq!(record.applies_to, members);

    let all = store.list("p");
    assert_eq!(all.len(), 4, "the node record and one record per member");
    let inherited: Vec<&Decision> = all.iter().filter(|d| d.inherited_from.is_some()).collect();
    assert_eq!(inherited.len(), 3);
    let keys: Vec<&str> = inherited.iter().map(|d| d.key.as_str()).collect();
    for m in &members {
        assert!(keys.contains(&m.as_str()), "{m:?} has its own record");
    }
    for d in &inherited {
        assert_eq!(d.inherited_from.as_deref(), Some(record.id.as_str()));
        assert_eq!(d.reason, "all three are test fixtures");
        assert_eq!(d.state, DecisionState::Ignored);
        assert_eq!(d.scope, Scope::Site);
        assert_eq!(d.run_id, "insp-1");
        assert_eq!(d.decided_by, "zach");
    }
    // Every site carries the decision and its reason once applied.
    let applied = apply_to(&tree, &store.active("p"), &[]);
    for f in &rows {
        let d = applied
            .get(&f.site_key)
            .and_then(|s| s.decision.as_ref())
            .unwrap_or_else(|| panic!("{} is decided", f.path));
        assert_eq!(d.reason, "all three are test fixtures");
        assert_eq!(d.inherited_from.as_deref(), Some(record.id.as_str()));
    }
}

#[test]
fn a_node_decision_without_a_reason_is_refused() {
    let (_rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let members = tree.batch_members(&node);
    let store = DecisionStore::new();

    // Every group decision but a Confirm carries a reason (D9).
    for state in [
        DecisionState::Ignored,
        DecisionState::FalsePositive,
        DecisionState::TechDebtNow,
        DecisionState::TechDebtLater,
        DecisionState::EngineRestored,
    ] {
        for reason in ["", "   \n"] {
            let err = store
                .record_node(
                    "p",
                    &node,
                    &members,
                    &node_req(&node, state.clone(), reason),
                    ctx("insp-1"),
                )
                .unwrap_err();
            assert!(
                matches!(err, DecisionStoreError::ReasonRequired(_)),
                "{state:?} with {reason:?}: {err}"
            );
        }
    }
    assert!(
        store.list("p").is_empty(),
        "a refused decision writes nothing"
    );

    // A site-scope Confirm needs none; any other site-scope decision does.
    store
        .record_site(
            "p",
            &site_req("k1", DecisionState::Confirmed, ""),
            ctx("insp-1"),
        )
        .unwrap();
    let err = store
        .record_site(
            "p",
            &site_req("k2", DecisionState::Ignored, ""),
            ctx("insp-1"),
        )
        .unwrap_err();
    assert!(matches!(err, DecisionStoreError::ReasonRequired(_)));
    assert_eq!(store.list("p").len(), 1);
}

/// A Confirm of a group is stored with no reason, on the group and on each of its rows. A reason
/// that was typed is kept.
#[test]
fn a_group_is_confirmed_without_a_reason() {
    let (_rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let members = tree.batch_members(&node);
    for (typed, kept) in [
        ("", ""),
        ("   \n", ""),
        (" read them all ", "read them all"),
    ] {
        let store = DecisionStore::new();
        let req = node_req(&node, DecisionState::Confirmed, typed);
        let (record, written) = store
            .record_node("p", &node, &members, &req, ctx("insp-1"))
            .unwrap();
        assert_eq!(written, members.len(), "nothing more and nothing less");
        assert_eq!(record.reason, kept);
        let all = store.list("p");
        assert_eq!(all.len(), members.len() + 1);
        assert!(all.iter().all(|d| d.reason == kept), "{all:?}");
    }
}

#[test]
fn a_merge_needs_a_target_and_a_reason_and_is_never_a_group_decision() {
    let (_rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let store = DecisionStore::new();
    let merge = |key: &str, target: &str, reason: &str| {
        store.record_site(
            "p",
            &site_req(key, DecisionState::MergedInto(target.to_string()), reason),
            ctx("insp-1"),
        )
    };
    assert!(matches!(
        merge("k1", "", "same cause").unwrap_err(),
        DecisionStoreError::MergeTargetInvalid
    ));
    assert!(matches!(
        merge("k1", "k1", "same cause").unwrap_err(),
        DecisionStoreError::MergeTargetInvalid
    ));
    assert!(matches!(
        merge("k1", "k2", " ").unwrap_err(),
        DecisionStoreError::ReasonRequired(_)
    ));
    assert!(matches!(
        store
            .record_node(
                "p",
                &node,
                &tree.batch_members(&node),
                &node_req(&node, DecisionState::MergedInto("k9".into()), "why"),
                ctx("insp-1"),
            )
            .unwrap_err(),
        DecisionStoreError::NodeMerge
    ));
    assert!(matches!(
        store
            .record_site(
                "p",
                &site_req("  ", DecisionState::Confirmed, ""),
                ctx("insp-1")
            )
            .unwrap_err(),
        DecisionStoreError::KeyRequired
    ));
    assert!(store.list("p").is_empty());
    merge("k1", "k2", "same cause").unwrap();
    assert_eq!(store.list("p").len(), 1);
}

// ── reruns ────────────────────────────────────────────────────────────────────────────────

#[test]
fn rerun_member_not_in_applies_to_is_unresolved_and_flagged_new_since_decision() {
    let (rows1, tree1) = tree_of(three_rows());
    let node = rule_node(&tree1, "SEC-1");
    let store = DecisionStore::new();
    let (record, _) = store
        .record_node(
            "p",
            &node,
            &tree1.batch_members(&node),
            &node_req(&node, DecisionState::Confirmed, "reviewed the group"),
            ctx("insp-1"),
        )
        .unwrap();

    // The rerun finds the same three sites and one more.
    let mut again = three_rows();
    again.push(row("SEC-1", "src/d.rs", 40, "let d = secret_d();"));
    let (rows2, tree2) = tree_of(again);
    let applied = apply_to(&tree2, &store.active("p"), &[]);

    for f in &rows1 {
        let s = applied.get(&f.site_key).expect("an old member is decided");
        assert!(s.decision.is_some());
        assert!(s.new_since_decision.is_none());
    }
    let new_key = key_at(&rows2, "src/d.rs");
    let s = applied
        .get(&new_key)
        .expect("the new member has a standing");
    assert!(s.is_unresolved(), "the new member inherits nothing");
    let marker = s
        .new_since_decision
        .as_ref()
        .expect("and is flagged new since the decision");
    assert_eq!(marker.decision_id, record.id);
    assert_eq!(marker.node_id, node);
    assert_eq!(marker.decided_at, NOW);
}

#[test]
fn decision_applies_only_to_an_exact_key_match() {
    let (rows, tree) = tree_of(three_rows());
    let a = key_at(&rows, "src/a.rs");
    let b = key_at(&rows, "src/b.rs");
    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &site_req(&a, DecisionState::Ignored, "accepted"),
            ctx("insp-1"),
        )
        .unwrap();

    // A sibling in the same node and the same rule is not touched.
    let applied = apply_to(&tree, &store.active("p"), &[]);
    assert!(applied.get(&a).and_then(|s| s.decision.as_ref()).is_some());
    assert!(
        applied.get(&b).is_none(),
        "a decision on one site does not reach its neighbours"
    );

    // A rerun where the site's snippet changed has a different key: no exact match, so nothing
    // is applied to it.
    let (_rows2, tree2) = tree_of(vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a_changed();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
    ]);
    let applied2 = apply_to(&tree2, &store.active("p"), &[]);
    assert!(
        applied2.sites.iter().all(|s| s.decision.is_none()),
        "no key matches exactly, so no decision applies"
    );

    // An inherited record whose key is not in its node decision's applies_to is not applied.
    let node = rule_node(&tree, "SEC-1");
    let blank = |id: &str, key: &str| Decision {
        ruling_scope: None,
        id: id.into(),
        key: key.into(),
        state: DecisionState::Confirmed,
        reason: "r".into(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "z".into(),
        decided_at: NOW.into(),
        run_id: "insp-1".into(),
        engine_version: "v".into(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    };
    let forged = vec![
        Decision {
            scope: Scope::Node(node.clone()),
            applies_to: vec![a],
            ..blank("dec-000001", &node)
        },
        Decision {
            inherited_from: Some("dec-000001".into()),
            ..blank("dec-000001.00000", &b)
        },
    ];
    let applied3 = apply_to(&tree, &forged, &[]);
    assert!(
        applied3.get(&b).and_then(|s| s.decision.as_ref()).is_none(),
        "{b:?} is not in applies_to"
    );
}

#[test]
fn moved_site_shows_the_prior_decision_and_stays_unresolved() {
    let prev = entry_of(
        "p",
        vec![row("SEC-2", "src/b.rs", 40, "run(user_input)")],
        "2026-11-02T10:00:00Z",
    );
    let next = entry_of(
        "p",
        vec![row(
            "SEC-2",
            "src/b.rs",
            41,
            "run(sanitize_badly(user_input))",
        )],
        "2026-11-03T10:00:00Z",
    );
    let old_key = prev.report.findings[0].site_key.clone();
    let new_key = next.report.findings[0].site_key.clone();
    assert_ne!(old_key, new_key);

    let store = DecisionStore::new();
    let ruled = store
        .record_site(
            "p",
            &site_req(&old_key, DecisionState::Ignored, "behind the gateway"),
            ctx("insp-1"),
        )
        .unwrap();

    // The links come the way a run writes them: match_runs, key_links.json, read back.
    let dir = tempfile::tempdir().unwrap();
    let path = match_runs(&prev.report.findings, &next.report.findings)
        .write_key_links(dir.path())
        .unwrap();
    let links = read_key_links(&path).unwrap();
    assert_eq!(links.len(), 1);

    let tree = next.report.tree.as_ref().unwrap();
    let applied = apply_to(tree, &store.active("p"), &links);
    let s = applied
        .get(&new_key)
        .expect("the moved site has a standing");
    assert!(s.decision.is_none(), "the prior decision is not applied");
    assert!(s.is_unresolved());
    let stale = s.stale.as_ref().expect("but it is shown, stale");
    assert_eq!(stale.decision_id, ruled.id);
    assert_eq!(stale.from_key, old_key);
    assert_eq!(stale.state, DecisionState::Ignored);
    assert_eq!(stale.reason, "behind the gateway");

    // Without the link the old decision is simply kept for history: nothing is shown.
    let unlinked = apply_to(tree, &store.active("p"), &[]);
    assert!(unlinked.get(&new_key).is_none());
    assert_eq!(store.list("p").len(), 1, "the old record is kept");
}

/// A decision made under a rule that was merged since is shown beside the row of the rule that
/// covers it, for the reviewer to confirm: the row's key holds the rule id, so it is a new key.
#[test]
fn a_decision_under_a_merged_rule_is_shown_on_the_row_of_the_rule_that_covers_it() {
    let (old_rule, new_rule) = ("SQL-MONEY-FLOAT-1", "ARCH-EXACT-DECIMALS-1");
    assert_eq!(camerata_rules::merged_ids::current_id(old_rule), new_rule);
    let site = |rule| row(rule, "db/a.sql", 7, "amount double precision");
    let prev = entry_of("p", vec![site(old_rule)], "2026-11-02T10:00:00Z");
    let next = entry_of("p", vec![site(new_rule)], "2026-12-22T10:00:00Z");
    let old_key = prev.report.findings[0].site_key.clone();
    let new_key = next.report.findings[0].site_key.clone();
    assert_ne!(old_key, new_key);

    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &site_req(&old_key, DecisionState::Ignored, "whole numbers only"),
            ctx("insp-1"),
        )
        .unwrap();

    let links = match_runs(&prev.report.findings, &next.report.findings).moved;
    let applied = apply_to(
        next.report.tree.as_ref().unwrap(),
        &store.active("p"),
        &links,
    );
    let s = applied
        .get(&new_key)
        .expect("the row of the covering rule has a standing");
    assert!(s.is_unresolved(), "shown, never applied silently");
    let stale = s.stale.as_ref().expect("the earlier decision is shown");
    assert_eq!(stale.from_key, old_key);
    assert_eq!(stale.reason, "whole numbers only");
}

// ── revoke ────────────────────────────────────────────────────────────────────────────────

#[test]
fn revoked_node_decision_reverts_every_inherited_record() {
    let (rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let store = DecisionStore::new();
    let (record, _) = store
        .record_node(
            "p",
            &node,
            &tree.batch_members(&node),
            &node_req(&node, DecisionState::FalsePositive, "generated code"),
            ctx("insp-1"),
        )
        .unwrap();
    assert!(store.has_active_records("p"));

    let revoked = store
        .revoke("p", &record.id, "2026-11-05T08:00:00Z")
        .unwrap();
    assert_eq!(revoked.len(), 4, "the node record and its three records");

    let all = store.list("p");
    assert_eq!(all.len(), 4, "nothing is deleted");
    assert!(
        all.iter()
            .all(|d| d.revoked_at.as_deref() == Some("2026-11-05T08:00:00Z")),
        "every record carries revoked_at"
    );
    assert!(!store.has_active_records("p"));
    let applied = apply_to(&tree, &store.active("p"), &[]);
    for f in &rows {
        assert!(
            applied.get(&f.site_key).is_none(),
            "{} reverted to Unresolved",
            f.path
        );
    }
    // A second revoke is refused and changes nothing.
    assert!(matches!(
        store.revoke("p", &record.id, "later").unwrap_err(),
        DecisionStoreError::AlreadyTakenBack(_)
    ));
}

#[test]
fn undoing_one_site_of_a_group_decision_revokes_only_its_record_and_a_site_ruling_overrides_it() {
    let (rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let a = key_at(&rows, "src/a.rs");
    let b = key_at(&rows, "src/b.rs");
    let store = DecisionStore::new();
    store
        .record_node(
            "p",
            &node,
            &tree.batch_members(&node),
            &node_req(&node, DecisionState::Confirmed, "pattern reviewed"),
            ctx("insp-1"),
        )
        .unwrap();
    let inherited_id = store
        .list("p")
        .into_iter()
        .find(|d| d.key == a && d.inherited_from.is_some())
        .unwrap()
        .id;

    // An undo of one site (the UI's revert) revokes just that site's record.
    let revoked = store.revoke("p", &inherited_id, NOW).unwrap();
    assert_eq!(revoked, vec![inherited_id]);
    let applied = apply_to(&tree, &store.active("p"), &[]);
    assert!(applied.get(&a).is_none_or(|s| s.decision.is_none()));
    assert!(
        applied.get(&b).unwrap().decision.is_some(),
        "the others stay decided"
    );
    assert!(
        applied
            .get(&a)
            .is_none_or(|s| s.new_since_decision.is_none()),
        "an undone member is not new: the node decision covered it"
    );

    // The reviewer's own ruling on one site wins over the batch; revoking it brings the batch back.
    let own = store
        .record_site(
            "p",
            &over(
                &store,
                "p",
                site_req(&b, DecisionState::Ignored, "this one is dead code"),
            ),
            ctx("insp-1"),
        )
        .unwrap();
    let applied = apply_to(&tree, &store.active("p"), &[]);
    let d = applied.get(&b).unwrap().decision.as_ref().unwrap();
    assert_eq!(d.state, DecisionState::Ignored);
    assert_eq!(d.inherited_from, None);
    store.revoke("p", &own.id, NOW).unwrap();
    let applied = apply_to(&tree, &store.active("p"), &[]);
    let d = applied.get(&b).unwrap().decision.as_ref().unwrap();
    assert_eq!(d.state, DecisionState::Confirmed);
    assert!(d.inherited_from.is_some());
}

// ── exclusions ────────────────────────────────────────────────────────────────────────────

fn node_req_except(node_id: &str, reason: &str, except: &[&str]) -> NewDecisionReq {
    NewDecisionReq {
        except: except.iter().map(|k| (*k).to_string()).collect(),
        ..node_req(node_id, DecisionState::Confirmed, reason)
    }
}

#[test]
fn an_excluded_outlier_is_not_covered() {
    let (rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let members = tree.batch_members(&node);
    let outlier = key_at(&rows, "src/b.rs");
    let store = DecisionStore::new();
    let (record, written) = store
        .record_node(
            "p",
            &node,
            &members,
            &node_req_except(&node, "the pattern holds", &[&outlier]),
            ctx("insp-1"),
        )
        .unwrap();
    assert_eq!(written, 2, "the outlier gets no record");
    assert_eq!(record.except, vec![outlier.clone()]);
    assert!(!record.applies_to.contains(&outlier));
    assert_eq!(record.applies_to.len(), 2);
    assert!(
        store.list("p").iter().all(|d| d.key != outlier),
        "no per-site record names the outlier"
    );
    let applied = apply_to(&tree, &store.active("p"), &[]);
    assert!(
        applied.get(&outlier).is_none(),
        "it stays Unresolved, with no marker"
    );
    for path in ["src/a.rs", "src/c.rs"] {
        assert!(applied
            .get(&key_at(&rows, path))
            .unwrap()
            .decision
            .is_some());
    }

    // A key that is not a member is ignored; excluding everyone leaves nothing to decide.
    let all: Vec<&str> = members.iter().map(String::as_str).collect();
    let err = store
        .record_node(
            "p",
            &node,
            &members,
            &node_req_except(&node, "r", &all),
            ctx("insp-1"),
        )
        .unwrap_err();
    assert!(matches!(err, DecisionStoreError::EmptyNode(_)));
}

#[test]
fn a_held_row_passed_in_except_stays_unresolved() {
    let (rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let held = key_at(&rows, "src/c.rs");
    let store = DecisionStore::new();
    store
        .record_node(
            "p",
            &node,
            &tree.batch_members(&node),
            &node_req_except(&node, "reviewed", &[&held]),
            ctx("insp-1"),
        )
        .unwrap();
    let applied = apply_to(&tree, &store.active("p"), &[]);
    assert!(applied.get(&held).is_none());
    assert!(!StoreDecisions::for_project(&store, "p")
        .has_decision(rows.iter().find(|f| f.site_key == held).unwrap()));
}

#[tokio::test]
async fn the_route_always_excludes_held_rows_even_when_the_caller_forgot_them() {
    let (state, app, pid) = app_with_project();
    let mut rows = three_rows();
    rows[2].captures.insert(
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found near the cited line".to_string(),
    );
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, rows, "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let node = rule_node(entry.report.tree.as_ref().unwrap(), "SEC-1");
    let held = key_at(&entry.report.findings, "src/c.rs");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::Confirmed,
            "reviewed the group",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.inherited_count, 2);
    assert_eq!(done.decision.except, vec![held.clone()]);
    assert!(state.decisions.list(&pid).iter().all(|d| d.key != held));
}

#[test]
fn revoke_leaves_excluded_members_untouched() {
    let (rows, tree) = tree_of(three_rows());
    let node = rule_node(&tree, "SEC-1");
    let b = key_at(&rows, "src/b.rs");
    let store = DecisionStore::new();
    // The reviewer rules on the outlier by itself, then decides the group without it.
    let own = store
        .record_site(
            "p",
            &site_req(&b, DecisionState::FalsePositive, "generated"),
            ctx("insp-1"),
        )
        .unwrap();
    let (record, _) = store
        .record_node(
            "p",
            &node,
            &tree.batch_members(&node),
            &node_req_except(&node, "the rest are real", &[&b]),
            ctx("insp-1"),
        )
        .unwrap();
    let revoked = store.revoke("p", &record.id, NOW).unwrap();
    assert_eq!(revoked.len(), 3, "the node record and its two records");
    let after = store.list("p");
    let mine = after.iter().find(|d| d.id == own.id).unwrap();
    assert!(
        mine.revoked_at.is_none(),
        "the excluded member's own ruling is untouched"
    );
    let applied = apply_to(&tree, &store.active("p"), &[]);
    assert_eq!(
        applied.get(&b).unwrap().decision.as_ref().unwrap().state,
        DecisionState::FalsePositive
    );
}

// ── persistence ───────────────────────────────────────────────────────────────────────────

#[test]
fn decisions_survive_a_restart_and_a_failed_write_leaves_the_mirror_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = DecisionStore::at(dir.path().join("decisions"));
    store
        .record_site(
            "proj/1",
            &site_req("k1", DecisionState::Ignored, "accepted"),
            ctx("insp-1"),
        )
        .unwrap();
    let file = store.file_for("proj/1").unwrap();
    assert!(file.exists());
    assert!(!file.with_extension("json.tmp").exists());

    let reopened = DecisionStore::at(dir.path().join("decisions"));
    assert_eq!(reopened.list("proj/1").len(), 1);
    assert_eq!(reopened.list("proj/1")[0].key, "k1");

    // A store whose directory cannot be created refuses the write and keeps its old state.
    let blocked = dir.path().join("a_file");
    std::fs::write(&blocked, "x").unwrap();
    let broken = DecisionStore::at(blocked.join("decisions"));
    let err = broken
        .record_site(
            "p",
            &site_req("k", DecisionState::Ignored, "r"),
            ctx("insp-1"),
        )
        .unwrap_err();
    assert!(matches!(err, DecisionStoreError::Persist(_)));
    assert!(broken.list("p").is_empty());

    // A file that does not parse is moved aside, not overwritten.
    std::fs::write(&file, "not json").unwrap();
    let after = DecisionStore::at(dir.path().join("decisions"));
    assert!(after.list("proj/1").is_empty());
    assert!(file.with_extension("json.corrupt").exists());
}

// ── the release gate ──────────────────────────────────────────────────────────────────────

#[test]
fn the_store_answers_the_release_gates_question() {
    let (rows, tree) = tree_of(three_rows());
    let a = &rows[0];
    let b = rows.iter().find(|f| f.path == "src/b.rs").unwrap();
    let c = rows.iter().find(|f| f.path == "src/c.rs").unwrap();
    let store = DecisionStore::new();
    store
        .record_site(
            "p",
            &site_req(&a.site_key, DecisionState::Confirmed, ""),
            ctx("insp-1"),
        )
        .unwrap();
    let node = rule_node(&tree, "SEC-1");
    let (record, _) = store
        .record_node(
            "p",
            &node,
            std::slice::from_ref(&b.site_key),
            &node_req(&node, DecisionState::Ignored, "r"),
            ctx("insp-1"),
        )
        .unwrap();

    let decisions = StoreDecisions::for_project(&store, "p");
    assert!(decisions.has_decision(a), "a site decision");
    assert!(decisions.has_decision(b), "an inherited decision");
    assert!(!decisions.has_decision(c), "an undecided row");

    // The gate's own check, fed by the store: only the undecided unverified row is refused.
    let mark = |f: &Finding| {
        let mut f = f.clone();
        f.captures.insert(
            crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
            "not found near the cited line".to_string(),
        );
        f
    };
    let problems = unverified_without_decision(&[mark(a), mark(b), mark(c)], &decisions);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].location.contains("src/c.rs"));

    // A revoked decision no longer counts.
    store.revoke("p", &record.id, NOW).unwrap();
    let after = StoreDecisions::for_project(&store, "p");
    assert!(!after.has_decision(b));
    assert!(after.has_decision(a));
}

// ── the export request's dispositions ─────────────────────────────────────────────────────

fn wire(state: &str, reason: &str, bucket: &str) -> crate::report_export::DispositionWire {
    crate::report_export::DispositionWire {
        state: state.to_string(),
        reason: reason.to_string(),
        bucket: bucket.to_string(),
        confirmed_by_client: false,
    }
}

#[test]
fn the_export_uses_the_store_and_the_request_only_while_the_store_is_empty() {
    let store = DecisionStore::new();
    let mut from_request = HashMap::new();
    from_request.insert("k1".to_string(), wire("Ignored", "from the draft", "Later"));

    // An empty store: the request's dispositions are used as they are.
    let e = effective_dispositions(&store, "p", &from_request);
    assert!(!e.from_store);
    assert_eq!(e.map, from_request);
    assert!(e.disagreements.is_empty());

    store
        .record_site(
            "p",
            &site_req("k1", DecisionState::TechDebtNow, "pull it in"),
            ctx("insp-1"),
        )
        .unwrap();
    store
        .record_site(
            "p",
            &site_req("k2", DecisionState::FalsePositive, "generated"),
            ctx("insp-1"),
        )
        .unwrap();

    // The store wins per key; the request's entry for k1 is overruled and the disagreement kept.
    let e = effective_dispositions(&store, "p", &from_request);
    assert!(e.from_store);
    assert_eq!(e.map.len(), 2);
    assert_eq!(e.map["k1"], wire("TechDebt", "pull it in", "Now"));
    assert_eq!(e.map["k2"].state, "FalsePositive");
    let keys: Vec<&str> = e.disagreements.iter().map(|d| d.key.as_str()).collect();
    assert_eq!(keys, vec!["k1"]);
    assert_eq!(e.disagreements[0].request.as_deref(), Some("Ignored"));
    assert_eq!(e.disagreements[0].store.as_deref(), Some("TechDebt"));

    // WO8: once the store holds a record, a key only the request knows does NOT count: decisions
    // come from the store alone (the fallback is gone; see
    // `decisions_come_from_the_store_only_once_it_has_records`).
    let mut partial = from_request.clone();
    partial.insert("k9".to_string(), wire("Confirmed", "", "Later"));
    partial.insert(
        "k2".to_string(),
        wire("FalsePositive", "generated", "Later"),
    );
    let e = effective_dispositions(&store, "p", &partial);
    assert_eq!(e.map.len(), 2, "k1 and k2 from the store; k9 is not used");
    assert!(!e.map.contains_key("k9"));
    assert_eq!(e.map["k1"].state, "TechDebt");
    let keys: Vec<&str> = e.disagreements.iter().map(|d| d.key.as_str()).collect();
    assert_eq!(keys, vec!["k1"], "k2 agrees; k9 is not a disagreement");

    // A key the store revoked is undecided: the request's entry for it is not used either.
    let k2 = store.list("p").into_iter().find(|d| d.key == "k2").unwrap();
    store.revoke("p", &k2.id, NOW).unwrap();
    let e = effective_dispositions(&store, "p", &partial);
    assert!(!e.map.contains_key("k2"), "{:?}", e.map);
    assert_eq!(e.map.len(), 1);
}

/// `req` from a screen that shows what `store` holds on the row.
pub(super) fn over(store: &DecisionStore, project_id: &str, req: NewDecisionReq) -> NewDecisionReq {
    let stored = store.list(project_id);
    let shown = latest_on_row(&stored, &req.key).map(|d| d.id.clone());
    NewDecisionReq {
        seen_decision: Some(shown.unwrap_or_default()),
        ..req
    }
}

#[test]
fn a_tech_debt_decision_needs_no_reason_but_ignore_and_false_positive_do() {
    let store = DecisionStore::new();
    for (state, ok) in [
        (DecisionState::TechDebtNow, true),
        (DecisionState::TechDebtLater, true),
        (DecisionState::Confirmed, true),
        (DecisionState::Ignored, false),
        (DecisionState::FalsePositive, false),
    ] {
        let req = over(&store, "p", site_req("k", state.clone(), ""));
        let r = store.record_site("p", &req, ctx("i"));
        assert_eq!(r.is_ok(), ok, "{state:?}");
    }
}

// ── the routes ────────────────────────────────────────────────────────────────────────────

pub(super) fn app_with_project() -> (AppState, axum::Router, String) {
    let state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .expect("project");
    let app = router(state.clone());
    (state, app, project.id)
}

/// Percent-encode one query value (node ids hold `:` and `/`).
fn query_value(raw: &str) -> String {
    raw.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Fill `seen_members` on a node decision the way the app does (#1215): read the node's sites
/// through the review route, every page, and send their keys. A site decision, or a body that
/// already carries a list, is returned as it came.
pub(super) async fn with_seen_members(
    app: &axum::Router,
    decisions_uri: &str,
    mut body: serde_json::Value,
) -> serde_json::Value {
    let Some(node) = body["scope"]["node"].as_str().map(str::to_string) else {
        return body;
    };
    if !body["seen_members"].is_null() {
        return body;
    }
    // The review route lists the sites of the tree's own nodes. A Fix or a place is not one of
    // them, and the app does not decide one from a list of sites: a test that decides one sends
    // the list itself.
    if node.starts_with(crate::review_tree::FIX_PREFIX)
        || node.starts_with(crate::review_tree::PLACE_PREFIX)
    {
        return body;
    }
    let base = decisions_uri.trim_end_matches("/decisions");
    let mut seen: Vec<serde_json::Value> = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut uri = format!("{base}/review/sites?node={}", query_value(&node));
        if let Some(c) = &cursor {
            uri.push_str(&format!("&cursor={}", query_value(c)));
        }
        let (status, page) = call_unfilled(app, "GET", &uri, None).await;
        if status != StatusCode::OK {
            // An unknown node: send an empty list; the route refuses the node first.
            break;
        }
        for row in page["rows"].as_array().unwrap() {
            seen.push(serde_json::json!({
                "key": row["site_key"].as_str().unwrap(),
                "held": !row["held"].is_null(),
                "decision": row["decision"]["id"].as_str().unwrap_or_default(),
                "stale": match row["decision"].is_null() {
                    true => row["stale_decision"]["id"].as_str().unwrap_or_default(),
                    false => "",
                },
            }));
        }
        match page["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => break,
        }
    }
    body["seen_members"] = serde_json::json!(seen);
    body
}

/// Fill in what an up to date screen shows on the row of a site decision or a merge (#1713): the
/// decision in force and the stale one that waits. A body that says either is returned as it came.
pub(super) async fn with_seen_decision(
    app: &axum::Router,
    decisions_uri: &str,
    mut body: serde_json::Value,
) -> serde_json::Value {
    let says = !body["seen_decision"].is_null() || !body["replaces"].is_null();
    let Some(key) = body["key"].as_str().map(str::to_string).filter(|_| !says) else {
        return body;
    };
    if !body["scope"]["node"].is_null() {
        return body;
    }
    let (_, stored) = call_unfilled(app, "GET", decisions_uri, None).await;
    let Ok(stored) = serde_json::from_value::<DecisionsResp>(stored) else {
        return body;
    };
    let live = latest_on_row(&stored.decisions, &key);
    let shown = live.filter(|d| d.state != DecisionState::EngineRestored);
    body["seen_decision"] = serde_json::json!(shown.map_or("", |d| &d.id));
    let standing = stored.standings.iter().find(|s| s.key == key);
    if let Some(stale) = standing.and_then(|s| s.stale.as_ref()) {
        body["replaces"] = serde_json::json!(stale.decision_id);
    }
    body
}

/// Fill in the rows an apply to kept rows was offered for, with the decision each has.
async fn with_offered_rows(
    app: &axum::Router,
    apply_uri: &str,
    body: Option<serde_json::Value>,
) -> serde_json::Value {
    let mut body = body.unwrap_or_else(|| serde_json::json!({}));
    let Some((decisions_uri, rest)) = apply_uri.split_once("/decisions/") else {
        return body;
    };
    if !body["seen"].is_null() {
        return body;
    }
    let id = rest.trim_end_matches("/apply-to-kept");
    let uri = format!("{decisions_uri}/decisions");
    let (_, stored) = call_unfilled(app, "GET", &uri, None).await;
    let stored: DecisionsResp = serde_json::from_value(stored).unwrap();
    let node = stored.decisions.iter().find(|d| d.id == id);
    let seen: Vec<KeptRow> = node
        .map(|n| super::seen::kept_rows(&stored.decisions, n))
        .unwrap_or_default();
    body["seen"] = serde_json::json!(seen);
    body
}

/// Send a request. A decision carries what the screen showed, read from the routes as the app reads
/// it, so a test that does not mean to be stale is not.
pub(super) async fn call(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let body = as_shown(app, method, uri, body).await;
    call_unfilled(app, method, uri, body).await
}

/// The body with what an up to date screen shows filled in, for the routes that ask for it.
pub(crate) async fn as_shown(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> Option<serde_json::Value> {
    match body {
        Some(b) if method == "POST" && uri.ends_with("/decisions") => {
            let b = with_seen_decision(app, uri, b).await;
            Some(with_seen_members(app, uri, b).await)
        }
        Some(b) if method == "POST" && uri.ends_with("/merge") => {
            let of = format!("{}/decisions", uri.trim_end_matches("/merge"));
            Some(with_seen_decision(app, &of, b).await)
        }
        b if method == "POST" && uri.ends_with("/apply-to-kept") => {
            Some(with_offered_rows(app, uri, b).await)
        }
        other => other,
    }
}

/// Send a request exactly as given.
pub(crate) async fn call_unfilled(
    app: &axum::Router,
    method: &str,
    uri: &str,
    body: Option<serde_json::Value>,
) -> (StatusCode, serde_json::Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    let body = match body {
        Some(v) => {
            builder = builder.header("content-type", "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

pub(super) fn to_json<T: serde::Serialize>(v: &T) -> serde_json::Value {
    serde_json::to_value(v).unwrap()
}

#[tokio::test]
async fn the_routes_real_json_deserialises_into_the_api_types_the_ui_uses() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, three_rows(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let tree = entry.report.tree.clone().unwrap();
    let node = rule_node(&tree, "SEC-1");
    let a = key_at(&entry.report.findings, "src/a.rs");
    let uri = format!("/api/projects/{pid}/decisions");

    // A site decision, the request built from the shared type.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &a,
            DecisionState::Ignored,
            "dead code",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let recorded: DecisionRecorded = serde_json::from_value(body).expect("DecisionRecorded");
    assert_eq!(recorded.inherited_count, 0);
    assert_eq!(recorded.decision.key, a);
    assert_eq!(recorded.decision.run_id, entry.id);

    // A node decision.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::Confirmed,
            "the pattern is real",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let node_done: DecisionRecorded = serde_json::from_value(body).expect("DecisionRecorded");
    // The reviewer decided `a` on the row itself, so the node decision leaves it with its own
    // decision (PO ruling on #611) and names it.
    assert_eq!(node_done.inherited_count, 2);
    assert_eq!(node_done.decision.kept_own, vec![a.clone()]);

    // GET: records and standings.
    let (status, body) = call(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    let got: DecisionsResp = serde_json::from_value(body).expect("DecisionsResp");
    assert_eq!(got.decisions.len(), 1 + 1 + 2);
    assert!(!got.migrated_from_draft);
    assert_eq!(got.standings.len(), 3);
    // `a` keeps the reviewer's own decision: the node decision did not change it.
    let on_a = got.standings.iter().find(|s| s.key == a).unwrap();
    assert_eq!(on_a.decision.as_ref().unwrap().inherited_from, None);
    assert_eq!(
        on_a.decision.as_ref().unwrap().state,
        DecisionState::Ignored
    );

    // Revoke the node decision.
    let (status, body) = call(
        &app,
        "POST",
        &format!("{uri}/{}/revoke", node_done.decision.id),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let revoked: RevokeResp = serde_json::from_value(body).expect("RevokeResp");
    assert_eq!(revoked.revoked.len(), 3);
    assert!(!revoked.revoked_at.is_empty());

    // Refusals share one body shape.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::TechDebtLater,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let err: DecisionError = serde_json::from_value(body).expect("DecisionError");
    assert!(!err.ok);
    assert_eq!(err.code, "reason_required");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            "rule:no-such-node",
            DecisionState::Confirmed,
            "r",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(
        serde_json::from_value::<DecisionError>(body).unwrap().code,
        "unknown_node"
    );
    let (status, _) = call(&app, "POST", &format!("{uri}/dec-999999/revoke"), None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(&app, "GET", "/api/projects/nope/decisions", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_decision_needs_an_inspection_to_be_made_against() {
    let (_state, app, pid) = app_with_project();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            "k",
            DecisionState::Confirmed,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        serde_json::from_value::<DecisionError>(body).unwrap().code,
        "no_inspection"
    );
    let (status, body) = call(&app, "GET", &format!("/api/projects/{pid}/decisions"), None).await;
    assert_eq!(status, StatusCode::OK);
    let empty: DecisionsResp = serde_json::from_value(body).unwrap();
    assert!(empty.decisions.is_empty() && empty.standings.is_empty());
}

#[tokio::test]
async fn the_standings_route_shows_a_moved_site_stale_against_the_run_it_was_decided_on() {
    let (state, app, pid) = app_with_project();
    let first = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![row("SEC-2", "src/b.rs", 40, "run(user_input)")],
                "2026-11-02T10:00:00Z",
            ),
        ))
        .unwrap();
    let old_key = first.report.findings[0].site_key.clone();
    let uri = format!("/api/projects/{pid}/decisions");
    let (status, _) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &old_key,
            DecisionState::Ignored,
            "behind the gateway",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The rerun: the same site, edited a line away, and a second inspection after it.
    let second = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![row(
                    "SEC-2",
                    "src/b.rs",
                    41,
                    "run(sanitize_badly(user_input))",
                )],
                "2026-11-03T10:00:00Z",
            ),
        ))
        .unwrap();
    let new_key = second.report.findings[0].site_key.clone();
    let third = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![row(
                    "SEC-2",
                    "src/b.rs",
                    44,
                    "run(sanitize_badly(user_input))",
                )],
                "2026-11-04T10:00:00Z",
            ),
        ))
        .unwrap();
    // The third run's site has the second run's key; the decision was made on the first run.
    assert_eq!(third.report.findings[0].site_key, new_key);

    let (_, body) = call(&app, "GET", &uri, None).await;
    let got: DecisionsResp = serde_json::from_value(body).unwrap();
    let s = got.standings.iter().find(|s| s.key == new_key).unwrap();
    assert!(s.decision.is_none());
    assert_eq!(s.stale.as_ref().unwrap().from_key, old_key);
    assert_eq!(s.stale.as_ref().unwrap().reason, "behind the gateway");
}

/// A row that moved in every run and was ruled in two of them: the ruling made last waits on it,
/// whichever run links it first.
#[tokio::test]
async fn a_moved_row_shows_the_decision_that_was_made_last() {
    let (state, app, pid) = app_with_project();
    let uri = format!("/api/projects/{pid}/decisions");
    let inspect = |day: usize, line: usize, snippet: &str| {
        let at = format!("2026-11-0{day}T10:00:00Z");
        let entry = entry_of(&pid, vec![row("SEC-2", "src/b.rs", line, snippet)], &at);
        let entry = crate::export_rules::test_support::with_bundled_rules(&state, entry);
        state.inspections.append(entry).unwrap()
    };
    let mut ruled = Vec::new();
    for (day, reason) in [(2, "behind the gateway"), (3, "the input is checked")] {
        let run = inspect(day, 38 + day, &format!("run(shape_{day})"));
        let key = run.report.findings[0].site_key.clone();
        let rule = site_req(&key, DecisionState::Ignored, reason);
        let body = to_json(&PostDecisionsReq::Decide(Box::new(rule)));
        let (status, _) = call(&app, "POST", &uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK);
        ruled.push(key);
    }
    let last = inspect(4, 42, "run(shape_4)");
    let key = &last.report.findings[0].site_key;
    let (_, body) = call(&app, "GET", &uri, None).await;
    let got: DecisionsResp = serde_json::from_value(body).unwrap();
    let standing = got.standings.iter().find(|s| s.key == *key).unwrap();
    let stale = standing.stale.as_ref().unwrap();
    assert_eq!(stale.reason, "the input is checked");
    assert_eq!(stale.from_key, ruled[1]);
    // Every reader says the same one, and where that one stood.
    let waiting = crate::kept_review::stale_waiting_on(&state, &pid, &last.id, key);
    assert_eq!(waiting.as_ref(), Some(&stale.decision_id));
    let shown = crate::kept_review::review(&state, &pid, &last.id).unwrap();
    let page = shown.compose(|c| c.sites_page("rule:SEC-2", None, 500).unwrap());
    let moved = page.rows[0].moved_from.as_ref().unwrap();
    assert_eq!((&moved.key, moved.line), (&ruled[1], Some(41)));
}

#[tokio::test]
async fn draft_dispositions_migrate_once_and_the_draft_is_blanked() {
    let (state, app, pid) = app_with_project();
    let rows = vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-3", "src/c.rs", 30, "eval(x)"),
    ];
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, rows.clone(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let key_of = |path: &str| key_at(&entry.report.findings, path);

    // The draft as the UI saved it before the site key: dispositions under the line-based key.
    let old = |f: &Finding| legacy_finding_key(f);
    let dispositions = serde_json::json!({
        old(&rows[0]): { "state": "Ignored", "reason": "test fixture", "bucket": "Later" },
        old(&rows[1]): {
            "state": "TechDebt", "reason": "", "bucket": "Now",
            "decided_at": "2026-10-01T09:00:00Z"
        },
        "acme/app\u{0}GONE-1\u{0}src/gone.rs\u{0}9\u{0}old()": {
            "state": "FalsePositive", "reason": "was generated", "bucket": "Later"
        },
        old(&rows[2]): { "state": "Unresolved", "reason": "", "bucket": "Later" },
    });
    state.draft.save(
        &pid,
        serde_json::json!({
            "scan": { "repos": ["acme/app"] },
            "viewed_repo": "acme/app",
            "dispositions": dispositions,
        }),
    );

    let uri = format!("/api/projects/{pid}/decisions");
    let request: MigrateDraftReq = serde_json::from_value(
        serde_json::json!({"migrated_from_draft": true, "dispositions": dispositions}),
    )
    .unwrap();
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Migrate(request.clone()))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let outcome: MigrationOutcome = serde_json::from_value(body).unwrap();
    assert!(!outcome.already_migrated);
    assert_eq!(outcome.migrated, 3, "two matched rows and one gone row");
    assert_eq!(outcome.unmatched.len(), 1);
    assert_eq!(outcome.skipped, 1, "the Unresolved entry is not a decision");
    assert_eq!(outcome.dispositions.len(), 2, "by current site key");
    assert_eq!(outcome.dispositions[&key_of("src/a.rs")].state, "Ignored");

    // The records, keyed by the current site keys.
    let stored = state.decisions.list(&pid);
    assert_eq!(stored.len(), 3);
    let a = stored.iter().find(|d| d.key == key_of("src/a.rs")).unwrap();
    assert_eq!(a.state, DecisionState::Ignored);
    assert_eq!(a.reason, "test fixture");
    assert_eq!(a.scope, Scope::Site);
    assert_eq!(a.inherited_from, None);
    assert_eq!(a.decided_by, MIGRATED_BY);
    assert_eq!(a.run_id, entry.id);
    let b = stored.iter().find(|d| d.key == key_of("src/b.rs")).unwrap();
    assert_eq!(b.state, DecisionState::TechDebtNow);
    // A draft that kept the time of the decision keeps it through the migration (#559); one that
    // did not is stamped now and is recorded as undated.
    assert_eq!(b.decided_at, "2026-10-01T09:00:00Z");
    assert_ne!(a.decided_at, "2026-10-01T09:00:00Z");
    let gone = stored
        .iter()
        .find(|d| d.key.contains("GONE-1"))
        .expect("a gone row's disposition is kept under its old key");
    assert_eq!(gone.state, DecisionState::FalsePositive);
    assert!(state.decisions.migrated_from_draft_at(&pid).is_some());

    // The draft is blanked: the dispositions are gone, the rest of it is untouched.
    let draft = state.draft.load(&pid).unwrap();
    assert_eq!(draft["dispositions"], serde_json::json!({}));
    assert_eq!(draft["viewed_repo"], "acme/app");
    assert_eq!(draft["scan"]["repos"][0], "acme/app");

    // Once: a second migration writes nothing, even with the draft re-filled.
    state.draft.save(
        &pid,
        serde_json::json!({ "dispositions": dispositions, "viewed_repo": "acme/app" }),
    );
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Migrate(request))),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let again: MigrationOutcome = serde_json::from_value(body).unwrap();
    assert!(again.already_migrated);
    assert_eq!(again.migrated, 0);
    assert_eq!(state.decisions.list(&pid).len(), 3, "nothing was written");
    // The draft now carries the UI's not-yet-stored changes, so a repeat never touches it.
    assert_eq!(
        state.draft.load(&pid).unwrap()["dispositions"],
        dispositions
    );

    // A migration of nothing still marks the project migrated, so the UI asks once, but only
    // once there are scan rows (without them it is refused like any other).
    let (state3, app3, pid3) = app_with_project();
    let empty = serde_json::json!({"migrated_from_draft": true, "dispositions": {}});
    let uri3 = format!("/api/projects/{pid3}/decisions");
    let (status, _) = call(&app3, "POST", &uri3, Some(empty.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT);
    state3
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state3,
            entry_of(&pid3, rows.clone(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let (status, body) = call(&app3, "POST", &uri3, Some(empty)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(state3.decisions.migrated_from_draft_at(&pid3).is_some());
    assert!(state3.decisions.list(&pid3).is_empty());

    // A draft key that is already a site key (saved after the site key existed) migrates too.
    let (state2, app2, pid2) = app_with_project();
    let entry2 = state2
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state2,
            entry_of(&pid2, rows.clone(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let site_keyed = serde_json::json!({
        key_at(&entry2.report.findings, "src/a.rs"): {
            "state": "Confirmed", "reason": "", "bucket": "Later"
        }
    });
    let (_, body) = call(
        &app2,
        "POST",
        &format!("/api/projects/{pid2}/decisions"),
        Some(serde_json::json!({"migrated_from_draft": true, "dispositions": site_keyed})),
    )
    .await;
    let outcome: MigrationOutcome = serde_json::from_value(body).unwrap();
    assert_eq!(outcome.migrated, 1);
    assert!(outcome.unmatched.is_empty());
    assert_eq!(
        state2.decisions.list(&pid2)[0].key,
        key_at(&entry2.report.findings, "src/a.rs")
    );
}

// ── the write-through bridge, driven against the real routes ───────────────────────────────

mod bridge {
    use super::*;
    use camerata_ui_core::decisions::{
        dispositions_from_decisions, overlay_pending, BridgeOp, DecisionBridge,
    };
    use camerata_ui_core::triage::{Disposition, TechDebtBucket, TriageState};

    fn disp(state: TriageState, reason: &str) -> Disposition {
        Disposition {
            state,
            reason: reason.to_string(),
            bucket: TechDebtBucket::Later,
        }
    }

    /// What the UI's executor does with the bridge's plan, against the real routes. With
    /// `offline` set no request is made, as when the server cannot be reached.
    async fn drive(
        app: &axum::Router,
        pid: &str,
        bridge: &mut DecisionBridge,
        desired: &HashMap<String, Disposition>,
        offline: bool,
    ) {
        let uri = format!("/api/projects/{pid}/decisions");
        for op in bridge.next_ops(desired) {
            if offline {
                return;
            }
            match op {
                BridgeOp::Post {
                    key,
                    disposition,
                    request,
                } => {
                    let (status, body) = call(
                        app,
                        "POST",
                        &uri,
                        Some(to_json(&PostDecisionsReq::Decide(request))),
                    )
                    .await;
                    if status != StatusCode::OK {
                        return;
                    }
                    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
                    bridge.ack_post(&key, disposition, done.decision.id);
                }
                BridgeOp::Revoke { key, decision_ids } => {
                    for id in &decision_ids {
                        let (status, _) =
                            call(app, "POST", &format!("{uri}/{id}/revoke"), None).await;
                        // Already gone counts as done.
                        assert!(
                            matches!(
                                status,
                                StatusCode::OK | StatusCode::NOT_FOUND | StatusCode::CONFLICT
                            ),
                            "{status}"
                        );
                    }
                    bridge.ack_revoke(&key, &decision_ids);
                }
            }
        }
    }

    async fn stored(app: &axum::Router, pid: &str) -> DecisionsResp {
        let (status, body) =
            call(app, "GET", &format!("/api/projects/{pid}/decisions"), None).await;
        assert_eq!(status, StatusCode::OK);
        serde_json::from_value(body).unwrap()
    }

    /// A project with an inspection, a file-backed decision store and the migration already run.
    async fn migrated_project(
        dir: &std::path::Path,
    ) -> (AppState, axum::Router, String, InspectionEntry) {
        let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
        state.decisions = DecisionStore::at(dir.join("decisions"));
        let project = state
            .projects
            .create("Acme", vec!["acme/app".to_string()])
            .unwrap();
        let entry = state
            .inspections
            .append(crate::export_rules::test_support::with_bundled_rules(
                &state,
                entry_of(&project.id, three_rows(), "2026-11-02T10:00:00Z"),
            ))
            .unwrap();
        let app = router(state.clone());
        let (status, _) = call(
            &app,
            "POST",
            &format!("/api/projects/{}/decisions", project.id),
            Some(serde_json::json!({"migrated_from_draft": true, "dispositions": {}})),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        (state, app, project.id, entry)
    }

    #[tokio::test]
    async fn a_disposition_made_in_the_ui_after_migration_reaches_the_store_and_survives_a_restart()
    {
        let dir = tempfile::tempdir().unwrap();
        let (_state, app, pid, entry) = migrated_project(dir.path()).await;
        let a = key_at(&entry.report.findings, "src/a.rs");
        let b = key_at(&entry.report.findings, "src/b.rs");

        let mut bridge = DecisionBridge::from_decisions(&stored(&app, &pid).await.decisions);
        let mut screen = HashMap::new();
        screen.insert(a.clone(), disp(TriageState::Ignored, "dead code"));
        screen.insert(b.clone(), disp(TriageState::Confirmed, ""));
        drive(&app, &pid, &mut bridge, &screen, false).await;
        assert!(bridge.pending(&screen).is_empty(), "everything was stored");

        // Then a reason edit.
        screen.insert(a.clone(), disp(TriageState::Ignored, "dead code since v2"));
        drive(&app, &pid, &mut bridge, &screen, false).await;

        // A restart: a new store over the same directory knows both.
        let reopened = DecisionStore::at(dir.path().join("decisions"));
        let shown = dispositions_from_decisions(&reopened.list(&pid));
        assert_eq!(shown, screen);
        // And the export reads them from the store with an empty request.
        let e = effective_dispositions(&reopened, &pid, &HashMap::new());
        assert_eq!(e.map[&a].state, "Ignored");
        assert_eq!(e.map[&a].reason, "dead code since v2");
        assert_eq!(e.map[&b].state, "Confirmed");
    }

    #[tokio::test]
    async fn a_failed_post_keeps_the_change_in_the_draft_and_it_is_stored_on_the_next_load() {
        let dir = tempfile::tempdir().unwrap();
        let (state, app, pid, entry) = migrated_project(dir.path()).await;
        let a = key_at(&entry.report.findings, "src/a.rs");

        let mut bridge = DecisionBridge::from_decisions(&stored(&app, &pid).await.decisions);
        let mut screen = HashMap::new();
        screen.insert(a.clone(), disp(TriageState::FalsePositive, "generated"));
        drive(&app, &pid, &mut bridge, &screen, true).await;
        assert!(
            state.decisions.list(&pid).is_empty(),
            "nothing reached the store"
        );

        // The draft keeps exactly the unstored change.
        let pending = bridge.pending(&screen);
        assert_eq!(pending.len(), 1);
        state.draft.save(
            &pid,
            serde_json::json!({ "dispositions": serde_json::to_value(&pending).unwrap() }),
        );

        // The next load: the draft's pending changes go over what the store holds, the bridge
        // plans the same post, and this time it is stored.
        let draft = state.draft.load(&pid).unwrap();
        let from_draft: HashMap<String, Disposition> =
            serde_json::from_value(draft["dispositions"].clone()).unwrap();
        let decisions = stored(&app, &pid).await.decisions;
        let shown = overlay_pending(dispositions_from_decisions(&decisions), &from_draft);
        assert_eq!(shown[&a].state, TriageState::FalsePositive);
        let mut bridge = DecisionBridge::from_decisions(&decisions);
        drive(&app, &pid, &mut bridge, &shown, false).await;
        let live = state.decisions.active(&pid);
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].key, a);
        assert_eq!(live[0].state, DecisionState::FalsePositive);
        assert!(bridge.pending(&shown).is_empty());
    }

    #[tokio::test]
    async fn an_undo_revokes() {
        let dir = tempfile::tempdir().unwrap();
        let (state, app, pid, entry) = migrated_project(dir.path()).await;
        let a = key_at(&entry.report.findings, "src/a.rs");
        let b = key_at(&entry.report.findings, "src/b.rs");
        let c = key_at(&entry.report.findings, "src/c.rs");
        let node = rule_node(entry.report.tree.as_ref().unwrap(), "SEC-1");

        // A group decision covers all three, then the reviewer rules on a by itself.
        let (status, _) = call(
            &app,
            "POST",
            &format!("/api/projects/{pid}/decisions"),
            Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
                &node,
                DecisionState::Confirmed,
                "group reviewed",
            ))))),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let mut bridge = DecisionBridge::from_decisions(&stored(&app, &pid).await.decisions);
        let mut screen = dispositions_from_decisions(&stored(&app, &pid).await.decisions);
        assert_eq!(screen.len(), 3);
        screen.insert(a.clone(), disp(TriageState::Ignored, "own ruling"));
        drive(&app, &pid, &mut bridge, &screen, false).await;

        // Undo a (two live records: the group's and its own) and b (the group's only).
        screen.remove(&a);
        screen.insert(b.clone(), Disposition::default());
        drive(&app, &pid, &mut bridge, &screen, false).await;

        let shown = dispositions_from_decisions(&state.decisions.list(&pid));
        assert!(!shown.contains_key(&a), "a is Unresolved in the store too");
        assert!(!shown.contains_key(&b));
        assert_eq!(shown[&c].state, TriageState::Confirmed, "c is untouched");
        let all = state.decisions.list(&pid);
        let node_record = all.iter().find(|d| d.is_node_record()).unwrap();
        assert!(node_record.is_active(), "the group decision itself stands");
        assert!(bridge.pending(&screen).is_empty());
    }
}

// ── stamps, and a migration with nothing to translate through ──────────────────────────────

#[tokio::test]
async fn a_change_made_on_run_a_and_flushed_after_run_b_carries_run_a_and_shows_stale_against_b() {
    let (state, app, pid) = app_with_project();
    let run_a = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![row("SEC-2", "src/b.rs", 40, "run(user_input)")],
                "2026-11-02T10:00:00Z",
            ),
        ))
        .unwrap();
    let old_key = run_a.report.findings[0].site_key.clone();
    // The site moves in run B (the code beside it was edited).
    let run_b = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![row(
                    "SEC-2",
                    "src/b.rs",
                    41,
                    "run(sanitize_badly(user_input))",
                )],
                "2026-11-03T10:00:00Z",
            ),
        ))
        .unwrap();
    let new_key = run_b.report.findings[0].site_key.clone();

    // The reviewer decided on run A; the queue flushes after run B exists.
    let mut req = site_req(&old_key, DecisionState::Ignored, "behind the gateway");
    req.run_id = run_a.id.clone();
    req.decided_at = "2026-11-02T11:00:00Z".to_string();
    let uri = format!("/api/projects/{pid}/decisions");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req)))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(
        done.decision.run_id, run_a.id,
        "stamped with the run it was decided on"
    );
    assert_eq!(done.decision.decided_at, "2026-11-02T11:00:00Z");

    let (_, body) = call(&app, "GET", &uri, None).await;
    let got: DecisionsResp = serde_json::from_value(body).unwrap();
    assert_eq!(got.latest_run_id, run_b.id);
    let s = got
        .standings
        .iter()
        .find(|s| s.key == new_key)
        .expect("the moved site");
    assert!(s.decision.is_none());
    assert_eq!(s.stale.as_ref().expect("stale against B").from_key, old_key);

    // A blank stamp still means the latest run, and a decided_at that is not a time is not kept.
    let mut plain = site_req("k-plain", DecisionState::Confirmed, "");
    plain.decided_at = "yesterday".to_string();
    let (_, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(plain)))),
    )
    .await;
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.decision.run_id, run_b.id);
    assert_ne!(done.decision.decided_at, "yesterday");
}

#[tokio::test]
async fn a_migration_with_no_scan_rows_stores_nothing_and_leaves_the_draft_untouched() {
    let (state, app, pid) = app_with_project();
    // No inspection: there are no rows to translate the old keys through.
    let dispositions = serde_json::json!({
        "acme/app\u{0}SEC-1\u{0}src/a.rs\u{0}10\u{0}x()": {
            "state": "Ignored", "reason": "fixture", "bucket": "Later"
        }
    });
    let draft = serde_json::json!({ "viewed_repo": "acme/app", "dispositions": dispositions });
    state.draft.save(&pid, draft.clone());
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(serde_json::json!({"migrated_from_draft": true, "dispositions": dispositions})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        serde_json::from_value::<DecisionError>(body).unwrap().code,
        "no_rows"
    );
    assert!(state.decisions.list(&pid).is_empty(), "nothing was stored");
    assert!(
        state.decisions.migrated_from_draft_at(&pid).is_none(),
        "and it is not marked done"
    );
    assert_eq!(
        state.draft.load(&pid).unwrap(),
        draft,
        "the draft is untouched"
    );

    // Once rows exist the same request migrates.
    state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(
                &pid,
                vec![row("SEC-1", "src/a.rs", 10, "x()")],
                "2026-11-02T10:00:00Z",
            ),
        ))
        .unwrap();
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(serde_json::json!({"migrated_from_draft": true, "dispositions": dispositions})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let outcome: MigrationOutcome = serde_json::from_value(body).unwrap();
    assert_eq!(outcome.migrated, 1);
    assert!(outcome.unmatched.is_empty());
    assert_eq!(
        state.draft.load(&pid).unwrap()["dispositions"],
        serde_json::json!({})
    );
}

// ── discarded rows ────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_decision_for_a_discarded_rows_key_is_stored_and_read_back() {
    let (state, app, pid) = app_with_project();
    // The engine threw one row out and kept it (M4); the rows of the tree are the kept ones.
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = three_rows();
    report.discarded = vec![row("AI-PLACEHOLDER", "src/junk.rs", 3, "x")];
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            InspectionEntry::from_report(&pid, report, InspectionKind::Full),
        ))
        .unwrap();
    let discarded = &entry.report.discarded[0];
    assert!(
        !discarded.site_key.is_empty(),
        "a discarded row has a site key"
    );
    // A12 changed this: the tree holds the thrown-out rows too, each in its category's
    // thrown-out node, so that every row of a report is in exactly one node.
    let owners: Vec<&str> = entry
        .report
        .tree
        .as_ref()
        .unwrap()
        .nodes
        .iter()
        .filter(|n| n.members.contains(&discarded.site_key))
        .map(|n| n.id.as_str())
        .collect();
    assert_eq!(owners.len(), 1, "and is a member of exactly one node");
    assert!(
        crate::review_tree::is_thrown_out_id(owners[0]),
        "the thrown-out node: {owners:?}"
    );

    // A row the engine threw out takes only the decisions that settle it (WO16c): a ruling that
    // says the finding is real, with the row still out of every package, is refused.
    let uri = format!("/api/projects/{pid}/decisions");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &discarded.site_key,
            DecisionState::Confirmed,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["code"], "thrown_out_decision");
    // The throw-out confirmed right (a false positive) is stored under that key.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &discarded.site_key,
            DecisionState::FalsePositive,
            "rightly thrown out",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (_, body) = call(&app, "GET", &uri, None).await;
    let got: DecisionsResp = serde_json::from_value(body).unwrap();
    let stored = got
        .decisions
        .iter()
        .find(|d| d.key == discarded.site_key)
        .expect("read back");
    assert_eq!(stored.state, DecisionState::FalsePositive);
    assert!(stored.is_active());
    // The store answers the gate's question for the discarded row too.
    assert!(StoreDecisions::for_project(&state.decisions, &pid).has_decision(discarded));
}

// ── holds and a corrupt store ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_node_decision_over_a_group_with_a_junk_row_leaves_that_row_unresolved_and_excluded() {
    let (state, app, pid) = app_with_project();
    let mut rows = three_rows();
    // Real junk text (a refusal): the seal marks it, and the one hold function reads the sealed
    // report, so a mark planted on the raw row alone would not count.
    rows[1].detail = "A title \u{2014} I cannot say.".to_string();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, rows, "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let node = rule_node(entry.report.tree.as_ref().unwrap(), "SEC-1");
    let junk = key_at(&entry.report.findings, "src/b.rs");
    let (status, body) = call(
        &app,
        "POST",
        &format!("/api/projects/{pid}/decisions"),
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::Confirmed,
            "reviewed the group",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.inherited_count, 2, "the junk row gets no record");
    assert_eq!(done.decision.except, vec![junk.clone()]);
    assert!(state.decisions.list(&pid).iter().all(|d| d.key != junk));
    let junk_row = entry
        .report
        .findings
        .iter()
        .find(|f| f.site_key == junk)
        .unwrap();
    assert!(
        !StoreDecisions::for_project(&state.decisions, &pid).has_decision(junk_row),
        "the junk text does not ship as decided"
    );
}

#[tokio::test]
async fn a_corrupt_decision_file_answers_503_keeps_the_file_and_is_never_replaced_by_an_empty_store(
) {
    let dir = tempfile::tempdir().unwrap();
    let decisions_dir = dir.path().join("decisions");
    // A project with decisions, then its file is damaged.
    let mut state = AppState::new(Arc::new(InMemoryStoryStore::new()));
    state.decisions = DecisionStore::at(decisions_dir.clone());
    let project = state
        .projects
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap();
    let pid = project.id;
    state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, three_rows(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    state
        .decisions
        .record_site(
            &pid,
            &site_req("k1", DecisionState::Ignored, "kept"),
            ctx("insp-1"),
        )
        .unwrap();
    let file = state.decisions.file_for(&pid).unwrap();
    std::fs::write(&file, "{ this is not json").unwrap();

    // A restart finds it corrupt.
    state.decisions = DecisionStore::at(decisions_dir);
    let app = router(state.clone());
    let uri = format!("/api/projects/{pid}/decisions");
    let (status, body) = call(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(
        serde_json::from_value::<DecisionError>(body).unwrap().code,
        "store_corrupt"
    );
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            "k2",
            DecisionState::Confirmed,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    let (status, _) = call(&app, "POST", &format!("{uri}/dec-000001/revoke"), None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    // The migration is not run over it either.
    let (status, _) = call(
        &app,
        "POST",
        &uri,
        Some(serde_json::json!({"migrated_from_draft": true, "dispositions": {}})),
    )
    .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    // The damaged file is kept aside, nothing new was written over it, and a direct write to
    // the store is refused too.
    assert!(file.with_extension("json.corrupt").exists());
    assert_eq!(
        std::fs::read_to_string(file.with_extension("json.corrupt")).unwrap(),
        "{ this is not json"
    );
    assert!(!file.exists(), "no empty store was created over it");
    assert!(matches!(
        state
            .decisions
            .record_site(
                &pid,
                &site_req("k3", DecisionState::Confirmed, ""),
                ctx("i")
            )
            .unwrap_err(),
        DecisionStoreError::Corrupt
    ));
    // Another project is unaffected.
    assert!(!state.decisions.is_corrupt("some-other-project"));
}

// ── place decisions (D2, R-6c) ────────────────────────────────────────────────────────────

/// Four rules at one line (a critical carrier, a high, a medium and a low) and a row elsewhere.
fn place_rows() -> Vec<Finding> {
    let mut rows = vec![
        row("SEC-A", "src/p.rs", 7, "let key = SECRET;"),
        row("SEC-B", "src/p.rs", 7, "let key = SECRET;"),
        row("SEC-C", "src/p.rs", 7, "let key = SECRET;"),
        row("SEC-D", "src/p.rs", 7, "let key = SECRET;"),
        row("SEC-E", "src/q.rs", 2, "let other = 1;"),
    ];
    rows[0].severity = "critical".to_string();
    rows[1].severity = "high".to_string();
    rows[2].severity = "medium".to_string();
    rows[3].severity = "low".to_string();
    rows
}

fn place_id_of_tree(tree: &ReviewTree) -> String {
    assert_eq!(tree.places.len(), 1, "{:?}", tree.places);
    tree.places[0].node_id()
}

#[tokio::test]
async fn a_place_decision_writes_the_node_record_and_one_site_record_per_rule_it_covers() {
    let (state, app, pid) = app_with_project();
    let mut rows = place_rows();
    // A major row (critical or high, #1133) is kept out of a batch (the release gate wants it
    // decided in person), and this test is about what a place decision covers, so the carrier is
    // a medium and the rest are low.
    rows[0].severity = "medium".to_string();
    rows[1].severity = "low".to_string();
    rows[2].severity = "low".to_string();
    // SEC-C is held (its quoted evidence is not verified): a batch leaves it for a ruling by name.
    rows[2].captures.insert(
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE.to_string(),
        "not found near the cited line".to_string(),
    );
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, rows, "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let tree = entry.report.tree.as_ref().unwrap();
    let place = place_id_of_tree(tree);
    let key_of_rule = |rule: &str| {
        entry
            .report
            .findings
            .iter()
            .find(|f| f.rule_id == rule)
            .unwrap()
            .site_key
            .clone()
    };
    let (carrier, held, unticked, covered_too) = (
        key_of_rule("SEC-A"),
        key_of_rule("SEC-C"),
        key_of_rule("SEC-D"),
        key_of_rule("SEC-B"),
    );
    assert_eq!(tree.places[0].carrier, carrier);

    // Tech debt without a reason is refused: a place with carried rules is a batch.
    let uri = format!("/api/projects/{pid}/decisions");
    let (status, _) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req_seen(
            super::wo8_tests::reviewed_seen_members(&state, &pid, &place),
            &place,
            DecisionState::TechDebtLater,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    let mut req = node_req_seen(
        super::wo8_tests::reviewed_seen_members(&state, &pid, &place),
        &place,
        DecisionState::Confirmed,
        "one secret, four rules",
    );
    req.except = vec![unticked.clone()];
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(req)))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let done: DecisionRecorded = serde_json::from_value(body).unwrap();
    assert_eq!(done.inherited_count, 2, "{:?}", done.decision);
    let mut want = vec![carrier.clone(), covered_too.clone()];
    want.sort();
    assert_eq!(done.decision.applies_to, want);
    assert!(done.decision.except.contains(&held));
    assert!(done.decision.except.contains(&unticked));

    let all = state.decisions.list(&pid);
    assert_eq!(all.iter().filter(|d| d.is_node_record()).count(), 1);
    for key in [&carrier, &covered_too] {
        let site = all.iter().find(|d| &d.key == key).expect("a site record");
        assert_eq!(
            site.inherited_from.as_deref(),
            Some(done.decision.id.as_str())
        );
        assert_eq!(site.reason, "one secret, four rules");
    }
    assert!(all.iter().all(|d| d.key != held && d.key != unticked));

    // The release gate's group check finds no gap.
    let (_, reviewed) = crate::edits::routes::review_of(&state, &pid, &entry);
    let records = crate::report_export::decisions_file::decision_rows(&reviewed);
    assert!(
        crate::release_gate::held::group_decision_gaps(&records).is_empty(),
        "{records:?}"
    );
    // A merge is never a place decision.
    let mut merge = node_req_seen(
        super::wo8_tests::reviewed_seen_members(&state, &pid, &place),
        &place,
        DecisionState::MergedInto(carrier.clone()),
        "same thing",
    );
    merge.key = String::new();
    let (status, _) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(merge)))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}

#[test]
fn a_rule_decided_alone_after_the_place_wins_and_revoking_it_brings_the_place_record_back() {
    let (rows, tree) = tree_of(place_rows());
    let place = place_id_of_tree(&tree);
    let carried = rows.iter().find(|f| f.rule_id == "SEC-B").unwrap();
    let store = DecisionStore::new();
    store
        .record_node(
            "p",
            &place,
            &tree.batch_members(&place),
            &node_req(&place, DecisionState::Confirmed, "one secret"),
            ctx("insp-1"),
        )
        .unwrap();
    let own = store
        .record_site(
            "p",
            &over(
                &store,
                "p",
                site_req(
                    &carried.site_key,
                    DecisionState::FalsePositive,
                    "this rule is wrong here",
                ),
            ),
            ctx("insp-1"),
        )
        .unwrap();
    let applied = apply_to(&tree, &store.active("p"), &[]);
    let d = applied
        .get(&carried.site_key)
        .unwrap()
        .decision
        .as_ref()
        .unwrap();
    assert_eq!(d.state, DecisionState::FalsePositive);
    assert_eq!(d.inherited_from, None);
    // The other rules at the place keep the place's decision.
    let other = rows.iter().find(|f| f.rule_id == "SEC-A").unwrap();
    let d = applied
        .get(&other.site_key)
        .unwrap()
        .decision
        .as_ref()
        .unwrap();
    assert_eq!(d.state, DecisionState::Confirmed);

    store.revoke("p", &own.id, NOW).unwrap();
    let applied = apply_to(&tree, &store.active("p"), &[]);
    let d = applied
        .get(&carried.site_key)
        .unwrap()
        .decision
        .as_ref()
        .unwrap();
    assert_eq!(d.state, DecisionState::Confirmed);
    assert!(d.inherited_from.is_some());
}

#[test]
fn a_new_rule_at_a_decided_place_is_new_since_the_decision() {
    let (rows1, tree1) = tree_of(place_rows());
    let place = place_id_of_tree(&tree1);
    let store = DecisionStore::new();
    let (record, _) = store
        .record_node(
            "p",
            &place,
            &tree1.batch_members(&place),
            &node_req(&place, DecisionState::Confirmed, "one secret"),
            ctx("insp-1"),
        )
        .unwrap();
    // The rerun finds the same rows and a fifth rule at the same line.
    let mut again = place_rows();
    again.push(row("SEC-F", "src/p.rs", 7, "let key = SECRET;"));
    let (rows2, tree2) = tree_of(again);
    assert_eq!(
        place_id_of_tree(&tree2),
        place,
        "the place id survives the new rule"
    );
    let applied = apply_to(&tree2, &store.active("p"), &[]);
    for f in rows1.iter().filter(|f| f.path == "src/p.rs") {
        let s = applied.get(&f.site_key).expect("decided");
        assert!(s.decision.is_some() && s.new_since_decision.is_none());
    }
    let new_key = rows2
        .iter()
        .find(|f| f.rule_id == "SEC-F")
        .unwrap()
        .site_key
        .clone();
    let s = applied.get(&new_key).expect("a standing");
    assert!(s.is_unresolved());
    let marker = s.new_since_decision.as_ref().expect("new since decision");
    assert_eq!(
        (marker.decision_id.as_str(), marker.node_id.as_str()),
        (record.id.as_str(), place.as_str())
    );
}

// ── ruling out a row the engine flagged needs a reason ────────────────────────────────────

/// Three rows of one rule in three files, the first two flagged "possible false positive" (test
/// code), the third not. The flag is checked here, so the tests cannot drift from the rule.
fn two_flagged_one_plain() -> Vec<Finding> {
    let mut rows = vec![
        row("SEC-NO-RAW-SQL-CONCAT-1", "src/a.rs", 10, "let a = 1;"),
        row("SEC-NO-RAW-SQL-CONCAT-1", "src/b.rs", 20, "let b = 2;"),
        row("SEC-NO-RAW-SQL-CONCAT-1", "src/c.rs", 30, "let c = 3;"),
    ];
    rows[0].in_test = true;
    rows[1].in_test = true;
    let index = crate::possible_false_positive::FpIndex::new(&rows);
    assert!(index.of(&rows[0]).is_some() && index.of(&rows[1]).is_some());
    assert!(index.of(&rows[2]).is_none());
    rows
}

#[tokio::test]
async fn ruling_out_a_flagged_row_without_a_reason_is_refused_and_with_one_is_kept() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, two_flagged_one_plain(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let flagged = key_at(&entry.report.findings, "src/a.rs");
    let plain = key_at(&entry.report.findings, "src/c.rs");
    let uri = format!("/api/projects/{pid}/decisions");

    for blank in ["", "   "] {
        let (status, body) = call(
            &app,
            "POST",
            &uri,
            Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
                &flagged,
                DecisionState::FalsePositive,
                blank,
            ))))),
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
        assert_eq!(body["code"], "reason_required");
    }
    assert!(state.decisions.active(&pid).is_empty(), "nothing was kept");

    // The same refusal for a row the engine did not flag: Ruled out always needs a reason.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &plain,
            DecisionState::FalsePositive,
            "",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");

    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(site_req(
            &flagged,
            DecisionState::FalsePositive,
            "it is a fixture",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(state.decisions.active(&pid).len(), 1);
}

#[tokio::test]
async fn ruling_out_a_batch_that_holds_a_flagged_row_without_a_reason_is_refused() {
    let (state, app, pid) = app_with_project();
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, two_flagged_one_plain(), "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let tree = entry.report.tree.clone().unwrap();
    let node = rule_node(&tree, "SEC-NO-RAW-SQL-CONCAT-1");
    let uri = format!("/api/projects/{pid}/decisions");

    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::FalsePositive,
            "  ",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "reason_required");
    assert!(state.decisions.active(&pid).is_empty(), "nothing was kept");

    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req(
            &node,
            DecisionState::FalsePositive,
            "all fixtures",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(
        state.decisions.active(&pid).len(),
        4,
        "node plus three sites"
    );
}

// ── the standard rulings (convention model design 2026-11-20, section 5) ──────────────────

fn entry_with_rule(project: &str) -> InspectionEntry {
    use camerata_api_types::audit::{OptionCensus, RuleConvention};
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    let opt = |id: &str, label: &str, violates: bool| OptionCensus {
        option_id: id.into(),
        label: label.into(),
        violates,
        count: Some(1),
        places: vec![],
    };
    report.conventions = vec![RuleConvention {
        repo: "acme/app".into(),
        rule_id: "ARCH-X-1".into(),
        default_option_id: Some("a".into()),
        judged_option_id: Some("a".into()),
        options: vec![
            opt("a", "A", false),
            opt("b", "B", false),
            opt("bad", "Bad", true),
        ],
        ..RuleConvention::default()
    }];
    report.provenance.started_at = "2026-11-02T10:00:00Z".into();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".into();
    InspectionEntry::from_report(project, report, InspectionKind::Full)
}

#[tokio::test]
async fn the_standards_routes_store_refuse_replace_and_withdraw_a_ruling() {
    let (state, app, pid) = app_with_project();
    let run = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_with_rule(&pid),
        ))
        .unwrap()
        .id;
    let uri = format!("/api/projects/{pid}/standards");
    let post = |option: &str| {
        serde_json::json!({"repo": "acme/app", "rule_id": "arch-x-1",
            "choice": {"accept": {"option_id": option}}, "reason": "ours"})
    };
    let (status, _) = call(&app, "POST", &uri, Some(post("zzz"))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = call(&app, "POST", &uri, Some(post("bad"))).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(body["code"], "option_is_the_defect");
    let (status, first) = call(&app, "POST", &uri, Some(post("a"))).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["run_id"], run.as_str());
    // A window that shows no ruling, or an older one, does not replace the one in force (#1713).
    for seen in [serde_json::Value::Null, serde_json::json!("std-000009")] {
        let mut unseen = post("b");
        unseen["seen_ruling"] = seen;
        let (status, body) = call(&app, "POST", &uri, Some(unseen)).await;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body["code"], "ruling_changed");
        let said = body["message"].as_str().unwrap();
        assert!(said.contains("stands and yours was not recorded"), "{said}");
    }
    // The same word again is the ruling that is there.
    let (status, again) = call(&app, "POST", &uri, Some(post("a"))).await;
    assert_eq!((status, &again["id"]), (StatusCode::OK, &first["id"]));
    assert_eq!(state.decisions.standards(&pid).len(), 1);

    let mut replacing = post("b");
    replacing["seen_ruling"] = first["id"].clone();
    let (_, second) = call(&app, "POST", &uri, Some(replacing)).await;
    let all = state.decisions.standards(&pid);
    assert_eq!(all.len(), 2);
    assert!(
        all[0].revoked_at.is_some(),
        "the earlier ruling is withdrawn"
    );
    assert!(all[1].is_active());
    let id = second["id"].as_str().unwrap();
    let (status, _) = call(&app, "POST", &format!("{uri}/{id}/revoke"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(state
        .decisions
        .standards(&pid)
        .iter()
        .all(|r| !r.is_active()));
    let (status, _) = call(&app, "POST", &format!("{uri}/{id}/revoke"), None).await;
    assert_eq!(status, StatusCode::CONFLICT);
    let leave = serde_json::json!({"repo": "acme/app", "rule_id": "ARCH-X-1",
        "choice": "leave_to_client", "reason": ""});
    let (status, _) = call(&app, "POST", &uri, Some(leave)).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn the_standards_read_returns_the_active_rulings_of_the_latest_inspection() {
    let (state, app, pid) = app_with_project();
    state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_with_rule(&pid),
        ))
        .unwrap();
    let uri = format!("/api/projects/{pid}/standards");
    let (status, none) = call(&app, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(none, serde_json::json!([]));
    let post = serde_json::json!({"repo": "acme/app", "rule_id": "ARCH-X-1",
        "choice": {"accept": {"option_id": "b"}}, "reason": ""});
    let (_, ruling) = call(&app, "POST", &uri, Some(post)).await;
    let (_, read) = call(&app, "GET", &uri, None).await;
    assert_eq!(read.as_array().map(Vec::len), Some(1), "{read}");
    assert_eq!(read[0]["id"], ruling["id"]);
    let id = ruling["id"].as_str().unwrap();
    call(&app, "POST", &format!("{uri}/{id}/revoke"), None).await;
    let (_, read) = call(&app, "GET", &uri, None).await;
    assert_eq!(
        read,
        serde_json::json!([]),
        "a withdrawn ruling is not returned"
    );
}

// ── One Fix, one repository (#612) ─────────────────────────────────────────────────────────

fn row_of_repo(repo: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        ..row("SEC-1", path, line, snippet)
    }
}

#[test]
fn a_fix_decision_made_before_the_split_reads_on_each_repo_fix_and_loses_no_row_decision() {
    // Before the split: a Fix over rows of two repos, decided as one, one row decided alone first.
    let rows = vec![
        row_of_repo("acme/web", "src/a.rs", 10, "let a = secret_a();"),
        row_of_repo("acme/web", "src/b.rs", 20, "let b = secret_b();"),
        row_of_repo("acme/api", "src/c.rs", 30, "let c = secret_c();"),
    ];
    let (rows, tree) = tree_of(rows);
    assert_eq!(tree.fixes.len(), 2, "{:?}", tree.fixes);
    let web = tree.fixes.iter().find(|f| f.repo == "acme/web").unwrap();
    let api = tree.fixes.iter().find(|f| f.repo == "acme/api").unwrap();
    assert_eq!(web.split_from, api.split_from);
    let former = format!("fix:{}", web.split_from);

    let store = DecisionStore::new();
    let all: Vec<String> = rows.iter().map(|f| f.site_key.clone()).collect();
    let own = key_at(&rows, "src/b.rs");
    store
        .record_site(
            "p",
            &site_req(&own, DecisionState::Ignored, "own call on this row"),
            ctx("insp-1"),
        )
        .unwrap();
    let rest: Vec<String> = all.iter().filter(|k| **k != own).cloned().collect();
    let (node_record, written) = store
        .record_node(
            "p",
            &former,
            &rest,
            &node_req(&former, DecisionState::Confirmed, "reviewed as one change"),
            ctx("insp-1"),
        )
        .unwrap();
    assert_eq!(written, 2);
    let before = store.active("p").len();

    // After the split: the node record is not lost, and the rows keep their own records.
    assert!(tree.is_decidable(&former));
    let applied = apply_to(&tree, &store.active("p"), &[]);
    let decided = |k: &str| {
        applied
            .get(k)
            .and_then(|s| s.decision.as_ref())
            .map(|d| d.state.clone())
    };
    assert_eq!(decided(&own), Some(DecisionState::Ignored), "kept its own");
    assert_eq!(
        decided(&key_at(&rows, "src/a.rs")),
        Some(DecisionState::Confirmed)
    );
    assert_eq!(
        decided(&key_at(&rows, "src/c.rs")),
        Some(DecisionState::Confirmed)
    );
    assert_eq!(store.active("p").len(), before, "nothing written or lost");
    // Both repo Fixes read the one record, each counting only its own rows.
    for fx in [web, api] {
        assert!(tree.decision_ids_of(&fx.node_id()).contains(&former));
    }
    let covered_in = |fx: &FixNode| {
        node_record
            .applies_to
            .iter()
            .filter(|k| fx.site_keys.contains(k))
            .count()
    };
    assert_eq!(covered_in(web), 1, "the row decided alone is not covered");
    assert_eq!(covered_in(api), 1);

    // A row new since the decision, in either repo, is marked against the former Fix.
    let mut again = rows;
    again.push(row_of_repo(
        "acme/api",
        "src/d.rs",
        40,
        "let d = secret_d();",
    ));
    let (again_rows, tree2) = tree_of(again);
    let applied2 = apply_to(&tree2, &store.active("p"), &[]);
    let new_key = key_at(&again_rows, "src/d.rs");
    assert!(
        applied2
            .get(&new_key)
            .is_some_and(|s| s.new_since_decision.is_some()),
        "{applied2:?}"
    );
}

#[tokio::test]
async fn a_new_decision_on_the_former_multi_repo_fix_is_refused_and_one_on_a_repo_fix_is_taken() {
    let (state, app, pid) = app_with_project();
    let rows = vec![
        row_of_repo("acme/web", "src/a.rs", 10, "let a = secret_a();"),
        row_of_repo("acme/api", "src/c.rs", 30, "let c = secret_c();"),
    ];
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, rows, "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let tree = entry.report.tree.clone().unwrap();
    assert_eq!(tree.fixes.len(), 2, "{:?}", tree.fixes);
    let former = format!("fix:{}", tree.fixes[0].split_from);
    let uri = format!("/api/projects/{pid}/decisions");
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req_seen(
            super::wo8_tests::reviewed_seen_members(&state, &pid, &former),
            &former,
            DecisionState::Confirmed,
            "all repos at once",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(
        serde_json::from_value::<DecisionError>(body).unwrap().code,
        "fix_was_split"
    );
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(to_json(&PostDecisionsReq::Decide(Box::new(node_req_seen(
            super::wo8_tests::reviewed_seen_members(&state, &pid, &tree.fixes[0].node_id()),
            &tree.fixes[0].node_id(),
            DecisionState::Confirmed,
            "this repo",
        ))))),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[tokio::test]
async fn apply_to_kept_on_a_pre_split_fix_decision_changes_only_the_named_repos_rows() {
    let (state, app, pid) = app_with_project();
    let rows = vec![
        row_of_repo("acme/web", "src/a.rs", 10, "let a = secret_a();"),
        row_of_repo("acme/web", "src/b.rs", 20, "let b = secret_b();"),
        row_of_repo("acme/api", "src/c.rs", 30, "let c = secret_c();"),
        row_of_repo("acme/api", "src/d.rs", 40, "let d = secret_d();"),
    ];
    let entry = state
        .inspections
        .append(crate::export_rules::test_support::with_bundled_rules(
            &state,
            entry_of(&pid, rows, "2026-11-02T10:00:00Z"),
        ))
        .unwrap();
    let tree = entry.report.tree.clone().unwrap();
    let rows = entry.report.findings.clone();
    let api = tree.fixes.iter().find(|f| f.repo == "acme/api").unwrap();
    let former = format!("fix:{}", api.split_from);
    let (web_own, api_own) = (key_at(&rows, "src/a.rs"), key_at(&rows, "src/c.rs"));
    for key in [&web_own, &api_own] {
        state
            .decisions
            .record_site(
                &pid,
                &site_req(key, DecisionState::Ignored, "own call"),
                ctx(&entry.id),
            )
            .unwrap();
    }
    // A Fix decision made before the split: it left the two rows decided alone as they were.
    let all: Vec<String> = rows.iter().map(|f| f.site_key.clone()).collect();
    let kept = vec![web_own.clone(), api_own.clone()];
    let mut req = node_req(&former, DecisionState::Confirmed, "reviewed as one change");
    req.except = kept.clone();
    let (record, _) = state
        .decisions
        .record_node_keeping(&pid, &former, &all, &kept, &req, ctx(&entry.id))
        .unwrap();
    let uri = format!("/api/projects/{pid}/decisions/{}/apply-to-kept", record.id);
    // Naming no per-repo Fix is refused: the action acts on what the reviewer sees.
    let (status, body) = call(&app, "POST", &uri, None).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["code"], "fix_was_split");
    // Naming the api Fix changes the api row only.
    let (status, body) = call(
        &app,
        "POST",
        &uri,
        Some(serde_json::json!({ "fix": api.id })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["inherited_count"], 1);
    let active = state.decisions.active(&pid);
    let effective = effective_by_key(&active);
    let state_of = |k: &str| effective.get(k).map(|d| d.state.clone());
    assert_eq!(state_of(&api_own), Some(DecisionState::Confirmed));
    assert_eq!(
        state_of(&web_own),
        Some(DecisionState::Ignored),
        "web's stays"
    );
    // A Fix of another former Fix is refused too.
    let (status, _) = call(
        &app,
        "POST",
        &uri,
        Some(serde_json::json!({ "fix": "000000000000" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
}
