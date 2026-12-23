//! #911 across repositories (PR 933, EM ruling round 1, must-fix 1): the workbook's Not checked
//! sheet and the JSON's `rules_not_run` hold one merged row per rule. When the rule did not run on
//! any repository, that row carries the shared builder's text with the findings of every
//! repository added up, never the first repository's own text.

use camerata_api_types::not_checked::not_reviewed_with_findings_from_other_checks;

use crate::scan_ledger::RuleTier;

const A: &str = "acme/api";
const B: &str = "acme/web";
/// A Semgrep-backed rule, so its pass is the commodity taint pass.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PASS: &str = "commodity taint pass";

/// Two repositories, the tool rule recorded on each as "ran, 0 findings" before the preview pass,
/// `findings.0` and `findings.1` rows under the rule's id from another check on each, reconciled
/// with the tool invoked on the repositories in `invoked`.
fn reconciled(findings: (usize, usize), invoked: &[&str]) -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[A.to_string(), B.to_string()]);
    for (repo, n) in [(A, findings.0), (B, findings.1)] {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 3, 0);
        for line in 1..=n {
            report.findings.push(crate::onboard::Finding {
                repo: repo.to_string(),
                path: "app.py".to_string(),
                line,
                rule_id: RULE.to_string(),
                severity: "high".to_string(),
                snippet: "q = \"SELECT * FROM t WHERE id = \" + id".to_string(),
                detail: "A query built by concatenation.".to_string(),
                ..crate::onboard::Finding::default()
            });
        }
    }
    let mut attempted: std::collections::HashMap<String, std::collections::HashSet<&'static str>> =
        std::collections::HashMap::new();
    for repo in [A, B] {
        let tools = attempted.entry(repo.to_string()).or_default();
        if invoked.contains(&repo) {
            tools.insert("semgrep");
        }
    }
    crate::reconcile_external_tool_ledger(&mut report, &attempted, None);
    report
}

fn excluded_reason(report: &crate::onboard::ScanReport) -> String {
    report
        .ledger
        .excluded_rules()
        .iter()
        .find(|(id, _)| *id == RULE)
        .map(|(_, reason)| reason.to_string())
        .unwrap_or_else(|| {
            panic!(
                "{RULE} is listed as not checked: {:?}",
                report.ledger.excluded_rules()
            )
        })
}

fn reviewed(report: &crate::onboard::ScanReport) -> crate::report_export::ReviewedReport {
    crate::report_export::ReviewedReport::unreviewed(
        &report.clone().seal(),
        &std::collections::HashMap::new(),
    )
}

fn workbook_strings(report: &crate::onboard::ScanReport) -> String {
    let bytes = crate::xlsx_export::build_workbook(
        &reviewed(report),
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
    shared
}

/// The row text as the client reads it (#1726): the tool's name in place of its pass's.
fn client(text: &str) -> String {
    text.replace(PASS, "the Semgrep check")
}

/// Red first: the merged row of a rule that ran on neither repository reads the builder's text
/// with the findings added up, in the ledger, the workbook and the JSON, and the integrity gate
/// still reads it as a tool that did not run. (0, 1) once missed the text, (1, 1) once said "The
/// finding" for two.
#[test]
fn the_merged_row_counts_the_findings_of_every_repository() {
    for (findings, total) in [((0, 1), 1), ((1, 0), 1), ((1, 1), 2)] {
        let expected = not_reviewed_with_findings_from_other_checks(PASS, total);
        let report = reconciled(findings, &[]);

        let reason = excluded_reason(&report);
        assert_eq!(reason, expected, "{findings:?}");
        assert_eq!(
            crate::integrity_gate::SkipClass::classify(Some(&reason)),
            crate::integrity_gate::SkipClass::ToolFailed,
            "{findings:?}: {reason}"
        );

        let json = crate::report_export::build_report_json(
            &reviewed(&report),
            None,
            &crate::report_export::ReportOptions::default(),
        );
        let row = json
            .rules_not_run
            .iter()
            .find(|r| r.rule_id == RULE)
            .unwrap_or_else(|| panic!("{RULE} in rules_not_run: {:?}", json.rules_not_run));
        assert_eq!(row.reason, client(&expected), "{findings:?}");

        assert!(
            workbook_strings(&report).contains(&client(&expected)),
            "{findings:?}: the Not checked sheet carries {expected:?}"
        );
    }
}

/// Pinned: the tool ran on one repository and not on the other. The rule is checked in part, and
/// its row names the repository it was not run for with that repository's own text and count.
#[test]
fn a_tool_that_ran_on_one_repository_names_the_other_with_its_own_text() {
    let report = reconciled((0, 1), &[A]);
    let reason = excluded_reason(&report);
    let expected = format!(
        "checked on {A} only; not run for {B}: {}",
        not_reviewed_with_findings_from_other_checks(PASS, 1)
    );
    assert_eq!(reason, expected);
    assert!(workbook_strings(&report).contains(&client(&expected)));
}

/// The tool ran on one repository only, so only that one's comment for it was overruled.
#[test]
fn a_comment_for_a_tool_counts_only_on_the_repository_the_tool_ran_on() {
    for (invoked, want) in [(vec![A], 1), (vec![A, B], 2), (vec![], 0)] {
        let mut report = reconciled((1, 0), &invoked);
        for repo in [A, B] {
            let files = [("app.py".to_string(), "run(x)  # nosemgrep\n".to_string())];
            let places = crate::client_suppressions::find(repo, &files);
            assert_eq!(places.len(), 1);
            report.ledger.record_client_suppressions(repo, places);
        }
        assert_eq!(
            report.ledger.client_suppressions_found(),
            want,
            "{invoked:?}"
        );
        assert!(report
            .ledger
            .client_suppression_places()
            .all(|p| invoked.contains(&p.repo.as_str())));
    }
}
