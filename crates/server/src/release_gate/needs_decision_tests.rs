//! Outside review item 2: every critical and every unsure finding needs a recorded decision
//! before a client package leaves. A real package is built through `assemble_package` around a
//! stand-in PDF, like the gate's other tests, so these run without Typst.

use std::collections::HashMap;

use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{build_report_json, finding_key, render_data_json, DispositionWire};
use camerata_api_types::review::{EscalationReason, EscalationState};

pub(crate) fn package_with(
    report: ScanReport,
    dispositions: &HashMap<String, DispositionWire>,
) -> ProductPackage {
    let sealed = report.seal();
    let options = client_options();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, dispositions);
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

/// A critical the group reviewer wanted but the review budget left below the line, for a reason
/// that is not one of the severe ones.
fn critical_below_the_line() -> Finding {
    let mut f = Finding {
        repo: "acme/portal".to_string(),
        path: "src/admin.rs".to_string(),
        line: 40,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "critical".to_string(),
        snippet: "run(format!(\"drop {}\", name))".to_string(),
        detail: "A table name goes into SQL by string building.".to_string(),
        ..Finding::default()
    };
    f.review.escalation_state = EscalationState::BelowTheLine;
    f.review.escalation_reason = Some(EscalationReason::NeedsMoreCode);
    f
}

/// A medium the finder was unsure about.
fn unsure_medium() -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: "src/cache.rs".to_string(),
        line: 7,
        rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
        severity: "medium".to_string(),
        snippet: "cache.get(key)".to_string(),
        detail: "The key may come from a request.".to_string(),
        needs_review: true,
        confidence: Some("needs-review".to_string()),
        ..Finding::default()
    }
}

pub(crate) fn report_with(extra: Finding) -> ScanReport {
    let mut report = scan_report();
    report.findings.push(extra);
    report
}

pub(crate) fn decided(row: &Finding, state: &str) -> HashMap<String, DispositionWire> {
    HashMap::from([(
        finding_key(row),
        DispositionWire {
            state: state.to_string(),
            reason: "read it in person".to_string(),
            ..DispositionWire::default()
        },
    )])
}

pub(crate) fn decision_problems(failure: &GateFailure) -> Vec<&Problem> {
    failure
        .report
        .checks
        .iter()
        .filter(|o| o.check == CheckId::CriticalOrUnsureWithoutDecision)
        .flat_map(|o| o.problems.iter())
        .collect()
}

#[test]
fn a_critical_below_the_line_with_no_decision_is_refused_and_named() {
    let package = package_with(report_with(critical_below_the_line()), &HashMap::new());
    match release(package) {
        Err(ReleaseError::Blocked(failure)) => {
            let problems = decision_problems(&failure);
            assert_eq!(problems.len(), 1, "{:?}", failure.report);
            assert!(
                problems[0].location.contains("src/admin.rs line 40"),
                "{}",
                problems[0].location
            );
            assert!(failure.to_string().contains("src/admin.rs line 40"));
            assert!(
                problems[0].message.contains("critical"),
                "{}",
                problems[0].message
            );
            assert!(
                problems[0]
                    .message
                    .contains("together with the other rows of its Fix"),
                "{}",
                problems[0].message
            );
        }
        other => panic!("an undecided critical must block the release: {other:?}"),
    }
}

#[test]
fn the_same_critical_passes_once_it_carries_a_decision() {
    for state in ["Confirmed", "Ignored", "TechDebt", "FalsePositive"] {
        let row = critical_below_the_line();
        let package = package_with(report_with(row.clone()), &decided(&row, state));
        let released = release(package);
        assert!(released.is_ok(), "state {state}: {:?}", released.err());
    }
}

#[test]
fn an_unsure_medium_with_no_decision_is_refused_and_named() {
    let package = package_with(report_with(unsure_medium()), &HashMap::new());
    match release(package) {
        Err(ReleaseError::Blocked(failure)) => {
            let problems = decision_problems(&failure);
            assert_eq!(problems.len(), 1, "{:?}", failure.report);
            assert!(
                problems[0].location.contains("src/cache.rs line 7"),
                "{}",
                problems[0].location
            );
            assert!(
                problems[0].message.contains("unsure"),
                "{}",
                problems[0].message
            );
        }
        other => panic!("an undecided unsure row must block the release: {other:?}"),
    }
}

#[test]
fn an_unsure_medium_passes_once_it_carries_a_decision() {
    let row = unsure_medium();
    let package = package_with(report_with(row.clone()), &decided(&row, "Confirmed"));
    let released = release(package);
    assert!(released.is_ok(), "{:?}", released.err());
}

#[test]
fn a_sure_medium_with_no_decision_is_not_forced() {
    // The base report's row is a medium; add a sure medium beside it. (A high is a major problem
    // and is forced like a critical, #1133: `major_decision_tests.rs`.)
    let mut sure_medium = unsure_medium();
    sure_medium.needs_review = false;
    sure_medium.confidence = Some("high".to_string());
    let package = package_with(report_with(sure_medium), &HashMap::new());
    assert!(package.critical_or_unsure_without_decision.is_empty());
    let released = release(package);
    assert!(released.is_ok(), "{:?}", released.err());
}

#[test]
fn an_internal_package_may_carry_the_undecided_rows() {
    let sealed = report_with(critical_below_the_line()).seal();
    let options = ReportOptions {
        internal: true,
        ..client_options()
    };
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let report = gate_report(
        &package,
        &zip_package(&package, &package.pdf).unwrap(),
        true,
    );
    assert!(
        !report
            .checks
            .iter()
            .any(|o| o.check == CheckId::CriticalOrUnsureWithoutDecision && !o.problems.is_empty()),
        "{report:?}"
    );
}

#[test]
fn the_export_panel_lists_the_rows_the_gate_refuses() {
    use camerata_api_types::review_view::HoldReason;
    let mut report = report_with(critical_below_the_line());
    report.findings.push(unsure_medium());
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let view = holds::gate_holds(&reviewed);
    let listed: Vec<(HoldReason, String)> = view
        .held
        .iter()
        .map(|h| (h.reason, h.path.clone()))
        .collect();
    assert!(
        listed.contains(&(
            HoldReason::CriticalWithoutDecision,
            "src/admin.rs".to_string()
        )),
        "{listed:?}"
    );
    assert!(
        listed.contains(&(
            HoldReason::UnsureWithoutDecision,
            "src/cache.rs".to_string()
        )),
        "{listed:?}"
    );
    // The same rows are kept out of a batch decision, so each is decided in person.
    let held = holds::hold_set(&reviewed);
    assert_eq!(held.awaiting_a_ruling.len(), 2, "{held:?}");
}

/// The review budget and the reviewed count are printed in the PDF's data and in the workbook, in
/// the same words, so a blank "Reviewed in person" cell is explained.
#[test]
fn the_reviewed_count_is_in_the_pdf_and_the_workbook_and_the_budget_in_the_workbook_only() {
    let row = critical_below_the_line();
    // A real run carries its review tree, which holds the budget.
    let mut report = report_with(row.clone());
    report.attach_tree();
    let package = package_with(report, &decided(&row, "Confirmed"));
    let budget = package.report_json.escalations.review_line.clone();
    assert!(
        budget.starts_with("1 place was reviewed in person."),
        "{budget}"
    );
    let tree_budget = package
        .report_json
        .counts
        .review
        .review_budget
        .expect("the review tree holds the budget");
    assert!(tree_budget > 0);
    assert!(!budget.contains("review budget"), "{budget}");
    assert!(package.data_json.contains(&budget), "the PDF data");
    // The budget itself is for the reader of the workbook.
    let cells = xlsx_strings(&package.xlsx).expect("the workbook strings");
    let said = format!("review budget for this inspection is {tree_budget} places");
    assert!(
        cells.iter().any(|c| c.contains(&said)),
        "the workbook: {cells:?}"
    );
    // And the template prints it.
    let template = include_str!("../../templates/audit_report.typ");
    assert!(template.contains("d.escalations.review_line"));
}

/// The PDF's reviewed count is the workbook's count of "Reviewed in person" cells on All problems.
#[test]
fn the_reviewed_count_equals_the_workbooks_reviewed_in_person_cells() {
    let row = critical_below_the_line();
    let package = package_with(report_with(row.clone()), &decided(&row, "Confirmed"));
    let grid = xlsx_sheet_grid(&package.xlsx, crate::xlsx_export::vocabulary::ALL_PROBLEMS)
        .expect("All problems");
    let header_at = grid
        .iter()
        .position(|r| {
            r.iter()
                .any(|c| c == crate::xlsx_export::vocabulary::H_REVIEWED_IN_PERSON)
        })
        .expect("the header row");
    let col = grid[header_at]
        .iter()
        .position(|c| c == crate::xlsx_export::vocabulary::H_REVIEWED_IN_PERSON)
        .unwrap();
    let yes = grid[header_at + 1..]
        .iter()
        .filter(|r| r.get(col).is_some_and(|c| !c.is_empty()))
        .count();
    assert_eq!(yes, 1);
    assert_eq!(package.report_json.counts.review.reviewed_in_person, yes);
}

/// The compiled PDF itself prints the line (skipped where Typst is not installed).
#[tokio::test]
async fn the_compiled_pdf_prints_the_review_line() {
    if !camerata_test_env::typst_on_path() {
        eprintln!("skipped: typst is not on PATH");
        return;
    }
    let row = critical_below_the_line();
    let mut report = report_with(row.clone());
    report.attach_tree();
    let package = package_with(report, &decided(&row, "Confirmed"));
    let pdf = crate::report_export::compile_pdf_from_data(
        &crate::release_gate::ReleaseAssembly::for_tests(),
        &package.data_json,
    )
    .await
    .expect("the PDF compiles");
    let text = pdf_extract::extract_text_from_mem(&pdf).unwrap_or_default();
    let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let line = squeeze(&package.report_json.escalations.review_line);
    assert!(squeeze(&text).contains(&line), "{text}");
}

/// The gate reads the severity the package SHOWS: a rule's minimum severity is applied again at
/// export, so a row stored below critical can print as critical. It needs a decision too.
#[test]
fn a_row_the_exports_show_at_critical_through_a_rule_floor_needs_a_decision() {
    let mut rule = camerata_rules::bare_rule("SYN-FLOOR-1", "security");
    rule.min_severity = Some("critical".to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    let row = Finding {
        repo: "acme/portal".to_string(),
        path: "src/floor.rs".to_string(),
        line: 3,
        rule_id: "SYN-FLOOR-1".to_string(),
        severity: "low".to_string(),
        snippet: "let x = 1;".to_string(),
        detail: "A synthetic problem under a rule with a critical floor.".to_string(),
        kind: Some(camerata_api_types::audit::FindingKind::Defect),
        ..Finding::default()
    };
    let report = report_with(row);
    // The base report's high is decided, so the floor row is the only one the gate holds.
    let base_high = decided(&report.findings[0], "Confirmed");
    let sealed = report.seal();
    let options = client_options();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &base_high);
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
    assert_eq!(
        package
            .findings_export
            .shown_major_site_ids()
            .values()
            .filter(|why| **why == needs_decision::Why::Critical)
            .count(),
        1,
        "the rule floor shows the row at critical"
    );
    assert_eq!(package.critical_or_unsure_without_decision.len(), 1);
    assert!(
        package.critical_or_unsure_without_decision[0]
            .location
            .contains("src/floor.rs line 3"),
        "{:?}",
        package.critical_or_unsure_without_decision
    );
}

pub(crate) fn node_record(
    key: &str,
    state: camerata_api_types::decisions::DecisionState,
    id: &str,
    parent: Option<&str>,
) -> camerata_api_types::decisions::Decision {
    use camerata_api_types::decisions::{Decision, Scope};
    Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: key.to_string(),
        state,
        reason: "r".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: parent.map(str::to_string),
        decided_by: "reviewer".to_string(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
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

/// A group record that comes after the reviewer's own decision overwrites it: the critical is
/// undecided again, and the gate refuses.
#[test]
fn a_group_record_after_a_personal_decision_does_not_decide_a_critical() {
    use camerata_api_types::decisions::DecisionState;
    // An escalated row: a group record on it reads as PersonallyReviewed in the overlay.
    let mut row = critical_below_the_line();
    row.review.escalation_state = EscalationState::Escalated;
    let sealed = report_with(row).seal();
    let key = sealed
        .findings
        .iter()
        .find(|f| f.path == "src/admin.rs")
        .unwrap()
        .site_key
        .clone();
    let personal = node_record(&key, DecisionState::Confirmed, "dec-1", None);
    let mut node = node_record("", DecisionState::FalsePositive, "dec-0", None);
    node.scope = camerata_api_types::decisions::Scope::Node("n".to_string());
    node.applies_to = vec![key.clone()];
    let group = node_record(&key, DecisionState::FalsePositive, "dec-2", Some("dec-0"));
    let own =
        crate::report_export::apply_overlay(&sealed, std::slice::from_ref(&personal), &[], &[]);
    assert!(needs_decision::undecided(&own.report().findings, &own)
        .next()
        .is_none());
    let overwritten =
        crate::report_export::apply_overlay(&sealed, &[personal, node, group], &[], &[]);
    let rows: Vec<_> =
        needs_decision::undecided(&overwritten.report().findings, &overwritten).collect();
    assert_eq!(
        rows.len(),
        1,
        "an inherited record is not a decision in person"
    );
    // And a decided critical is still kept out of a batch.
    assert!(holds::hold_set(&own).kept_out_of_a_batch.contains(&key));
}

/// A row the workbook prints as Confidence Low through a needs-review confidence needs a decision.
#[test]
fn a_needs_review_confidence_alone_makes_a_row_unsure() {
    let mut row = unsure_medium();
    row.needs_review = false;
    row.confidence = Some("needs-review".to_string());
    let package = package_with(report_with(row), &HashMap::new());
    assert_eq!(package.critical_or_unsure_without_decision.len(), 1);
}

// ── a severity edit on the row is the reviewer's decision (Zach, 2026-11-20: "If I manually update
// the severity at all, that is my decision regardless.") ─────────────────────────────────────────

use camerata_api_types::edits::{Edit, EditField};
use camerata_api_types::review_view::{CorrectionRef, EngineCheckError, EngineCheckVerdict};

const EDIT_AT: &str = "2026-11-20T10:00:00Z";
const CHECK_RUN: &str = "insp-1";

pub(crate) fn edit_on(n: usize, f: &Finding, field: EditField, old: &str, new: &str) -> Edit {
    Edit {
        id: format!("edit-{n:06}"),
        key: f.site_key.clone(),
        field,
        old: old.to_string(),
        new: new.to_string(),
        reason: "the reviewer judged it".to_string(),
        by: "reviewer".to_string(),
        at: EDIT_AT.to_string(),
        run_id: CHECK_RUN.to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(&f.rule_id, &f.snippet),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

pub(crate) fn sealed_row(sealed: &crate::onboard::SealedReport, path: &str) -> Finding {
    sealed
        .findings
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("no row in {path}"))
        .clone()
}

pub(crate) fn package_of_reviewed(
    reviewed: &crate::report_export::ReviewedReport,
) -> ProductPackage {
    let options = client_options();
    let json = build_report_json(reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

/// The base report's high row at src/db.rs, with an edit applied to it.
/// The gate tests' base report with its one row rated high, as the severity edits here start from.
fn high_base() -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.findings[0].severity = "high".to_string();
    report
}

fn base_row_edited(
    field: EditField,
    old: &str,
    new: &str,
) -> (
    crate::onboard::SealedReport,
    crate::report_export::ReviewedReport,
    Edit,
) {
    let sealed = high_base().seal();
    let row = sealed_row(&sealed, "src/db.rs");
    let edit = edit_on(1, &row, field, old, new);
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
    (sealed, reviewed, edit)
}

/// Review door: a high row the reviewer raised to critical in Review is decided by that edit.
#[test]
fn a_review_severity_edit_to_critical_releases_the_row() {
    let (_, reviewed, _) = base_row_edited(EditField::Severity, "high", "critical");
    let row = sealed_row(reviewed.report(), "src/db.rs");
    assert_eq!(row.severity, "critical", "the edit is applied");
    assert!(
        needs_decision::undecided(&reviewed.report().findings, &reviewed)
            .next()
            .is_none(),
        "the reviewer's own severity edit is the decision"
    );
    let package = package_of_reviewed(&reviewed);
    assert!(
        package.critical_or_unsure_without_decision.is_empty(),
        "{:?}",
        package.critical_or_unsure_without_decision
    );
    let released = release(package);
    assert!(released.is_ok(), "{:?}", released.err());
}

/// Whatever the direction: an unsure row the reviewer moved up or down is decided too.
#[test]
fn a_severity_edit_in_either_direction_decides_an_unsure_row() {
    for (old, new) in [("medium", "high"), ("medium", "low")] {
        let sealed = report_with(unsure_medium()).seal();
        let row = sealed_row(&sealed, "src/cache.rs");
        let edit = edit_on(1, &row, EditField::Severity, old, new);
        let reviewed =
            crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
        let package = package_of_reviewed(&reviewed);
        assert!(
            package.critical_or_unsure_without_decision.is_empty(),
            "{old} to {new}: {:?}",
            package.critical_or_unsure_without_decision
        );
    }
}

/// An edit to wording or location is not a severity decision.
#[test]
fn an_edit_of_another_field_is_not_a_decision() {
    for (field, old, new) in [
        (EditField::Headline, "", "A new headline"),
        (EditField::Detail, "", "A new explanation"),
        (EditField::Fix, "", "A new fix"),
    ] {
        let sealed = report_with(critical_below_the_line()).seal();
        let row = sealed_row(&sealed, "src/admin.rs");
        let edit = edit_on(1, &row, field, old, new);
        let reviewed =
            crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
        let package = package_of_reviewed(&reviewed);
        assert_eq!(
            package.critical_or_unsure_without_decision.len(),
            1,
            "{field:?} edit must not decide the critical"
        );
    }
}

/// A discarded severity edit is not applied, so it decides nothing.
#[test]
fn a_discarded_severity_edit_is_not_a_decision() {
    let sealed = high_base().seal();
    let row = sealed_row(&sealed, "src/db.rs");
    let mut edit = edit_on(1, &row, EditField::Severity, "high", "critical");
    edit.discarded_at = Some(EDIT_AT.to_string());
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[edit], &[]);
    // The row is still high (a major problem) and still undecided: the gate forces it (#1133).
    let undecided: Vec<(String, needs_decision::Why)> =
        needs_decision::undecided(&reviewed.report().findings, &reviewed)
            .map(|(f, why)| (f.path.clone(), why))
            .collect();
    assert_eq!(
        undecided,
        vec![("src/db.rs".to_string(), needs_decision::Why::High)]
    );
    assert_eq!(sealed_row(reviewed.report(), "src/db.rs").severity, "high");
}

/// Engine Check door: the correction the verdict names is a severity edit, and it decides the row
/// as well as answering the No.
#[test]
fn an_engine_check_severity_correction_to_critical_releases_the_row() {
    let (sealed, _, edit) = base_row_edited(EditField::Severity, "high", "critical");
    let row = sealed_row(&sealed, "src/db.rs");
    let verdict = EngineCheckVerdict {
        key: row.site_key,
        run_id: CHECK_RUN.to_string(),
        right: false,
        wrong: Some(EngineCheckError::WrongSeverity),
        correction: Some(CorrectionRef::Edit(edit.id.clone())),
        by: "reviewer".to_string(),
        at: "2026-11-20T09:00:00Z".to_string(),
        carried_from: None,
    };
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[])
            .with_engine_check(crate::engine_check::EngineCheckEvidence::Recorded {
                run_id: CHECK_RUN.to_string(),
                verdicts: vec![verdict],
                edits: vec![edit],
            });
    assert!(
        crate::release_gate::holds::gate_holds(&reviewed)
            .held
            .is_empty(),
        "{:?}",
        crate::release_gate::holds::gate_holds(&reviewed).held
    );
    let released = release(package_of_reviewed(&reviewed));
    assert!(released.is_ok(), "{:?}", released.err());
}

/// A group decision on the row is not the reviewer's own; their own severity edit on the same row is.
#[test]
fn an_own_severity_edit_counts_beside_an_inherited_group_record() {
    use camerata_api_types::decisions::{DecisionState, Scope};
    let sealed = report_with(unsure_medium()).seal();
    let row = sealed_row(&sealed, "src/cache.rs");
    let key = row.site_key.clone();
    let mut node = node_record("", DecisionState::Confirmed, "dec-0", None);
    node.scope = Scope::Node("n".to_string());
    node.applies_to = vec![key.clone()];
    let group = node_record(&key, DecisionState::Confirmed, "dec-2", Some("dec-0"));
    let records = [node, group];
    let without_edit = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    assert_eq!(
        needs_decision::undecided(&without_edit.report().findings, &without_edit).count(),
        1,
        "a group record alone is not a decision in person"
    );
    let edit = edit_on(1, &row, EditField::Severity, "medium", "low");
    let with_edit = crate::report_export::apply_overlay(&sealed, &records, &[edit], &[]);
    assert_eq!(
        needs_decision::undecided(&with_edit.report().findings, &with_edit).count(),
        0
    );
}

/// The gate's text must be true for every hold it is shown on: it names only what releases the row.
#[test]
fn the_problem_text_names_only_ways_that_release_the_row() {
    for row in [critical_below_the_line(), unsure_medium()] {
        let package = package_with(report_with(row), &HashMap::new());
        let message = package.critical_or_unsure_without_decision[0]
            .message
            .clone();
        assert!(
            message.contains("confirm it, mark it a false positive or set its severity"),
            "{message}"
        );
        assert!(
            !message.contains("correct it"),
            "an edit of the wording does not release the row: {message}"
        );
    }
}

/// The exports record the row as decided by the severity edit.
#[test]
fn the_exports_record_a_severity_edit_as_the_decision() {
    let (_, reviewed, edit) = base_row_edited(EditField::Severity, "high", "critical");
    let package = package_of_reviewed(&reviewed);
    let decisions: serde_json::Value = serde_json::from_slice(
        &crate::report_export::decisions_file::decisions_json(&reviewed).unwrap(),
    )
    .unwrap();
    let rows = decisions["decisions"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0]["id"], "severity-set-000001");
    assert!(
        !rows[0].to_string().contains(&edit.id),
        "edit ids stay out of json/decisions.json"
    );
    assert_eq!(rows[0]["scope"], "site");
    assert_eq!(rows[0]["state"], "severity_set");
    assert_eq!(rows[0]["has_reason"], true);
    assert_eq!(rows[0]["reason"], "", "reviewer text stays in the store");
    let label = "Severity set by the reviewer";
    // The report's rows (the PDF's summary reads their counts, and the CSV and the workbook print
    // them) say who decided; the PDF's own review line counts the place as read in person.
    let report_text = serde_json::to_string(&package.report_json).unwrap();
    assert!(
        report_text.contains(label),
        "the report rows say who decided"
    );
    assert!(
        package
            .report_json
            .escalations
            .review_line
            .starts_with("1 place was reviewed in person."),
        "{}",
        package.report_json.escalations.review_line
    );
    let cells = xlsx_strings(&package.xlsx).expect("the workbook strings");
    assert!(
        cells.iter().any(|c| c.contains(label)),
        "the workbook says who decided"
    );
    // No em or en dashes, no serial commas in the words.
    assert!(!label.contains('\u{2014}') && !label.contains('\u{2013}'));
}

// ── round 1 review: the released package, forged marks, stale edits, counts ─────────────────

/// A row the finder was unsure of, with no model confidence (a row with one is an AI-tier row and
/// is held again for having no published citation, which a severity edit does not lift).
fn doubted_row() -> Finding {
    let mut f = unsure_medium();
    f.confidence = None;
    f
}

fn all_problems_cell(zip: &[u8], path: &str, header: &str) -> String {
    let entries = read_zip_entries(zip).unwrap();
    let xlsx = entries
        .iter()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .map(|(_, bytes)| bytes.clone())
        .unwrap();
    let grid = xlsx_sheet_grid(&xlsx, "All problems").expect("All problems sheet");
    let col = grid[0]
        .iter()
        .position(|h| h == header)
        .unwrap_or_else(|| panic!("no {header} column in {:?}", grid[0]));
    let row = grid
        .iter()
        .skip(1)
        .find(|r| r.iter().any(|c| c.contains(path)))
        .unwrap_or_else(|| panic!("no row for {path}"));
    row[col].clone()
}

fn findings_row(zip: &[u8], path: &str) -> serde_json::Value {
    let entries = read_zip_entries(zip).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    v["findings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["path"] == path)
        .unwrap_or_else(|| panic!("no json/inspection.json row for {path}"))
        .clone()
}

/// Review round 1, item 1: an unsure row the reviewer released by a severity edit ships as a
/// decided row, not as "Needs a decision". Ruling: a severity edit is the reviewer's decision.
#[test]
fn a_released_unsure_row_reads_as_decided_not_as_needs_a_decision() {
    // The doubt is the engine's statement and exports as it is, as on a Confirmed unsure row;
    // the reviewer's ruling is the label, the Decision so far cell and the severity_set record.
    for row in [doubted_row(), unsure_medium()] {
        let sealed = report_with(row.clone()).seal();
        let sealed_row = sealed_row(&sealed, "src/cache.rs");
        let edit = edit_on(1, &sealed_row, EditField::Severity, "medium", "high");
        let reviewed =
            crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
        let released = release(package_of_reviewed(&reviewed)).expect("released");
        let json = findings_row(&released.bytes, "src/cache.rs");
        let label = json["disposition_label"].as_str().unwrap_or_default();
        assert!(label.starts_with("Severity set by the reviewer"), "{json}");
        assert!(!label.starts_with("Needs a decision"), "{json}");
        assert_eq!(
            all_problems_cell(&released.bytes, "src/cache.rs", "Decision so far"),
            "Severity set by the reviewer",
            "{json}"
        );
        // The same hedge values a Confirmed unsure row exports.
        let confirmed = package_with(report_with(row.clone()), &decided(&row, "Confirmed"));
        let confirmed_zip = release(confirmed).expect("released");
        let c = findings_row(&confirmed_zip.bytes, "src/cache.rs");
        assert_eq!(json["needs_review"], c["needs_review"], "{json} {c}");
        assert_eq!(json["confidence"], c["confidence"], "{json} {c}");
        assert_eq!(json["needs_review"], true, "{json}");
        assert_eq!(json["confidence"], "needs-review", "{json}");
    }
}

/// The decided count agrees too: on the real unsure row, an internal export counts the flagged
/// row as decided once the reviewer set its severity.
#[test]
fn the_decided_count_includes_the_real_unsure_row_with_a_severity_edit() {
    let sealed = report_with(unsure_medium()).seal();
    let row = sealed_row(&sealed, "src/cache.rs");
    let edit = edit_on(1, &row, EditField::Severity, "medium", "high");
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
    let options = ReportOptions {
        internal: true,
        ..client_options()
    };
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).unwrap();
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in".to_vec()),
    )
    .unwrap();
    let strings = xlsx_strings(&package.xlsx).unwrap();
    assert!(
        strings
            .iter()
            .any(|c| c == "1 row flagged as a possible false positive, 1 decided"),
        "{:?}",
        strings
            .iter()
            .filter(|c| c.contains("flagged"))
            .collect::<Vec<_>>()
    );
}

/// The severity edit lifts the reviewer-doubt hedge only: unverified evidence, junk text and a
/// put-back row stay held.
#[test]
fn a_severity_edit_does_not_lift_the_other_holds() {
    use crate::report_export::{is_held_for_review, Disposition};
    for capture in [
        crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE,
        crate::junk_finding::JUNK_CONTENT_CAPTURE,
        crate::engine_discard::ENGINE_RESTORED_CAPTURE,
    ] {
        let mut f = unsure_medium();
        f.captures.insert(capture.to_string(), "x".to_string());
        f.captures.insert(
            crate::report_export::overlay::REVIEWER_FIELDS_CAPTURE.to_string(),
            "severity".to_string(),
        );
        assert!(is_held_for_review(&f, Disposition::Unresolved), "{capture}");
    }
    let mut plain = unsure_medium();
    plain.captures.insert(
        crate::report_export::overlay::REVIEWER_FIELDS_CAPTURE.to_string(),
        "severity".to_string(),
    );
    assert!(!is_held_for_review(&plain, Disposition::Unresolved));
    let mut headline_only = unsure_medium();
    headline_only.captures.insert(
        crate::report_export::overlay::REVIEWER_FIELDS_CAPTURE.to_string(),
        "headline".to_string(),
    );
    assert!(is_held_for_review(&headline_only, Disposition::Unresolved));
}

/// Item 5: only a real stored edit counts. A sealed row that already carries the reviewer-edit
/// marks (forged or carried over by a merge) is still held.
#[test]
fn a_sealed_row_with_forged_edit_marks_is_still_held() {
    let mut row = critical_below_the_line();
    row.captures.insert(
        crate::report_export::overlay::REVIEWER_FIELDS_CAPTURE.to_string(),
        "severity".to_string(),
    );
    row.captures.insert(
        crate::report_export::overlay::REVIEWER_EDITED_CAPTURE.to_string(),
        "edit-999999".to_string(),
    );
    let sealed = report_with(row).seal();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[], &[]);
    assert_eq!(
        needs_decision::undecided(&reviewed.report().findings, &reviewed).count(),
        1,
        "a forged mark is not a decision"
    );
    assert_eq!(
        package_of_reviewed(&reviewed)
            .critical_or_unsure_without_decision
            .len(),
        1
    );
}

/// Item 6: a stale severity edit (the row changed since) is not applied and decides nothing.
#[test]
fn a_stale_severity_edit_does_not_decide_the_row() {
    let sealed = report_with(critical_below_the_line()).seal();
    let row = sealed_row(&sealed, "src/admin.rs");
    let mut edit = edit_on(1, &row, EditField::Severity, "critical", "high");
    edit.fingerprint_at_edit = "not-the-rows-fingerprint".to_string();
    let reviewed = crate::report_export::apply_overlay(&sealed, &[], &[edit], &[]);
    assert_eq!(reviewed.stale_edits().len(), 1);
    assert_eq!(
        needs_decision::undecided(&reviewed.report().findings, &reviewed).count(),
        1
    );
}

/// Item 7: the counts agree with the Decision so far cell. A flagged row decided only by a
/// severity edit counts as decided in the internal workbook's possible-false-positive tally.
#[test]
fn the_counts_agree_with_decision_so_far_for_a_severity_edit() {
    // The calibration doubt flags the row as a possible false positive.
    let row = doubted_row();
    let sealed = report_with(row).seal();
    let row = sealed_row(&sealed, "src/cache.rs");
    let edit = edit_on(1, &row, EditField::Severity, "medium", "high");
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
    let options = ReportOptions {
        internal: true,
        ..client_options()
    };
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).unwrap();
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in".to_vec()),
    )
    .unwrap();
    let strings = xlsx_strings(&package.xlsx).unwrap();
    assert!(
        strings
            .iter()
            .any(|c| c == "1 row flagged as a possible false positive, 1 decided"),
        "a severity edit decides the flagged row: {:?}",
        strings
            .iter()
            .filter(|c| c.contains("flagged"))
            .collect::<Vec<_>>()
    );
}

/// Item 7, medium row with no record: the cell, the label and the open count agree.
#[test]
fn a_sure_medium_with_a_severity_edit_reads_decided_everywhere() {
    let mut row = doubted_row();
    row.needs_review = false;
    let sealed = report_with(row).seal();
    let row = sealed_row(&sealed, "src/cache.rs");
    let edit = edit_on(1, &row, EditField::Severity, "medium", "high");
    let reviewed =
        crate::report_export::apply_overlay(&sealed, &[], std::slice::from_ref(&edit), &[]);
    let released = release(package_of_reviewed(&reviewed)).expect("released");
    let json = findings_row(&released.bytes, "src/cache.rs");
    assert!(
        json["disposition_label"]
            .as_str()
            .or_else(|| json["disposition"].as_str())
            .unwrap_or_default()
            .starts_with("Severity set by the reviewer"),
        "{json}"
    );
    assert_eq!(
        all_problems_cell(&released.bytes, "src/cache.rs", "Decision so far"),
        "Severity set by the reviewer"
    );
}

/// Item 8: the actual strings the exports print carry no em or en dash and no serial comma.
#[test]
fn the_strings_the_exports_print_for_a_severity_edit_follow_the_text_rules() {
    let (_, reviewed, _) = base_row_edited(EditField::Severity, "high", "critical");
    let package = package_of_reviewed(&reviewed);
    let decisions =
        String::from_utf8(crate::report_export::decisions_file::decisions_json(&reviewed).unwrap())
            .unwrap();
    let report_text = serde_json::to_string(&package.report_json).unwrap();
    let sealed = report_with(critical_below_the_line()).seal();
    let undecided =
        package_of_reviewed(&crate::report_export::apply_overlay(&sealed, &[], &[], &[]));
    let problem = undecided.critical_or_unsure_without_decision[0]
        .message
        .clone();
    for text in [&decisions, &report_text, &problem] {
        assert!(!text.contains('\u{2014}') && !text.contains('\u{2013}'));
    }
    let strings = xlsx_strings(&package.xlsx).unwrap();
    for s in strings
        .iter()
        .filter(|s| s.contains("Severity set by the reviewer"))
    {
        assert!(!s.contains('\u{2014}') && !s.contains('\u{2013}'), "{s}");
        assert!(!s.contains(", and ") && !s.contains(", or "), "{s}");
    }
    assert!(
        problem.contains("confirm it, mark it a false positive or set its severity"),
        "{problem}"
    );
    assert!(!problem.contains("positive, or"), "{problem}");
    assert!(!crate::xlsx_export::vocabulary::SEVERITY_SET_BY_REVIEWER.contains(','));
}

/// Held through a REAL gate block: the release gate run on a real package whose critical row has no
/// decision refuses for that alone, and a run finished with that refusal is saved held (incomplete
/// on disk, no reason, the flag set, read as held), while any other refusal is incomplete with its
/// reason.
#[test]
#[serial_test::serial(process_env)]
fn a_real_gate_block_over_an_undecided_critical_holds_the_run() {
    use crate::run_store::{finish_run, read_record, ExportRefusal, RunState, RunStatus};
    let (_state, _guard) = crate::ai_audit::rejection_reason_tests::state_dir();
    let report = report_with(critical_below_the_line());
    let failure = match release(package_with(report.clone(), &HashMap::new())) {
        Err(ReleaseError::Blocked(failure)) => failure,
        other => panic!("an undecided critical must block the release: {other:?}"),
    };
    assert!(
        failure.report.only_missing_decisions(),
        "{:?}",
        failure.report
    );
    let dir = tempfile::tempdir().unwrap();
    let store = crate::ai_audit::rejection_reason_tests::new_run(dir.path());
    let id = store.run_id();
    let sealed = report.seal();
    assert!(sealed.incomplete_reasons().is_empty());
    finish_run(&store, &sealed, false, ExportRefusal::HeldForDecisions).unwrap();
    drop(store);
    let record = read_record(&id).unwrap();
    assert_eq!(record.status, RunStatus::Incomplete);
    assert!(record.incomplete_reasons.is_empty());
    assert!(record.export_held());
    assert_eq!(
        record.state(crate::run_store::Liveness::None),
        RunState::ExportHeld
    );
}

// ── a decision on a Fix covers its critical and unsure rows (#611) ──────────────────────────────

/// A second critical row, in another file, so a Fix can hold an outlier.
fn second_critical() -> Finding {
    let mut f = critical_below_the_line();
    f.path = "src/billing.rs".to_string();
    f.line = 12;
    f.snippet = "run(format!(\"drop {}\", table))".to_string();
    f
}

/// The undecided rows of `reviewed`, as their paths.
pub(crate) fn undecided_paths(reviewed: &crate::report_export::ReviewedReport) -> Vec<String> {
    let mut paths: Vec<String> = needs_decision::undecided(&reviewed.report().findings, reviewed)
        .map(|(f, _)| f.path.clone())
        .collect();
    paths.sort();
    paths
}

/// The two critical rows of a sealed report, by key: (admin, billing).
fn two_critical_keys(sealed: &ScanReport) -> (String, String) {
    let key = |path: &str| {
        sealed
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key
            .clone()
    };
    (key("src/admin.rs"), key("src/billing.rs"))
}

/// A node decision on `node_id` that covers `covered` and leaves `left_out` out, with the
/// per-site record it writes for each covered row.
pub(crate) fn group_decision(
    node_id: &str,
    covered: &[&str],
    left_out: &[&str],
) -> Vec<camerata_api_types::decisions::Decision> {
    use camerata_api_types::decisions::{DecisionState, Scope};
    let mut node = node_record(node_id, DecisionState::Confirmed, "dec-0", None);
    node.scope = Scope::Node(node_id.to_string());
    node.applies_to = covered.iter().map(|k| k.to_string()).collect();
    node.except = left_out.iter().map(|k| k.to_string()).collect();
    let mut records = vec![node];
    for (i, key) in covered.iter().enumerate() {
        records.push(node_record(
            key,
            DecisionState::Confirmed,
            &format!("dec-0.{i:05}"),
            Some("dec-0"),
        ));
    }
    records
}

#[test]
fn a_fix_decision_covers_its_critical_rows() {
    let mut report = report_with(critical_below_the_line());
    report.findings.push(second_critical());
    let sealed = report.seal();
    let (admin, billing) = two_critical_keys(&sealed);
    let records = group_decision("fix:0123456789ab", &[&admin, &billing], &[]);
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    assert_eq!(undecided_paths(&reviewed), Vec::<String>::new());
}

#[test]
fn a_sub_group_decision_covers_its_critical_rows_too() {
    let sealed = report_with(critical_below_the_line()).seal();
    let (admin, _) = two_critical_keys_one(&sealed);
    let records = group_decision("sub:SEC-NO-RAW-SQL-CONCAT-1/3", &[&admin], &[]);
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    assert_eq!(undecided_paths(&reviewed), Vec::<String>::new());
}

fn two_critical_keys_one(sealed: &ScanReport) -> (String, ()) {
    let key = sealed
        .findings
        .iter()
        .find(|f| f.path == "src/admin.rs")
        .unwrap()
        .site_key
        .clone();
    (key, ())
}

/// Which group decisions do not count any more, and why, as every screen reads it from the gate: a
/// raise since, code the export did not find since, a kind of group that never covers such a row. A
/// decision made on the row itself, one made since and one on a row that needs none are not.
#[test]
fn the_gate_says_which_group_decision_stopped_and_why() {
    use crate::export_recheck::RECHECK_SINCE_CAPTURE;
    use crate::onboard::evidence_check::EVIDENCE_UNVERIFIED_CAPTURE;
    use crate::severity_bounds::settle::RAISED_ON_LOAD_CAPTURE;
    use camerata_api_types::decisions::WhyStopped::{self, *};
    const FIX: &str = "fix:0123456789ab";
    const RULE: &str = "rule:SEC-NO-RAW-SQL-CONCAT-1";
    let (before, after) = ("2020-01-01T00:00:00Z", "2099-01-01T00:00:00Z");
    let marked = |mut f: Finding, marks: &[(&str, &str)]| {
        for (name, value) in marks {
            f.captures.insert(name.to_string(), value.to_string());
        }
        f
    };
    let critical = critical_below_the_line;
    let mut plain = critical();
    plain.severity = "medium".to_string();
    let not_found = |at| {
        [
            (EVIDENCE_UNVERIFIED_CAPTURE, "x"),
            (RECHECK_SINCE_CAPTURE, at),
        ]
    };
    let cases: Vec<(&str, Finding, &str, Option<WhyStopped>)> = vec![
        ("counts", critical(), FIX, None),
        (
            "raised since",
            marked(critical(), &[(RAISED_ON_LOAD_CAPTURE, after)]),
            FIX,
            Some(SeverityWentUp),
        ),
        (
            "raised before",
            marked(critical(), &[(RAISED_ON_LOAD_CAPTURE, before)]),
            FIX,
            None,
        ),
        (
            "raised since",
            marked(critical(), &[(RAISED_ON_LOAD_CAPTURE, after)]),
            RULE,
            Some(SeverityWentUp),
        ),
        ("a rule", critical(), RULE, Some(NeedsItsOwn)),
        ("an unsure row", unsure_medium(), RULE, Some(NeedsItsOwn)),
        ("a plain row", plain.clone(), RULE, None),
        (
            "not found since",
            marked(plain.clone(), &not_found(after)),
            FIX,
            Some(CodeNotFound),
        ),
        (
            "a group never answers it",
            marked(plain, &not_found(before)),
            FIX,
            Some(CodeNotFound),
        ),
        (
            "the row itself",
            marked(critical(), &[(RAISED_ON_LOAD_CAPTURE, after)]),
            "",
            None,
        ),
    ];
    for (case, row, node, why) in cases {
        let path = row.path.clone();
        let sealed = report_with(row).seal();
        let key = &sealed
            .findings
            .iter()
            .find(|f| f.path == path)
            .unwrap()
            .site_key;
        let mut records = group_decision(node, &[key], &[]);
        if node.is_empty() {
            records = vec![node_record(key, records[0].state.clone(), "dec-1", None)];
        }
        let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
        let gate = holds::gate_holds(&reviewed);
        let held = gate.held.iter().find(|h| h.key == *key);
        assert_eq!(held.and_then(|h| h.stopped), why, "{case} {node}");
        assert_eq!(held.is_some(), why.is_some(), "{case} {node}");
        if let Some((held, why)) = held.zip(why) {
            assert!(held.detail.ends_with(&why.decide_again()), "{held:?}");
        }
    }
}

/// The outlier the reviewer left out of the Fix decision stays undecided: the gate refuses it.
#[test]
fn a_fix_decision_leaves_an_outlier_undecided() {
    let mut report = report_with(critical_below_the_line());
    report.findings.push(second_critical());
    let sealed = report.seal();
    let (admin, billing) = two_critical_keys(&sealed);
    let records = group_decision("fix:0123456789ab", &[&admin], &[&billing]);
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    assert_eq!(
        undecided_paths(&reviewed),
        vec!["src/billing.rs".to_string()]
    );
}

/// Only a Fix or a rule group is read as the reviewer looking at the rows: a rule, an area and a
/// place are not.
#[test]
fn a_rule_area_or_place_decision_still_does_not_decide_a_critical() {
    let sealed = report_with(critical_below_the_line()).seal();
    let (admin, _) = two_critical_keys_one(&sealed);
    for node in [
        "rule:SEC-NO-RAW-SQL-CONCAT-1",
        "cat:security",
        "place:0123456789ab",
    ] {
        let records = group_decision(node, &[&admin], &[]);
        let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
        assert_eq!(
            undecided_paths(&reviewed),
            vec!["src/admin.rs".to_string()],
            "{node}"
        );
    }
}

/// A revoked Fix decision decides nothing, and neither does an inherited record whose node
/// record does not list the row.
#[test]
fn a_revoked_or_unlisted_fix_decision_does_not_decide_a_critical() {
    let sealed = report_with(critical_below_the_line()).seal();
    let (admin, _) = two_critical_keys_one(&sealed);
    let mut revoked = group_decision("fix:0123456789ab", &[&admin], &[]);
    for r in &mut revoked {
        r.revoked_at = Some("2026-11-05T09:00:00Z".to_string());
    }
    let reviewed = crate::report_export::apply_overlay(&sealed, &revoked, &[], &[]);
    assert_eq!(undecided_paths(&reviewed), vec!["src/admin.rs".to_string()]);
    let mut unlisted = group_decision("fix:0123456789ab", &[&admin], &[]);
    unlisted[0].applies_to.clear();
    let reviewed = crate::report_export::apply_overlay(&sealed, &unlisted, &[], &[]);
    assert_eq!(undecided_paths(&reviewed), vec!["src/admin.rs".to_string()]);
}

/// A Fix decision on one row does not decide a row that was only part of a rule decision: the
/// gate follows the row's own record to the node it came from.
#[test]
fn a_fix_decision_elsewhere_does_not_decide_a_row_inherited_from_a_rule() {
    use camerata_api_types::decisions::Scope;
    let mut report = report_with(critical_below_the_line());
    report.findings.push(second_critical());
    let sealed = report.seal();
    let (admin, billing) = two_critical_keys(&sealed);
    // The rule decision covers admin; the Fix decision (a different node) covers billing.
    let mut records = group_decision("rule:SEC-NO-RAW-SQL-CONCAT-1", &[&admin], &[]);
    let mut fix = group_decision("fix:0123456789ab", &[&billing], &[]);
    for r in &mut fix {
        r.id = r.id.replace("dec-0", "dec-9");
        if r.inherited_from.is_some() {
            r.inherited_from = Some("dec-9".to_string());
        }
        if r.scope != Scope::Site {
            r.scope = Scope::Node("fix:0123456789ab".to_string());
        }
    }
    records.extend(fix);
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    assert_eq!(undecided_paths(&reviewed), vec!["src/admin.rs".to_string()]);
}

// ── a row shown at critical only at export is held and listed (#615) ────────────────────────────

/// A stored-medium row the export raises to critical (its Row id is in the shown set) is listed
/// by the panel's hold list, as the gate's own check refuses it, so a screen that skips held rows
/// in a bulk action skips it too.
#[test]
fn a_row_shown_critical_only_at_export_is_listed_as_held() {
    use camerata_api_types::review_view::HoldReason;
    let mut row = unsure_medium();
    row.needs_review = false;
    row.confidence = None;
    let sealed = report_with(row).seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let key = sealed
        .findings
        .iter()
        .find(|f| f.path == "src/cache.rs")
        .unwrap()
        .site_key
        .clone();
    let reasons = |view: &camerata_api_types::review_view::ExportGateView| -> Vec<HoldReason> {
        view.held
            .iter()
            .filter(|h| h.key == key)
            .map(|h| h.reason)
            .collect()
    };
    assert!(reasons(&holds::gate_holds(&reviewed)).is_empty());
    let shown = std::collections::HashMap::from([(
        crate::report_export::site_id(&key),
        needs_decision::Why::Critical,
    )]);
    assert_eq!(
        reasons(&holds::gate_holds_with_shown(&reviewed, &shown)),
        vec![HoldReason::CriticalWithoutDecision]
    );
    // The gate's own check agrees: it refuses the same row.
    let shown_refs: std::collections::HashMap<&str, needs_decision::Why> =
        shown.iter().map(|(id, why)| (id.as_str(), *why)).collect();
    let problems = needs_decision::critical_or_unsure_without_decision(
        &reviewed.report().findings,
        &reviewed,
        &shown_refs,
    );
    assert_eq!(problems.len(), 1);
}

/// The shown-critical pass reads a rule's floor: a stored-medium defect of a rule whose floor is
/// critical is shown critical, so the gate holds it.
#[test]
fn a_rule_floor_makes_a_stored_medium_defect_shown_critical() {
    let mut rule = camerata_rules::bare_rule("FLOOR-1", "test-fixture");
    rule.min_severity = Some("critical".to_string());
    let mut set = camerata_rules::RuleSet::default();
    set.push(rule);
    let mut row = unsure_medium();
    row.needs_review = false;
    row.confidence = None;
    row.rule_id = "FLOOR-1".to_string();
    row.kind = Some(camerata_api_types::audit::FindingKind::Defect);
    let sealed = report_with(row).seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let floor_key = sealed
        .findings
        .iter()
        .find(|f| f.rule_id == "FLOOR-1")
        .unwrap()
        .site_key
        .clone();
    let shown = crate::xlsx_export::shown_major_site_ids_of(&reviewed, Some(&set));
    assert!(shown.keys.contains(&floor_key), "{shown:?}");
    assert_eq!(
        shown.ids.get(&crate::report_export::site_id(&floor_key)),
        Some(&needs_decision::Why::Critical),
        "{shown:?}"
    );
    assert!(
        !crate::xlsx_export::shown_major_site_ids_of(&reviewed, None)
            .keys
            .contains(&floor_key)
    );
}

// ── what asking every row costs near the end of a review (#683) ─────────────────────────────

/// The budget of asking every one of 4,000 decided rows whether a person decided it, in reference
/// units of the work meter (`review_view/work_meter.rs`). It costs 1 to 5 units; with the decisions
/// in force worked out again for each row it cost thousands.
const ASKED_BUDGET_UNITS: u64 = 60;

/// Every row of a large report decided, by each kind of record: the answer is the rule's and asking
/// it does not read all the records for each row.
#[test]
fn asking_every_decided_row_reads_the_records_once() {
    use camerata_api_types::decisions::{Decision, DecisionState, Scope};
    const ROWS: usize = 4_000;
    let rows = (0..ROWS)
        .map(|i| {
            crate::review_view::test_support::row(
                "SEC-AUTHZ-4",
                &format!("src/f{i}.rs"),
                9,
                "critical",
            )
        })
        .collect();
    let sealed = crate::review_view::test_support::sealed(rows, |_| {});
    let record = |id: String, key: &str, scope: Scope, parent: Option<&str>| Decision {
        ruling_scope: None,
        id,
        key: key.to_string(),
        state: DecisionState::Confirmed,
        reason: "read in the code".to_string(),
        scope,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: parent.map(str::to_string),
        decided_by: "reviewer".to_string(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    };
    let keys: Vec<&str> = sealed
        .findings
        .iter()
        .map(|f| f.site_key.as_str())
        .collect();
    let node = |id: &str, on: &str, slot: usize| {
        let mut d = record(id.to_string(), on, Scope::Node(on.to_string()), None);
        d.applies_to = keys
            .iter()
            .skip(slot)
            .step_by(4)
            .map(|k| k.to_string())
            .collect();
        d
    };
    // In fours: decided on the row, with its rule group, with its rule, and not at all.
    let mut records = vec![
        node("on-group", "sub:SEC-AUTHZ-4/0", 1),
        node("on-rule", "rule:SEC-AUTHZ-4", 2),
    ];
    for (i, key) in keys.iter().enumerate() {
        let parent = match i % 4 {
            0 => None,
            1 => Some("on-group"),
            2 => Some("on-rule"),
            _ => continue,
        };
        records.push(record(format!("dec-{i}"), key, Scope::Site, parent));
    }
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    let findings = &reviewed.report().findings;
    let asked = crate::review_view::work_meter::metered(|| {
        needs_decision::undecided(findings, &reviewed)
            .map(|(f, _)| f.site_key.as_str())
            .collect::<std::collections::HashSet<_>>()
    });
    for (i, key) in keys.iter().enumerate() {
        assert_eq!(asked.value.contains(key), i % 4 >= 2, "row {i}");
    }
    for f in findings {
        let in_force = camerata_api_types::decisions::effective_by_key(reviewed.records());
        assert_eq!(
            reviewed.record_in_force(&f.site_key).map(|d| &d.id),
            in_force.get(f.site_key.as_str()).map(|d| &d.id)
        );
        if f.path.ends_with("f40.rs") {
            break;
        }
    }
    eprintln!(
        "{ROWS} rows asked: {} reference units of a budget of {ASKED_BUDGET_UNITS} ({:?} wall, \
         not asserted)",
        asked.units, asked.elapsed
    );
    assert!(asked.units <= ASKED_BUDGET_UNITS, "{} units", asked.units);
}
