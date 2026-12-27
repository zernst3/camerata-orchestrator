//! The bounds settled on saved rows: once, with a note, never over the reviewer's own severity.

use super::super::recorded_adjustments;
use super::*;
use crate::report_export::overlay::{
    PROVENANCE_CAPTURE, REVIEWER_FIELDS_CAPTURE, REVIEWER_PROVENANCE,
};
use camerata_api_types::audit::FindingKind;

const T1: &str = "2026-12-01T10:00:00+00:00";
const T2: &str = "2026-12-02T10:00:00+00:00";

fn rules(min: &str) -> camerata_rules::RuleSet {
    let mut rule = camerata_rules::bare_rule("FLOOR-1", "test-fixture");
    rule.min_severity = Some(min.to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    set
}

fn row(path: &str, severity: &str) -> Finding {
    Finding {
        repo: "acme/app".to_string(),
        path: path.to_string(),
        line: 3,
        rule_id: "FLOOR-1".to_string(),
        severity: severity.to_string(),
        snippet: path.to_string(),
        kind: Some(FindingKind::Defect),
        ..Finding::default()
    }
}

fn saved(rows: Vec<Finding>) -> ScanReport {
    let mut report = ScanReport::gated(&["acme/app".to_string()]);
    report.gated = false;
    report.findings = rows;
    report.normalize_loaded();
    report
}

fn mark(report: &ScanReport, at: usize) -> Option<&str> {
    report.findings[at]
        .captures
        .get(RAISED_ON_LOAD_CAPTURE)
        .map(String::as_str)
}

#[test]
fn a_saved_row_below_its_rules_minimum_is_raised_once_with_a_note_and_a_mark() {
    let mut report = saved(vec![row("a.rs", "medium"), row("b.rs", "critical")]);
    assert!(settle_saved_report(&mut report, &rules("high"), None, T1));
    assert_eq!(report.findings[0].severity, "high");
    assert_eq!(recorded_adjustments(&report.findings[0]).len(), 1);
    assert_eq!(mark(&report, 0), Some(T1));
    assert_eq!(report.findings[1].severity, "critical");
    assert_eq!(mark(&report, 1), None, "nothing raised it");
    let once = report.clone();
    assert!(!settle_saved_report(&mut report, &rules("high"), None, T2));
    assert_eq!(report.findings, once.findings, "a second time does nothing");
}

/// Only critical and high are decided row by row: a raise below that needs no second look.
#[test]
fn a_raise_that_stays_below_high_is_not_marked() {
    let mut report = saved(vec![row("a.rs", "low")]);
    assert!(settle_saved_report(&mut report, &rules("medium"), None, T1));
    assert_eq!(report.findings[0].severity, "medium");
    assert_eq!(mark(&report, 0), None);
}

#[test]
fn a_severity_the_reviewer_chose_is_never_moved() {
    let mut edited = row("a.rs", "low");
    edited
        .captures
        .insert(REVIEWER_FIELDS_CAPTURE.to_string(), "severity".to_string());
    let mut added = row("b.rs", "medium");
    added.captures.insert(
        PROVENANCE_CAPTURE.to_string(),
        REVIEWER_PROVENANCE.to_string(),
    );
    let mut rows = vec![edited, added];
    assert!(!settle_rows(&mut rows, Some(&rules("high"))));
    assert_eq!(rows[0].severity, "low");
    assert_eq!(rows[1].severity, "medium");
    let set = rules("high");
    for f in &rows {
        assert_eq!(
            crate::severity_bounds::bounded_severity(f, Some(&set)),
            f.severity,
            "the exporters leave it too"
        );
    }
}

/// A recheck brings the run's own rows back at their old severity: a row the reviewer has already
/// seen as high is not asked about again, and one they have not is.
#[test]
fn a_replaced_report_keeps_what_the_reviewer_has_already_seen() {
    let mut old = saved(vec![row("a.rs", "medium")]);
    settle_saved_report(&mut old, &rules("high"), None, T1);
    let mut new = saved(vec![row("a.rs", "medium"), row("b.rs", "medium")]);
    settle_saved_report(&mut new, &rules("high"), Some(&old), T2);
    assert_eq!(mark(&new, 0), Some(T1), "seen as high since T1");
    assert_eq!(mark(&new, 1), Some(T2), "raised now");
}

/// The copy of the report kept in memory answers the same reads as the saved one, so it has the
/// same severities, notes, marks and tree.
#[test]
fn the_copy_in_memory_takes_the_severity_the_note_the_mark_and_the_tree() {
    let mut in_memory = saved(vec![row("a.rs", "medium"), row("b.rs", "low")]);
    in_memory.attach_tree();
    let mut settled = in_memory.clone();
    settle_saved_report(&mut settled, &rules("high"), None, T1);
    copy_settled(&mut in_memory, &settled);
    assert_eq!(in_memory.findings[0].severity, "high");
    assert_eq!(recorded_adjustments(&in_memory.findings[0]).len(), 1);
    assert_eq!(mark(&in_memory, 0), Some(T1));
    assert_eq!(in_memory.findings, settled.findings);
    let tree = |r: &ScanReport| serde_json::to_value(&r.tree).unwrap();
    assert_eq!(tree(&in_memory), tree(&settled));

    // A row the new inspection found high by itself has a mark and no other change.
    let mut in_memory = saved(vec![row("a.rs", "high")]);
    let mut settled = in_memory.clone();
    mark_raised_since(&mut settled, [&saved(vec![row("a.rs", "medium")])], T2);
    copy_settled(&mut in_memory, &settled);
    assert_eq!(mark(&in_memory, 0), Some(T2));
}

/// The newest inspection that had the row counts, and a mark of an earlier one stays.
#[test]
fn a_row_is_compared_with_the_last_inspection_that_had_it() {
    let marked = |at: &str| {
        let mut f = row("a.rs", "high");
        f.captures
            .insert(RAISED_ON_LOAD_CAPTURE.to_string(), at.to_string());
        f
    };
    let after = |now: &str, earlier: Vec<Finding>| {
        let earlier: Vec<ScanReport> = earlier.into_iter().map(|f| saved(vec![f])).collect();
        let mut report = saved(vec![row("a.rs", now)]);
        mark_raised_since(&mut report, &earlier, T2);
        mark(&report, 0).map(str::to_string)
    };
    assert_eq!(
        after("high", vec![row("a.rs", "medium")]).as_deref(),
        Some(T2)
    );
    assert_eq!(
        after("critical", vec![row("a.rs", "high")]).as_deref(),
        Some(T2)
    );
    assert_eq!(after("high", vec![marked(T1)]).as_deref(), Some(T1));
    assert_eq!(
        after("high", vec![row("a.rs", "high"), row("a.rs", "medium")]),
        None
    );
    assert_eq!(
        after("high", vec![row("b.rs", "high"), row("a.rs", "low")]).as_deref(),
        Some(T2)
    );
    assert_eq!(after("medium", vec![row("a.rs", "low")]), None);
}

#[test]
fn a_decision_counts_only_when_it_came_after_the_raise() {
    let mut f = row("a.rs", "high");
    assert!(!raised_after(&f, T1), "never raised");
    f.captures
        .insert(RAISED_ON_LOAD_CAPTURE.to_string(), T2.to_string());
    assert!(raised_after(&f, T1));
    assert!(!raised_after(&f, "2026-12-03T10:00:00Z"));
    assert!(
        raised_after(&f, "some day"),
        "an unreadable time never counts"
    );
}

#[test]
fn the_draft_of_the_same_inspection_takes_the_settled_severities_and_another_does_not() {
    let mut report = saved(vec![row("a.rs", "medium")]);
    report.provenance.finished_at = T1.to_string();
    let draft = serde_json::json!({ "audit": report });
    settle_saved_report(&mut report, &rules("high"), None, T2);
    let mut same = draft.clone();
    refresh_draft(&mut same, &report);
    assert_eq!(same["audit"]["findings"][0]["severity"], "high");
    let mut other = draft.clone();
    other["audit"]["provenance"]["finished_at"] = T2.into();
    refresh_draft(&mut other, &report);
    assert_eq!(other["audit"]["findings"][0]["severity"], "medium");
}

/// A departure is lowered to the usual ceiling, or to the higher one its rule allows, and stays as
/// it is while the rules are not known.
#[test]
fn a_departure_is_settled_by_its_own_rules_ceiling_and_never_without_the_rules() {
    let mut f = row("a.rs", "high");
    f.kind = serde_json::from_value(serde_json::json!({
        "kind": "deviation", "deviating_sites": 1, "convention_label": "the usual way"
    }))
    .ok();
    assert!(f.kind.is_some(), "the kind reads");
    let settled = |ceiling: Option<&str>| {
        let mut rule = camerata_rules::bare_rule(&f.rule_id, "test-fixture");
        rule.deviation_ceiling = ceiling.map(str::to_string);
        let mut set = camerata_rules::RuleSet::default();
        set.push(rule);
        let mut rows = vec![f.clone()];
        settle_rows(&mut rows, Some(&set));
        rows.remove(0).severity
    };
    assert_eq!(settled(None), "medium");
    assert_eq!(settled(Some("high")), "high");
    let mut rows = vec![f.clone()];
    assert!(!settle_rows(&mut rows, None));
    assert_eq!(rows, vec![f.clone()]);
}

/// An invented id that was sorted under a library rule has that rule's bounds here too, as the
/// export gives it. Otherwise the export would refuse a saved inspection that nothing can settle.
#[test]
fn a_row_sorted_under_a_library_rule_is_settled_by_that_rule() {
    let mut sorted = row("a.rs", "medium");
    sorted.rule_id = "AI-SOMETHING".to_string();
    sorted.captures.insert(
        crate::rule_fit::RULE_FIT_CAPTURE.to_string(),
        "FLOOR-1".to_string(),
    );
    let rules = rules("high");
    let mut report = saved(vec![sorted]);
    assert!(settle_saved_report(&mut report, &rules, None, T1));
    assert_eq!(report.findings[0].severity, "high");
    assert_eq!(
        report.findings[0].severity,
        super::super::bounded_severity(&report.findings[0], Some(&rules))
    );
}
