//! The overlay: edits, stale edits, added findings, merges and splits (design 5.5).

use camerata_api_types::audit::FindingKind;
use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use camerata_api_types::edits::{Edit, EditField};

use super::*;
use crate::edits::{added_finding_from_request, EditCtx};
use crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE;
use crate::onboard::{Finding, ScanReport};
use crate::release_gate::evidence::unverified_without_decision;
use crate::review_tree::NodeLevel;

const NOW: &str = "2026-11-04T09:00:00Z";

pub(super) fn row(rule_id: &str, path: &str, line: usize, snippet: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule_id.to_string(),
        severity: "high".to_string(),
        snippet: snippet.to_string(),
        detail: format!("Title for {rule_id} \u{2014} The handler trusts the caller here."),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

pub(super) fn sealed(rows: Vec<Finding>) -> SealedReport {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = rows;
    report.provenance.started_at = "2026-11-02T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-02T10:00:00Z".to_string();
    report.seal()
}

fn three() -> SealedReport {
    sealed(vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-2", "src/c.rs", 30, "let c = other_c();"),
    ])
}

pub(super) fn at(sealed: &SealedReport, path: &str) -> Finding {
    sealed
        .findings
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no row in {path}"))
        .clone()
}

pub(super) fn edit(n: usize, f: &Finding, field: EditField, old: &str, new: &str) -> Edit {
    Edit {
        id: format!("edit-{n:06}"),
        key: f.site_key.clone(),
        field,
        old: old.to_string(),
        new: new.to_string(),
        reason: "SECRET-REASON the engine was wrong".to_string(),
        by: "SECRET-REVIEWER".to_string(),
        at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

pub(super) fn decision(id: &str, key: &str, state: DecisionState, reason: &str) -> Decision {
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: key.to_string(),
        state,
        reason: reason.to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "zach".to_string(),
        decided_at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

/// A group decision made while a severity set on the group showed the row as medium does not count
/// for the row once that severity is gone and it is high again, however it went. A decision made
/// before the severity, or on a row still less severe than high, counts.
#[test]
fn a_decision_under_a_severity_that_is_gone_does_not_count_for_a_high_row() {
    use crate::severity_bounds::settle::raised_after;
    let sealed = three();
    let f = at(&sealed, "src/a.rs");
    let mut set = edit(1, &f, EditField::Severity, "high", "medium");
    set.group = Some("group-edit-000001".into());
    set.group_node = Some("sub:X".into());
    set.at = "2026-11-05T09:00:00Z".into();
    let mut gone = set.clone();
    gone.discarded_at = Some("2026-11-07T09:00:00Z".into());
    let mut on_the_row = gone.clone();
    on_the_row.group_node = None;
    let counts = |decided_at: &str, e: &Edit| {
        let mut d = decision("dec-1.0", &f.site_key, DecisionState::Confirmed, "");
        d.inherited_from = Some("dec-1".into());
        d.decided_at = decided_at.into();
        let mut node = decision("dec-1", "sub:X", DecisionState::Confirmed, "");
        node.scope = Scope::Node("sub:X".into());
        node.applies_to = vec![f.site_key.clone()];
        let reviewed = apply_overlay(&sealed, &[node, d], std::slice::from_ref(e), &[]);
        !raised_after(&at(reviewed.report(), "src/a.rs"), decided_at)
    };
    let (before, under, after) = (
        "2026-11-04T09:00:00Z",
        "2026-11-06T09:00:00Z",
        "2026-11-08T09:00:00Z",
    );
    assert!(counts(under, &set), "the severity is there");
    assert!(!counts(under, &gone));
    assert!(!counts("2026-11-07T09:00:00Z", &gone), "the same second");
    assert!(counts(before, &gone), "decided as high");
    assert!(counts(after, &gone), "decided as high again");
    assert!(counts(under, &on_the_row), "no group covers such a row");
    let mut stale = set.clone();
    stale.fingerprint_at_edit = "another".into();
    assert!(!counts(under, &stale), "it went with the code");
}

#[test]
fn edit_is_applied_after_the_seal_and_the_sealed_report_is_unchanged() {
    let sealed = three();
    let before = serde_json::to_string(&sealed).unwrap();
    let a = at(&sealed, "src/a.rs");
    let edits = vec![
        edit(1, &a, EditField::Severity, "high", "low"),
        edit(
            2,
            &a,
            EditField::Headline,
            "Title for SEC-1",
            "A clearer title",
        ),
        edit(3, &a, EditField::Detail, "", "A clearer explanation."),
        edit(
            4,
            &a,
            EditField::Fix,
            "",
            "Use the `safe_read` helper in src/lib.rs.",
        ),
        edit(5, &a, EditField::Category, "", "secret-exposure"),
        edit(6, &a, EditField::Kind, "", "{\"kind\":\"defect\"}"),
    ];
    let reviewed = apply_overlay(&sealed, &[], &edits, &[]);

    let got = at(reviewed.report(), "src/a.rs");
    assert_eq!(got.severity, "low");
    assert_eq!(crate::ai_audit::finding_headline(&got), "A clearer title");
    assert!(
        got.detail.ends_with("A clearer explanation."),
        "{}",
        got.detail
    );
    assert_eq!(
        got.fix_specific.as_deref(),
        Some("Use the `safe_read` helper in src/lib.rs.")
    );
    assert_eq!(got.category.as_deref(), Some("secret-exposure"));
    assert!(is_reviewer_edited(&got));
    assert_eq!(
        edit_ids_of(&got),
        [
            "edit-000001",
            "edit-000002",
            "edit-000003",
            "edit-000004",
            "edit-000005",
            "edit-000006"
        ]
    );
    assert_eq!(reviewed.applied_edits().len(), 6);
    assert!(reviewed.stale_edits().is_empty());

    // Rows nobody edited carry no trace of the overlay.
    // (The category edit moves the rule's category vote, so only b's place in the rebuilt tree
    // may differ.)
    let mut b = at(reviewed.report(), "src/b.rs");
    let mut b_sealed = at(&sealed, "src/b.rs");
    for row in [&mut b, &mut b_sealed] {
        row.group_path.clear();
        row.group_role = crate::review_tree::GroupRole::Primary;
    }
    assert_eq!(b, b_sealed);
    assert!(!is_reviewer_edited(&b));

    // The sealed report is exactly what it was.
    assert_eq!(serde_json::to_string(&sealed).unwrap(), before);
}

#[test]
fn edit_with_a_different_fingerprint_loads_as_stale_and_is_not_applied() {
    let sealed = three();
    let a = at(&sealed, "src/a.rs");
    // The code at the site changed since the edit: the fingerprint it was made against differs.
    let mut changed = edit(1, &a, EditField::Severity, "high", "low");
    changed.fingerprint_at_edit = "0000000000000000".to_string();
    // The site is gone altogether.
    let mut gone = edit(2, &a, EditField::Headline, "Title for SEC-1", "Gone");
    gone.key = "acme/app\u{0}src/removed.rs\u{0}deadbeef\u{0}0".to_string();
    let fine = edit(3, &a, EditField::Detail, "", "Still applies.");
    let reviewed = apply_overlay(&sealed, &[], &[changed, gone, fine], &[]);

    let got = at(reviewed.report(), "src/a.rs");
    assert_eq!(got.severity, "high", "a stale edit is not applied");
    assert!(
        got.detail.ends_with("Still applies."),
        "an edit that matches is"
    );
    assert_eq!(edit_ids_of(&got), ["edit-000003"]);

    let stale = reviewed.stale_edits();
    assert_eq!(stale.len(), 2, "{stale:?}");
    assert!(stale.iter().all(|s| s.edit.stale));
    // Shown with the value it was made against, and what the site says now.
    let first = stale.iter().find(|s| s.edit.id == "edit-000001").unwrap();
    assert_eq!(first.edit.old, "high");
    assert_eq!(first.current_value, "high");
    assert_eq!(reviewed.applied_edits().len(), 1);
}

#[test]
fn a_discarded_edit_is_not_applied() {
    let sealed = three();
    let a = at(&sealed, "src/a.rs");
    let mut e = edit(1, &a, EditField::Severity, "high", "low");
    e.discarded_at = Some(NOW.to_string());
    let reviewed = apply_overlay(&sealed, &[], &[e], &[]);
    assert_eq!(at(reviewed.report(), "src/a.rs").severity, "high");
    assert!(
        reviewed.stale_edits().is_empty(),
        "a discarded edit is not stale either"
    );
}

#[test]
fn a_rule_edit_moves_the_row_to_the_new_rule_in_the_rebuilt_tree() {
    let sealed = three();
    let c = at(&sealed, "src/c.rs");
    let reviewed = apply_overlay(
        &sealed,
        &[],
        &[edit(1, &c, EditField::RuleId, "SEC-2", "SEC-1")],
        &[],
    );
    let tree = reviewed.report().tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.level == NodeLevel::Subgroup && n.members.contains(&c.site_key))
        .expect("the row is in a sub-group");
    assert!(
        node.parent.as_deref().is_some_and(|p| p.contains("SEC-1")),
        "{node:?}"
    );
    // No row lost or added by the rebuild.
    let total: usize = tree
        .nodes
        .iter()
        .filter(|n| n.level == NodeLevel::Subgroup)
        .map(|n| n.members.len())
        .sum();
    assert_eq!(total, 3);
}

#[test]
fn an_added_finding_joins_the_rows_the_tree_and_is_marked_reviewer() {
    let sealed = three();
    let ctx = EditCtx {
        run_id: "insp-1",
        now: NOW,
    };
    let req = camerata_api_types::edits::AddFindingReq {
        repo: "acme/app".into(),
        path: "src/new.rs".into(),
        line: 2,
        rule_id: "SEC-1".into(),
        severity: "high".into(),
        snippet: "danger(input);".into(),
        headline: "Input reaches danger".into(),
        detail: "The handler passes the request straight to danger().".into(),
        fix: "Validate the input first.".into(),
        kind: Some(FindingKind::Defect),
        category: None,
        reason: "the scan did not look at this file".into(),
        by: "zach".into(),
    };
    let files = vec![(
        "src/new.rs".to_string(),
        "fn go() {\n    danger(input);\n}\n".to_string(),
    )];
    let (added, evidence) =
        added_finding_from_request(&req, &sealed.findings, &files, None, ctx).unwrap();
    assert!(evidence.verified, "{evidence:?}");
    assert!(!added.finding.site_key.is_empty());

    let reviewed = apply_overlay(&sealed, &[], &[], std::slice::from_ref(&added));
    assert_eq!(reviewed.report().findings.len(), 4);
    let got = at(reviewed.report(), "src/new.rs");
    assert_eq!(
        got.captures.get(PROVENANCE_CAPTURE).map(String::as_str),
        Some(REVIEWER_PROVENANCE)
    );
    assert!(got.kind.is_some());
    // It joins the tree like any row.
    let tree = reviewed.report().tree.as_ref().unwrap();
    assert!(tree.nodes.iter().any(|n| n.members.contains(&got.site_key)));
    // The sealed report did not gain it.
    assert_eq!(sealed.findings.len(), 3);

    // Adding the same finding twice adds one row.
    let twice = apply_overlay(&sealed, &[], &[], &[added.clone(), added]);
    assert_eq!(twice.report().findings.len(), 4);
}

#[test]
fn added_finding_fails_the_evidence_gate_when_its_snippet_is_not_at_the_line() {
    let sealed = three();
    let ctx = EditCtx {
        run_id: "insp-1",
        now: NOW,
    };
    let req = camerata_api_types::edits::AddFindingReq {
        repo: "acme/app".into(),
        path: "src/new.rs".into(),
        line: 2,
        rule_id: "SEC-1".into(),
        severity: "high".into(),
        snippet: "danger(input);".into(),
        headline: "Input reaches danger".into(),
        detail: "The handler passes the request straight to danger().".into(),
        fix: String::new(),
        kind: Some(FindingKind::Defect),
        category: None,
        reason: "the scan did not look at this file".into(),
        by: "zach".into(),
    };
    // The file has no such line anywhere near line 2.
    let files = vec![(
        "src/new.rs".to_string(),
        "fn go() {\n    safe();\n}\n".to_string(),
    )];
    let (added, evidence) =
        added_finding_from_request(&req, &sealed.findings, &files, None, ctx).unwrap();
    assert!(!evidence.verified);
    assert!(!evidence.note.is_empty());
    assert!(added
        .finding
        .captures
        .contains_key(EVIDENCE_UNVERIFIED_CAPTURE));

    let reviewed = apply_overlay(&sealed, &[], &[], std::slice::from_ref(&added));
    let rows = &reviewed.report().findings;
    let problems = unverified_without_decision(rows, &reviewed);
    assert_eq!(problems.len(), 1, "the gate refuses it: {problems:?}");

    // The reviewer decides it: the gate lets it through.
    let key = at(reviewed.report(), "src/new.rs").site_key;
    let decided = apply_overlay(
        &sealed,
        &[decision("dec-000001", &key, DecisionState::Confirmed, "")],
        &[],
        &[added],
    );
    assert!(unverified_without_decision(&decided.report().findings, &decided).is_empty());
}

#[test]
fn reviewer_merge_keeps_the_merged_row_in_all_findings_with_a_pointer() {
    let sealed = three();
    let a = at(&sealed, "src/a.rs");
    let b = at(&sealed, "src/b.rs");
    let merge = decision(
        "dec-000001",
        &b.site_key,
        DecisionState::MergedInto(a.site_key.clone()),
        "same unsafe read, one fix",
    );
    let reviewed = apply_overlay(&sealed, std::slice::from_ref(&merge), &[], &[]);

    // No row is deleted.
    assert_eq!(reviewed.report().findings.len(), 3);
    let merged = at(reviewed.report(), "src/b.rs");
    assert_eq!(merged_label(&merged), Some("Merged into src/a.rs:10"));
    assert_eq!(merged.captures.get(MERGED_INTO_CAPTURE), Some(&a.site_key));
    // The target is not marked.
    assert!(merged_label(&at(reviewed.report(), "src/a.rs")).is_none());
    assert_eq!(reviewed.merges().len(), 1);
    assert_eq!(reviewed.merges()[0].reason, "same unsafe read, one fix");

    // A merge counts as the reviewer's decision for the gate.
    use crate::release_gate::evidence::ReviewerDecisions;
    assert!(reviewed.has_decision(&b));
    assert!(!reviewed.has_decision(&a));

    // A revoked merge points at nothing.
    let mut revoked = merge;
    revoked.revoked_at = Some(NOW.to_string());
    let undone = apply_overlay(&sealed, &[revoked], &[], &[]);
    assert!(merged_label(&at(undone.report(), "src/b.rs")).is_none());
}

#[test]
fn split_moves_the_key_and_the_tree_rebuilds_without_losing_a_member() {
    let sealed = sealed(vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
        row("SEC-1", "src/c.rs", 30, "let c = secret_c();"),
        row("SEC-2", "src/d.rs", 40, "let d = other_d();"),
    ]);
    let members = |tree: &ReviewTree| -> Vec<String> {
        let mut all: Vec<String> = tree
            .nodes
            .iter()
            .filter(|n| n.level == NodeLevel::Subgroup)
            .flat_map(|n| n.members.clone())
            .collect();
        all.sort();
        all
    };
    let before_tree = sealed.tree.clone().expect("a sealed report has a tree");
    let before = members(&before_tree);
    assert_eq!(before.len(), 4);

    let b = at(&sealed, "src/b.rs");
    let from = before_tree
        .nodes
        .iter()
        .find(|n| n.level == NodeLevel::Subgroup && n.members.contains(&b.site_key))
        .unwrap()
        .clone();
    let mut split = edit(1, &b, EditField::Subgroup, &from.id, "Test fixtures");
    split.reason = "these live in test code".to_string();
    let reviewed = apply_overlay(&sealed, &[], &[split], &[]);

    let tree = reviewed.report().tree.as_ref().unwrap();
    assert_eq!(members(tree), before, "no site lost or added");
    let new_node = tree
        .nodes
        .iter()
        .find(|n| n.level == NodeLevel::Subgroup && n.members.contains(&b.site_key))
        .unwrap();
    assert_eq!(new_node.label, "Test fixtures");
    assert_ne!(new_node.id, from.id, "the key moved");
    assert_eq!(new_node.members, vec![b.site_key.clone()]);
    assert_eq!(new_node.cause.as_deref(), Some("Test fixtures"));
    assert_eq!(new_node.parent, from.parent, "it stays under the same rule");
    if let Some(old) = tree.nodes.iter().find(|n| n.id == from.id) {
        assert!(!old.members.contains(&b.site_key));
    }
    // The row's own place follows.
    assert_eq!(
        at(reviewed.report(), "src/b.rs").group_path.get(2),
        Some(&new_node.id)
    );
    // Splitting a second site into the same sub-group joins it.
    let c = at(&sealed, "src/c.rs");
    let mut second = edit(2, &c, EditField::Subgroup, &from.id, "Test fixtures");
    second.reason = "same".to_string();
    let mut first = edit(1, &b, EditField::Subgroup, &from.id, "Test fixtures");
    first.reason = "same".to_string();
    let both = apply_overlay(&sealed, &[], &[first, second], &[]);
    let tree = both.report().tree.as_ref().unwrap();
    assert_eq!(members(tree), before);
    let group = tree
        .nodes
        .iter()
        .find(|n| n.label == "Test fixtures")
        .unwrap();
    assert_eq!(group.members.len(), 2);
}

#[test]
fn an_overlay_of_nothing_leaves_the_report_as_it_was() {
    let sealed = three();
    let reviewed = apply_overlay(&sealed, &[], &[], &[]);
    assert_eq!(
        serde_json::to_string(reviewed.report().as_scan_report()).unwrap(),
        serde_json::to_string(sealed.as_scan_report()).unwrap()
    );
}

#[test]
fn a_restored_thrown_out_row_returns_marked_and_held() {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = vec![row("SEC-1", "src/a.rs", 10, "let a = secret_a();")];
    let mut thrown = row("AI-NOTE", "src/note.rs", 4, "db.query(q)");
    crate::engine_discard::mark(&mut thrown, crate::engine_discard::DISCARD_VERDICT);
    report.discarded = vec![thrown];
    report.ledger.set_discarded(&report.discarded);
    let sealed = report.seal();
    let key = sealed.discarded[0].site_key.clone();

    let restore = decision(
        "dec-000001",
        &key,
        DecisionState::EngineRestored,
        "a real problem",
    );
    let reviewed = apply_overlay(&sealed, &[restore], &[], &[]);
    assert!(reviewed.report().discarded.is_empty());
    let back = at(reviewed.report(), "src/note.rs");
    assert!(!crate::engine_discard::is_discarded(&back));
    assert_eq!(
        back.captures
            .get(crate::engine_discard::ENGINE_RESTORED_CAPTURE)
            .map(String::as_str),
        Some(crate::engine_discard::DISCARD_VERDICT)
    );
    assert!(reviewed.report().discarded_reconciles());
    // It is in the tree again.
    let tree = reviewed.report().tree.as_ref().unwrap();
    assert!(tree.nodes.iter().any(|n| n.members.contains(&key)));
    // The sealed report still holds it as thrown out.
    assert_eq!(sealed.discarded.len(), 1);
}

#[test]
fn a_reviewer_added_finding_whose_key_a_rerun_takes_is_reported_superseded_not_dropped() {
    let ctx = EditCtx {
        run_id: "insp-1",
        now: NOW,
    };
    let req = camerata_api_types::edits::AddFindingReq {
        repo: "acme/app".into(),
        path: "src/c.rs".into(),
        line: 30,
        rule_id: "SEC-2".into(),
        severity: "high".into(),
        snippet: "let c = other_c();".into(),
        headline: "REVIEWER-HEADLINE".into(),
        detail: "REVIEWER-DETAIL the reviewer's own explanation.".into(),
        fix: "REVIEWER-FIX do this instead.".into(),
        kind: Some(FindingKind::Defect),
        category: None,
        reason: "the scan missed it".into(),
        by: "zach".into(),
    };
    // The rerun's engine row is at the same place with the same rule and snippet, so it has the
    // very key the reviewer's finding was given.
    let sealed = three();
    let files = vec![(
        "src/c.rs".to_string(),
        "\n".repeat(29) + "let c = other_c();\n",
    )];
    let (mut added, _) = added_finding_from_request(&req, &[], &files, None, ctx).unwrap();
    let engine_key = at(&sealed, "src/c.rs").site_key;
    added.finding.site_key = engine_key.clone();

    let reviewed = apply_overlay(&sealed, &[], &[], std::slice::from_ref(&added));
    assert_eq!(
        reviewed.report().findings.len(),
        3,
        "the engine's row is shown"
    );
    let notes = reviewed.superseded();
    assert_eq!(
        notes.len(),
        1,
        "the reviewer's finding is reported, not dropped"
    );
    assert_eq!(notes[0].engine_key, engine_key);
    assert_eq!(notes[0].added.reason, "the scan missed it");
    assert!(notes[0].added.finding.detail.contains("REVIEWER-DETAIL"));
    assert_eq!(
        notes[0].added.finding.fix_specific.as_deref(),
        Some("REVIEWER-FIX do this instead.")
    );
    // Never applied silently: the engine's row carries none of the reviewer's text.
    let shown = at(reviewed.report(), "src/c.rs");
    assert!(!shown.detail.contains("REVIEWER-DETAIL"));
    assert!(!is_reviewer_edited(&shown));

    // The same finding added twice is a duplicate, not a supersession.
    let fresh = three();
    let (own, _) = added_finding_from_request(&req, &[], &files, None, ctx).unwrap();
    let mut own = own;
    own.finding.site_key = "acme/app\u{0}src/own.rs\u{0}ff\u{0}0".to_string();
    let twice = apply_overlay(&fresh, &[], &[], &[own.clone(), own]);
    assert!(twice.superseded().is_empty());
}

#[test]
fn a_split_reason_never_becomes_the_subgroup_cause() {
    let sealed = sealed(vec![
        row("SEC-1", "src/a.rs", 10, "let a = secret_a();"),
        row("SEC-1", "src/b.rs", 20, "let b = secret_b();"),
    ]);
    let b = at(&sealed, "src/b.rs");
    let mut split = edit(1, &b, EditField::Subgroup, "", "Test fixtures");
    split.reason = "SECRET-SPLIT-REASON typed by the reviewer".to_string();
    let reviewed = apply_overlay(&sealed, &[], &[split], &[]);
    let tree = reviewed.report().tree.as_ref().unwrap();
    let node = tree
        .nodes
        .iter()
        .find(|n| n.label == "Test fixtures")
        .unwrap();
    assert_eq!(node.cause.as_deref(), Some("Test fixtures"));
    let json = serde_json::to_string(tree).unwrap();
    assert!(!json.contains("SECRET-SPLIT-REASON"), "{json}");
}

#[test]
fn a_bound_note_is_not_printed_beside_a_severity_the_reviewer_set() {
    let sealed = three();
    let a = at(&sealed, "src/a.rs");
    let mut with_note = a.clone();
    with_note.captures.insert(
        crate::severity_bounds::SEVERITY_ADJUSTMENTS_CAPTURE.to_string(),
        "Severity lowered from high to info: no file or line was identified".to_string(),
    );
    assert!(
        !crate::severity_bounds::severity_adjustment_lines(&with_note, None).is_empty(),
        "an engine-set severity keeps its note"
    );
    let mut e = edit(1, &a, EditField::Severity, "high", "critical");
    e.reason = "reviewed by hand".to_string();
    let mut sealed_with_note = sealed.as_scan_report().clone();
    for f in &mut sealed_with_note.findings {
        if f.site_key == a.site_key {
            f.captures.extend(
                with_note
                    .captures
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
        }
    }
    let reviewed = apply_overlay(&sealed_with_note.seal(), &[], &[e], &[]);
    let edited = at(reviewed.report(), "src/a.rs");
    assert_eq!(edited.severity, "critical");
    assert_eq!(
        crate::severity_bounds::severity_adjustment_lines(&edited, None),
        ["reviewed by hand"],
        "the reviewer's reason, and no bound note beside their severity"
    );
}

// ── node summary edits (review UI spec U4) ────────────────────────────────────────────────

/// `three()` with a model summary on every node, so a node's edit has something to replace.
fn three_with_summaries(model: &str) -> SealedReport {
    three().overlaid(|r| {
        if let Some(tree) = r.tree.as_mut() {
            for n in &mut tree.nodes {
                n.summary = Some(format!("{model} ({})", n.id));
            }
        }
    })
}

/// A summary edit of `node_id`, made against the model summary the node has in `sealed`.
fn summary_edit_of(n: usize, sealed: &SealedReport, node_id: &str, new: &str) -> Edit {
    let node = sealed
        .tree
        .as_ref()
        .and_then(|t| t.node(node_id))
        .unwrap_or_else(|| panic!("no node {node_id}"));
    let model = node.summary.clone().unwrap_or_default();
    Edit {
        id: format!("edit-{n:06}"),
        key: node_id.to_string(),
        field: EditField::Summary,
        old: model.clone(),
        new: new.to_string(),
        reason: "SECRET-REASON the model missed the shared helper".to_string(),
        by: "SECRET-REVIEWER".to_string(),
        at: NOW.to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: super::summary_fingerprint(&model),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

#[test]
fn a_summary_edit_replaces_the_model_summary_and_marks_it_the_reviewers() {
    let sealed = three_with_summaries("The model says");
    let before = serde_json::to_string(&sealed).unwrap();
    let edit = summary_edit_of(
        1,
        &sealed,
        "rule:SEC-1",
        "Both sites read the secret from the environment; fixed by one helper.",
    );
    let reviewed = apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);

    let tree = reviewed.report().tree.as_ref().unwrap();
    let node = tree.node("rule:SEC-1").unwrap();
    assert_eq!(node.summary.as_deref(), Some(edit.new.as_str()));
    assert_eq!(node.summary_source, TextSource::Reviewer);
    assert!(
        reviewed
            .applied_edits()
            .iter()
            .any(|a| a.key == "rule:SEC-1" && a.field == EditField::Summary),
        "{:?}",
        reviewed.applied_edits()
    );
    assert!(reviewed.stale_edits().is_empty());
    // Another node keeps the model's summary, and the sealed report is untouched.
    let other = tree.node("rule:SEC-2").unwrap();
    assert_eq!(other.summary_source, TextSource::Model);
    assert_eq!(serde_json::to_string(&sealed).unwrap(), before);
}

#[test]
fn a_summary_edit_goes_stale_when_the_model_summary_changes() {
    let first_run = three_with_summaries("The model says");
    let edit = summary_edit_of(1, &first_run, "rule:SEC-1", "The reviewer's reading.");
    // A rerun: the model wrote something else for the same node.
    let rerun = three_with_summaries("After a rerun the model says");
    let reviewed = apply_overlay(&rerun, &[], std::slice::from_ref(&edit), &[]);

    let node = reviewed
        .report()
        .tree
        .as_ref()
        .unwrap()
        .node("rule:SEC-1")
        .unwrap();
    assert_eq!(
        node.summary.as_deref(),
        Some("After a rerun the model says (rule:SEC-1)"),
        "a stale edit applies nothing"
    );
    assert_eq!(node.summary_source, TextSource::Model);
    let stale = reviewed.stale_edits();
    assert_eq!(stale.len(), 1, "{stale:?}");
    assert_eq!(stale[0].edit.key, "rule:SEC-1");
    assert!(stale[0].edit.stale);
    assert_eq!(
        stale[0].current_value,
        "After a rerun the model says (rule:SEC-1)"
    );
    assert!(reviewed.applied_edits().is_empty());
}

#[test]
fn a_summary_edit_reaches_the_internal_tree_only_and_never_the_client_tree() {
    let sealed = three_with_summaries("The model says");
    let edit = summary_edit_of(
        1,
        &sealed,
        "rule:SEC-1",
        "Both sites read the secret from the environment.",
    );
    let reviewed = apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);

    let client = crate::report_export::tree_view::tree_view(&reviewed, false);
    let node = client.iter().find(|n| n.id == "rule:SEC-1").unwrap();
    // The summary is what the reviewer reads: a client tree carries none, edited or not.
    assert_eq!(node.summary, "");
    let internal = crate::report_export::tree_view::tree_view(&reviewed, true);
    let node = internal.iter().find(|n| n.id == "rule:SEC-1").unwrap();
    assert_eq!(node.summary, edit.new);
    assert_eq!(
        node.internal.as_ref().unwrap().summary_source,
        "reviewer",
        "who wrote it stays internal"
    );
    // The reviewer's reason and name reach no client output.
    let client_json = serde_json::to_string(&client).unwrap();
    assert!(!client_json.contains("SECRET-REASON"));
    assert!(!client_json.contains("SECRET-REVIEWER"));
}

// ── the convention model's rulings (design 2026-11-20, section 11, tests 8, 9, 11 and 12) ──

mod standards {
    use camerata_api_types::audit::{
        OptionCensus, PlaceStatus, RuleConvention, StandardSource, StandardState,
    };
    use camerata_api_types::decisions::{StandardChoice, StandardRuling};

    use super::*;
    use crate::ai_audit::agent_finder::reply::{FINDER_PROBLEM_CAPTURE, FINDER_RULES_CAPTURE};

    const RULE: &str = "ARCH-PARALLEL-INDEPENDENT-1";

    fn finder_row(path: &str, line: usize, n: u32) -> Finding {
        let mut f = row("SPIRIT-OPTIMIZE-1", path, line, &format!("problem {n}"));
        f.severity = "medium".into();
        f.captures
            .insert(FINDER_PROBLEM_CAPTURE.into(), n.to_string());
        f.captures.insert(
            FINDER_RULES_CAPTURE.into(),
            format!("{RULE},SPIRIT-OPTIMIZE-1"),
        );
        f
    }

    fn opt(id: &str, label: &str, count: usize) -> OptionCensus {
        OptionCensus {
            option_id: id.into(),
            label: label.into(),
            violates: false,
            count: Some(count),
            places: vec![],
        }
    }

    /// The sealed Hearth report: four finder rows cited to the rule and moved to another rule at
    /// scan time, and the record of the rule (observed sequential, judged parallel).
    fn hearth_sealed() -> SealedReport {
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        report.findings = vec![
            finder_row("app/a.tsx", 17, 1),
            finder_row("app/b.tsx", 27, 2),
            finder_row("app/c.tsx", 24, 3),
            finder_row("app/d.tsx", 16, 4),
        ];
        report.conventions = vec![RuleConvention {
            repo: "acme/app".into(),
            rule_id: RULE.into(),
            default_option_id: Some("par".into()),
            judged_option_id: Some("par".into()),
            observed_option_id: Some("seq".into()),
            assessed_places: Some(5),
            places_recorded: true,
            options: vec![
                opt("par", "Run in parallel", 1),
                opt("seq", "Sequential awaits", 4),
            ],
            standard: StandardState {
                option_id: Some("seq".into()),
                source: StandardSource::Observed,
                differs_from_default: Some("Run in parallel".into()),
                ..StandardState::default()
            },
            finder_rows: vec![],
            ..RuleConvention::default()
        }];
        report.provenance.started_at = "2026-11-02T10:00:00Z".into();
        report.provenance.finished_at = "2026-11-02T10:00:00Z".into();
        report.seal()
    }

    fn accept(option: &str) -> StandardRuling {
        StandardRuling {
            id: "std-000001".into(),
            repo: "acme/app".into(),
            rule_id: RULE.into(),
            choice: StandardChoice::Accept {
                option_id: option.into(),
            },
            reason: String::new(),
            decided_by: "z".into(),
            decided_at: NOW.into(),
            run_id: "insp-1".into(),
            engine_version: "0".into(),
            revoked_at: None,
        }
    }

    fn departures(r: &ReviewedReport) -> Vec<Finding> {
        r.report()
            .findings
            .iter()
            .filter(|f| f.rule_id == RULE && matches!(f.kind, Some(FindingKind::Deviation(_))))
            .cloned()
            .collect()
    }

    /// Test 8: accepting "run in parallel" makes the four places departures; applying twice gives
    /// the same keys; the finder rows are unchanged.
    #[test]
    fn accepting_the_judged_option_adds_four_departures_with_stable_keys() {
        let sealed = hearth_sealed();
        let rulings = [accept("par")];
        let a = apply_overlay_with_standards(&sealed, &[], &[], &[], &rulings);
        let b = apply_overlay_with_standards(&sealed, &[], &[], &[], &rulings);
        let dep = departures(&a);
        assert_eq!(dep.len(), 4, "{dep:?}");
        for d in &dep {
            let Some(FindingKind::Deviation(k)) = &d.kind else {
                panic!()
            };
            assert_eq!(k.standard_source, Some(StandardSource::Reviewer));
            assert_eq!((k.deviating_sites, k.assessed_sites), (4, Some(5)));
            assert_eq!(k.convention_label, "Run in parallel");
            assert!(!d.site_key.is_empty());
        }
        let keys = |r: &ReviewedReport| -> Vec<String> {
            let mut k: Vec<String> = departures(r).iter().map(|f| f.site_key.clone()).collect();
            k.sort();
            k
        };
        assert_eq!(keys(&a), keys(&b));
        let finder_after: Vec<&Finding> = a
            .report()
            .findings
            .iter()
            .filter(|f| f.rule_id == "SPIRIT-OPTIMIZE-1")
            .collect();
        assert_eq!(finder_after.len(), 4);
        // The record shows the reviewer's standard on the copy.
        assert_eq!(
            a.report().conventions[0].standard.source,
            StandardSource::Reviewer
        );
        assert_eq!(
            sealed.conventions[0].standard.source,
            StandardSource::Observed
        );
    }

    /// Tests 9 and 12: a withdrawn ruling (or none) leaves the report as the sealed one reads.
    #[test]
    fn no_ruling_and_a_withdrawn_ruling_leave_the_rows_as_they_were() {
        let sealed = hearth_sealed();
        let plain = apply_overlay(&sealed, &[], &[], &[]);
        let mut withdrawn = accept("par");
        withdrawn.revoked_at = Some(NOW.into());
        let after = apply_overlay_with_standards(&sealed, &[], &[], &[], &[withdrawn]);
        assert_eq!(plain.report().findings, after.report().findings);
        assert_eq!(plain.report().findings, sealed.findings);
        assert!(plain.report().conventions[0]
            .finder_rows
            .iter()
            .all(|r| r.status != PlaceStatus::Departs));
    }

    /// A ruling calls a high problem a departure, which shows it as medium. When the ruling is
    /// withdrawn the row is high again since that moment, so a decision its group got in between
    /// was not made on a high row.
    #[test]
    fn a_row_that_is_high_again_when_a_ruling_is_withdrawn_is_marked_with_that_moment() {
        use crate::severity_bounds::settle::{raised_after, RAISED_ON_LOAD_CAPTURE};
        let mut rule = camerata_rules::bare_rule(RULE, "test-fixture");
        rule.min_severity = Some("high".into());
        let mut rules = camerata_rules::RuleSet::default();
        rules.push(rule);

        let mut report = hearth_sealed().as_scan_report().clone();
        report.findings[0].rule_id = RULE.into();
        report.findings[0].severity = "high".into();
        report.findings[0].kind = Some(FindingKind::Defect);
        let sealed = report.seal();
        let shown = |rulings: &[StandardRuling]| {
            let reviewed = apply_overlay_under_rules(&sealed, &[], &[], &[], rulings, Some(&rules));
            let mut rows = reviewed.report().findings.iter();
            rows.find(|f| f.path == "app/a.tsx" && f.snippet == "problem 1" && f.rule_id == RULE)
                .cloned()
                .unwrap()
        };

        let untouched = shown(&[]);
        assert_eq!(untouched.severity, "high");
        assert!(!untouched.captures.contains_key(RAISED_ON_LOAD_CAPTURE));

        let mut ruling = accept("par");
        assert_eq!(shown(&[ruling.clone()]).severity, "medium");

        ruling.revoked_at = Some("2026-11-06T09:00:00Z".into());
        let again = shown(&[ruling]);
        assert_eq!(again.severity, "high");
        assert!(raised_after(&again, "2026-11-05T09:00:00Z"));
        assert!(!raised_after(&again, "2026-11-07T09:00:00Z"));
    }

    /// Test 11: a decision made on a departure row survives a second overlay call; after the
    /// ruling is withdrawn the row is gone, so the decision shows through the stale path.
    #[test]
    fn a_decision_on_a_departure_row_survives_and_goes_stale_when_the_ruling_is_withdrawn() {
        let sealed = hearth_sealed();
        let rulings = [accept("par")];
        let first = apply_overlay_with_standards(&sealed, &[], &[], &[], &rulings);
        let key = departures(&first)[0].site_key.clone();
        let mut d = Decision {
            ruling_scope: None,
            id: "dec-000001".into(),
            key: key.clone(),
            state: DecisionState::Confirmed,
            reason: String::new(),
            scope: Scope::Site,
            applies_to: vec![],
            except: vec![],
            inherited_from: None,
            decided_by: "z".into(),
            decided_at: NOW.into(),
            run_id: "insp-1".into(),
            engine_version: "0".into(),
            needed_me: None,
            sample_verdict: None,
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        };
        d.reason = "ok".into();
        let again =
            apply_overlay_with_standards(&sealed, std::slice::from_ref(&d), &[], &[], &rulings);
        assert!(again.dispositions().contains_key(&key));
        assert!(again.report().findings.iter().any(|f| f.site_key == key));
        let withdrawn = apply_overlay(&sealed, std::slice::from_ref(&d), &[], &[]);
        assert!(!withdrawn
            .report()
            .findings
            .iter()
            .any(|f| f.site_key == key));
        // What is tested: the decision record is still held by the overlay but no row carries its
        // key (it is dormant), and through the public gate and report APIs it counts for nothing:
        // the export is not refused for that rule, and the counts equal those of a report that
        // never had the decision.
        assert!(
            withdrawn.records().iter().any(|r| r.key == key),
            "the decision is kept"
        );
        assert!(
            !withdrawn
                .report()
                .findings
                .iter()
                .any(|f| f.site_key == key),
            "and has no row"
        );
        let gate = crate::release_gate::holds::gate_holds(&withdrawn);
        assert!(!gate.is_blocked(), "the export is not refused: {gate:?}");
        let never = apply_overlay(&sealed, &[], &[], &[]);
        let opts = crate::report_export::ReportOptions::default();
        let counts = |r: &ReviewedReport| {
            serde_json::to_value(&crate::report_export::build_report_json(r, None, &opts).counts)
                .unwrap_or_default()
        };
        assert_eq!(
            counts(&withdrawn),
            counts(&never),
            "the dormant decision is not counted"
        );
        assert!(
            withdrawn.report().conventions[0]
                .standard
                .ruling_id
                .is_none(),
            "the withdrawn ruling no longer stands"
        );
    }

    /// Test 20: the departures a ruling makes are Unresolved (no decision, so no disposition) and
    /// are not held by the gate.
    #[test]
    fn departures_made_from_a_ruling_are_unresolved_and_not_held() {
        let sealed = hearth_sealed();
        let reviewed = apply_overlay_with_standards(&sealed, &[], &[], &[], &[accept("par")]);
        let holds = crate::release_gate::holds::hold_set(&reviewed);
        for d in departures(&reviewed) {
            assert!(
                !reviewed.dispositions().contains_key(&d.site_key),
                "Unresolved"
            );
            assert!(!holds.awaiting_a_ruling.contains(&d.site_key), "not held");
            assert!(
                crate::release_gate::needs_decision::why(&d).is_none(),
                "not unsure"
            );
            assert_eq!(d.severity, "low");
        }
    }

    /// Review item 1 (overlay): a split with one unchecked place, then Accept. The place departs
    /// under the ruling and must come back as a held question, not vanish.
    #[test]
    fn a_split_with_an_unchecked_place_then_accept_keeps_the_place_as_a_held_question() {
        let mut report = ScanReport::gated(&["acme/app".to_string()]);
        report.gated = false;
        let place =
            |path: &str, line: usize, checked: bool| camerata_api_types::audit::CensusPlace {
                path: path.into(),
                line,
                text: if checked {
                    format!("code {path}")
                } else {
                    String::new()
                },
                checked,
                status: PlaceStatus::NoStandard,
            };
        let mut a = opt("a", "Option A", 1);
        a.places = vec![place("src/a.rs", 3, true)];
        let mut b = opt("b", "Option B", 1);
        b.places = vec![place("src/b.rs", 9, false)];
        report.conventions = vec![RuleConvention {
            repo: "acme/app".into(),
            rule_id: RULE.into(),
            default_option_id: Some("a".into()),
            judged_option_id: Some("a".into()),
            assessed_places: Some(2),
            places_recorded: true,
            options: vec![a, b],
            standard: StandardState::default(),
            ..RuleConvention::default()
        }];
        report.provenance.started_at = "2026-11-02T10:00:00Z".into();
        report.provenance.finished_at = "2026-11-02T10:00:00Z".into();
        let sealed = report.seal();
        let reviewed = apply_overlay_with_standards(&sealed, &[], &[], &[], &[accept("a")]);
        let held: Vec<&Finding> = reviewed
            .report()
            .findings
            .iter()
            .filter(|f| f.rule_id == "AI-OPEN-QUESTION" && f.path == "src/b.rs" && f.line == 9)
            .collect();
        assert_eq!(held.len(), 1, "{:?}", reviewed.report().findings);
        assert!(!held[0].site_key.is_empty());
        // Applying twice gives the same key.
        let again = apply_overlay_with_standards(&sealed, &[], &[], &[], &[accept("a")]);
        assert!(again
            .report()
            .findings
            .iter()
            .any(|f| f.site_key == held[0].site_key));
    }
}

mod dep_scope_edit;
