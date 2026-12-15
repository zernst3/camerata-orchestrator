//! #1133: a major problem is one rated critical or high, and the owner decides every one before a
//! client package leaves. The release gate refuses an undecided high with the same rules as an
//! undecided critical: a decision on the row itself, a severity edit on the row or a decision on
//! its Fix or rule group (#611) counts; a rule, an area or a place decision does not.
//!
//! [`high_report`] is the base report of the gate tests with its one row (`src/db.rs` line 12)
//! rated high.

use std::collections::HashMap;

use super::needs_decision_tests::{
    decided, decision_problems, edit_on, group_decision, package_of_reviewed, package_with,
    sealed_row, undecided_paths,
};
use super::tests::scan_report;
use super::*;
use crate::report_export::{build_report_json, render_data_json};
use camerata_api_types::edits::EditField;
use camerata_api_types::review_view::HoldReason;

const HIGH_PATH: &str = "src/db.rs";

/// The gate tests' base report with its one row rated high: undecided, it is a major problem.
fn high_report() -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.findings[0].severity = "high".to_string();
    report
}

fn high_key(sealed: &crate::onboard::SealedReport) -> String {
    sealed_row(sealed, HIGH_PATH).site_key
}

#[test]
fn an_undecided_high_is_refused_and_named() {
    let package = package_with(high_report(), &HashMap::new());
    assert_eq!(
        package.critical_or_unsure_without_decision.len(),
        1,
        "{:?}",
        package.critical_or_unsure_without_decision
    );
    match release(package) {
        Err(ReleaseError::Blocked(failure)) => {
            let problems = decision_problems(&failure);
            assert_eq!(problems.len(), 1, "{:?}", failure.report);
            assert!(
                problems[0].location.contains("src/db.rs line 12"),
                "{}",
                problems[0].location
            );
            assert!(
                problems[0].message.starts_with(
                    "this finding is shown at high severity, and no reviewer decision"
                ),
                "{}",
                problems[0].message
            );
        }
        other => panic!("an undecided high must block the release: {other:?}"),
    }
}

#[test]
fn the_same_high_passes_once_it_carries_a_decision() {
    let report = high_report();
    for state in ["Confirmed", "Ignored", "TechDebt", "FalsePositive"] {
        let row = report.findings[0].clone();
        let package = package_with(report.clone(), &decided(&row, state));
        let released = release(package);
        assert!(released.is_ok(), "state {state}: {:?}", released.err());
    }
}

/// A severity edit on the row is the reviewer's decision, whichever way it moved.
#[test]
fn a_severity_edit_on_a_high_decides_it_whichever_way_it_moved() {
    for new in ["medium", "low", "critical"] {
        let sealed = high_report().seal();
        let row = sealed_row(&sealed, HIGH_PATH);
        let edit = edit_on(1, &row, EditField::Severity, "high", new);
        let reviewed =
            crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
        assert_eq!(undecided_paths(&reviewed), Vec::<String>::new(), "{new}");
        let released = release(package_of_reviewed(&reviewed));
        assert!(released.is_ok(), "{new}: {:?}", released.err());
    }
}

/// An edit of another field is not a decision: the high is still refused.
#[test]
fn an_edit_of_another_field_does_not_decide_a_high() {
    let sealed = high_report().seal();
    let row = sealed_row(&sealed, HIGH_PATH);
    let edit = edit_on(1, &row, EditField::Detail, &row.detail, "reworded");
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
    assert_eq!(undecided_paths(&reviewed), vec![HIGH_PATH.to_string()]);
}

/// #611: a decision on the high's Fix or rule group covers it; a rule, an area or a place
/// decision does not.
#[test]
fn a_fix_or_rule_group_decision_covers_a_high_and_a_wider_group_does_not() {
    let sealed = high_report().seal();
    let key = high_key(&sealed);
    for node in ["fix:0123456789ab", "sub:SEC-NO-RAW-SQL-CONCAT-1/3"] {
        let records = group_decision(node, &[&key], &[]);
        let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
        assert_eq!(undecided_paths(&reviewed), Vec::<String>::new(), "{node}");
    }
    for node in [
        "rule:SEC-NO-RAW-SQL-CONCAT-1",
        "cat:security",
        "place:0123456789ab",
    ] {
        let records = group_decision(node, &[&key], &[]);
        let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
        assert_eq!(
            undecided_paths(&reviewed),
            vec![HIGH_PATH.to_string()],
            "{node}"
        );
    }
}

/// The export panel lists the undecided high under its own reason, and a batch keeps it out.
#[test]
fn the_export_panel_lists_the_high_and_a_batch_keeps_it_out() {
    let sealed = high_report().seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let view = holds::gate_holds(&reviewed);
    let listed: Vec<(HoldReason, String)> = view
        .held
        .iter()
        .map(|h| (h.reason, h.path.clone()))
        .collect();
    assert_eq!(
        listed,
        vec![(HoldReason::HighWithoutDecision, HIGH_PATH.to_string())]
    );
    assert_eq!(
        HoldReason::HighWithoutDecision.phrase(),
        "high, no decision"
    );
    assert!(HoldReason::HighWithoutDecision.needs_own_decision());
    let key = high_key(&sealed);
    let needs_own = needs_decision::needs_own_decision_keys(
        &sealed.findings,
        &std::collections::HashSet::new(),
    );
    assert!(needs_own.contains(&key), "{needs_own:?}");
    let held = holds::hold_set(&reviewed);
    assert!(held.awaiting_a_ruling.contains(&key), "{held:?}");
    assert!(held.kept_out_of_a_batch.contains(&key), "{held:?}");
}

/// A row the exports show at high through a rule's severity floor needs a decision, whatever its
/// stored severity says.
#[test]
fn a_row_the_exports_show_at_high_through_a_rule_floor_needs_a_decision() {
    let mut rule = camerata_rules::bare_rule("SYN-FLOOR-HIGH-1", "security");
    rule.min_severity = Some("high".to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    let mut report = high_report();
    let decided_high = report.findings[0].clone();
    report.findings.push(crate::onboard::Finding {
        repo: "acme/portal".to_string(),
        path: "src/floor.rs".to_string(),
        line: 3,
        rule_id: "SYN-FLOOR-HIGH-1".to_string(),
        severity: "low".to_string(),
        snippet: "let x = 1;".to_string(),
        detail: "A synthetic problem under a rule with a high floor.".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..crate::onboard::Finding::default()
    });
    let sealed = report.seal();
    let options = client_options_for_tests();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(
        &sealed,
        &decided(&decided_high, "Confirmed"),
    );
    let json = build_report_json(&reviewed, Some(&set), &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        Some(&set),
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let locations: Vec<&str> = package
        .critical_or_unsure_without_decision
        .iter()
        .map(|p| p.location.as_str())
        .collect();
    assert_eq!(locations, vec!["src/floor.rs line 3"]);
    assert!(
        package.critical_or_unsure_without_decision[0]
            .message
            .starts_with("this finding is shown at high severity"),
        "{:?}",
        package.critical_or_unsure_without_decision
    );
}

/// The flag the methodology sentence rests on counts the high: it is false while the high is
/// undecided and true once it is decided.
#[test]
fn every_major_and_unsure_decided_reads_the_high() {
    let report = high_report();
    let row = report.findings[0].clone();
    let sealed = report.seal();
    let undecided = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let options = client_options_for_tests();
    let json = build_report_json(&undecided, None, &options);
    assert!(!json.counts.review.every_major_and_unsure_decided);
    let decided_view =
        crate::report_export::ReviewedReport::unreviewed(&sealed, &decided(&row, "Confirmed"));
    let json = build_report_json(&decided_view, None, &options);
    assert!(json.counts.review.every_major_and_unsure_decided);
}

/// A package or run saved before #1133 carries the flag under its old key,
/// `every_critical_and_unsure_decided`. Built for real and saved as JSON with the key renamed
/// back, it reads through the call the gate's count check makes on a package
/// (`serde_json::from_value::<ReportCounts>`, `counts_check`) to the same counts, for a true flag
/// and for a false one.
#[test]
fn a_counts_object_saved_under_the_old_key_reads_the_same_value() {
    let report = high_report();
    let row = report.findings[0].clone();
    let sealed = report.seal();
    let options = client_options_for_tests();
    for (dispositions, flag) in [(HashMap::new(), false), (decided(&row, "Confirmed"), true)] {
        let view = crate::report_export::ReviewedReport::unreviewed(&sealed, &dispositions);
        let counts = build_report_json(&view, None, &options).counts;
        assert_eq!(counts.review.every_major_and_unsure_decided, flag);
        let mut saved = serde_json::to_value(&counts).expect("the counts serialize");
        let review = saved["review"].as_object_mut().expect("a review object");
        let value = review
            .remove("every_major_and_unsure_decided")
            .expect("the new key is what an export writes");
        assert!(!review.contains_key("every_critical_and_unsure_decided"));
        review.insert("every_critical_and_unsure_decided".to_string(), value);
        let read: crate::report_export::ReportCounts =
            serde_json::from_value(saved).expect("a counts object under the old key reads");
        assert_eq!(read, counts, "the old key reads the same value ({flag})");
    }
}

/// The check's name, which the README's "Release checks" line prints, says "major".
#[test]
fn the_check_label_says_major() {
    assert_eq!(
        CheckId::CriticalOrUnsureWithoutDecision.label(),
        "reviewer decision on major and unsure findings"
    );
}

fn client_options_for_tests() -> ReportOptions {
    super::tests::client_options()
}
