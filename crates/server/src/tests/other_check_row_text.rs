//! #911 (the PO ruling on PR 899): a tool rule that did not run, but has findings under its id
//! that came from another check, is in the findings and in the Not checked list. Its Not checked
//! row says why, in the same words in the app, the PDF and the workbook, from one builder
//! ([`camerata_api_types::not_checked::not_reviewed_with_findings_from_other_checks`]).
//!
//! The app prints the pass disclosure as written (its own test is beside the banner); the PDF
//! prints it in the methodology's "Not checked in full in this inspection" list; the workbook prints the ledger
//! row on the Not checked sheet. All three are read here from one reconciled report.

use camerata_api_types::not_checked::not_reviewed_with_findings_from_other_checks;

use crate::scan_ledger::RuleTier;

const REPO: &str = "acme/app";
/// A Semgrep-backed rule, so its pass is the commodity taint pass.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PASS: &str = "commodity taint pass";

/// A report whose tool rule was recorded as "ran, 0 findings" before the preview pass, holding
/// `findings` rows under the rule's id from another check (a deterministic row), reconciled with
/// no tool invoked: the rule did not run.
fn reconciled_report(findings: usize) -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report
        .ledger
        .record_rule(REPO, RULE, RuleTier::ExternalTool, true, None, 3, 0);
    for line in 1..=findings {
        report.findings.push(crate::onboard::Finding {
            repo: REPO.to_string(),
            path: "app.py".to_string(),
            line,
            rule_id: RULE.to_string(),
            severity: "high".to_string(),
            snippet: "q = \"SELECT * FROM t WHERE id = \" + id".to_string(),
            detail: "A query built by concatenation.".to_string(),
            ..crate::onboard::Finding::default()
        });
    }
    let nothing_invoked: std::collections::HashSet<&str> = std::collections::HashSet::new();
    crate::reconcile_external_tool_ledger(&mut report, &nothing_invoked, None);
    report
}

/// The row text as the client reads it (#1726): the tool's name in place of its pass's.
fn client(text: &str) -> String {
    text.replace(PASS, "the Semgrep check")
}

/// The ledger row and the pass disclosure carry the builder's text, singular and plural, and
/// the findings stay.
#[test]
fn the_ledger_row_and_the_disclosure_say_the_findings_came_from_another_check() {
    for n in [1, 2] {
        let expected = not_reviewed_with_findings_from_other_checks(PASS, n);
        let report = reconciled_report(n);
        assert_eq!(
            report.findings.iter().filter(|f| f.rule_id == RULE).count(),
            n,
            "the findings stay on the report"
        );
        let row = report
            .ledger
            .rules()
            .find(|r| r.rule_id == RULE && r.repo == REPO)
            .expect("the rule's row");
        assert!(!row.ran, "{row:?}");
        assert_eq!(row.skip_reason.as_deref(), Some(expected.as_str()), "{n}");
        assert_eq!(
            report
                .ledger
                .excluded_rules()
                .iter()
                .filter(|(id, reason)| *id == RULE && *reason == expected)
                .count(),
            1,
            "the Not checked list names the rule with the text: {:?}",
            report.ledger.excluded_rules()
        );
        let disclosed: Vec<&crate::ai_audit::FailedPass> = report
            .failed_passes
            .iter()
            .filter(|f| f.reason.starts_with(RULE))
            .collect();
        assert_eq!(disclosed.len(), 1, "{:?}", report.failed_passes);
        assert_eq!(disclosed[0].reason, format!("{RULE}: {expected}"));
        // The state of the row says not reviewed once, never twice.
        match row.cell_state() {
            crate::scan_ledger::CellState::NotReviewed { reason } => assert_eq!(
                crate::report_export::pattern_cell_label(
                    &crate::scan_ledger::CellState::NotReviewed { reason }
                ),
                client(&expected)
            ),
            other => panic!("{RULE} is not reviewed: {other:?}"),
        }
    }
}

/// The checks that sort a not run reason read the text as a tool that did not run: a defect to
/// fix, never a justified skip.
#[test]
fn the_integrity_gate_reads_the_text_as_a_tool_that_did_not_run() {
    for n in [1, 2] {
        let text = not_reviewed_with_findings_from_other_checks(PASS, n);
        assert_eq!(
            crate::integrity_gate::SkipClass::classify(Some(&text)),
            crate::integrity_gate::SkipClass::ToolFailed,
            "{text}"
        );
        assert!(!crate::scan_ledger::is_out_of_scope_skip(Some(&text)));
    }
}

fn reviewed(report: &crate::onboard::ScanReport) -> crate::report_export::ReviewedReport {
    crate::report_export::ReviewedReport::unreviewed(
        &report.clone().seal(),
        &std::collections::HashMap::new(),
    )
}

/// The PDF prints the text in its "Not checked in full in this inspection" list, singular and plural.
#[test]
fn the_pdf_prints_the_text() {
    for n in [1, 2] {
        let expected = not_reviewed_with_findings_from_other_checks(PASS, n);
        let report = reconciled_report(n);
        for internal in [false, true] {
            let opts = crate::report_export::ReportOptions {
                internal,
                ..crate::report_export::ReportOptions::default()
            };
            let json = crate::report_export::build_report_json(&reviewed(&report), None, &opts);
            let line = json
                .methodology
                .failed_passes
                .iter()
                .find(|l| l.contains(RULE))
                .unwrap_or_else(|| {
                    panic!("the PDF names {RULE}: {:?}", json.methodology.failed_passes)
                });
            assert_eq!(
                line,
                &format!("The Semgrep check on {REPO}, {RULE}: {}", client(&expected)),
                "internal {internal}"
            );
        }
    }
}

/// The workbook's Not checked sheet prints the text on the rule's row, singular and plural.
#[test]
fn the_workbook_prints_the_text_on_the_not_checked_sheet() {
    for n in [1, 2] {
        let expected = not_reviewed_with_findings_from_other_checks(PASS, n);
        let report = reconciled_report(n);
        let bytes = crate::xlsx_export::build_workbook(
            &reviewed(&report),
            None,
            &crate::report_export::ReportOptions::default(),
        )
        .expect("the workbook");
        let mut archive =
            zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a workbook is a zip");
        let mut shared = String::new();
        std::io::Read::read_to_string(
            &mut archive
                .by_name("xl/sharedStrings.xml")
                .expect("shared strings"),
            &mut shared,
        )
        .expect("text");
        assert!(
            shared.contains(&client(&expected)),
            "the Not checked sheet carries {expected:?}"
        );
    }
}

/// A tool that was started on another repo and failed (a note that names no repo) is one failed
/// part for the pass; a rule here with findings from another check still gets its own line with
/// the row's text, so the app and the PDF carry it too.
#[test]
fn a_failed_tool_keeps_its_failed_part_and_the_rule_gets_its_own_line() {
    for n in [1, 2] {
        let expected = not_reviewed_with_findings_from_other_checks(PASS, n);
        let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
        report
            .ledger
            .record_rule(REPO, RULE, RuleTier::ExternalTool, true, None, 3, 0);
        for line in 1..=n {
            report.findings.push(crate::onboard::Finding {
                repo: REPO.to_string(),
                path: "app.py".to_string(),
                line,
                rule_id: RULE.to_string(),
                severity: "high".to_string(),
                ..crate::onboard::Finding::default()
            });
        }
        report.coverage_notes.push(crate::onboard::CoverageNote {
            tool_failed: true,
            repo: None,
            tool: "semgrep".to_string(),
            message: "semgrep produced no output".to_string(),
        });
        let nothing_invoked: std::collections::HashSet<&str> = std::collections::HashSet::new();
        crate::reconcile_external_tool_ledger(&mut report, &nothing_invoked, None);

        let row = report
            .ledger
            .rules()
            .find(|r| r.rule_id == RULE && r.repo == REPO)
            .expect("the rule's row");
        assert!(!row.ran, "{row:?}");
        assert_eq!(row.skip_reason.as_deref(), Some(expected.as_str()));
        assert!(
            report
                .failed_passes
                .iter()
                .any(|f| !f.scope_note && f.reason.starts_with(&format!("{PASS} failed"))),
            "the failed part stays: {:?}",
            report.failed_passes
        );
        assert!(
            report
                .failed_passes
                .iter()
                .any(|f| f.scope_note && f.reason == format!("{RULE}: {expected}")),
            "the rule gets its own line: {:?}",
            report.failed_passes
        );
    }
}
