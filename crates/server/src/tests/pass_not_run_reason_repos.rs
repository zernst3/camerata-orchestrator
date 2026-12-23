//! #999, PR 1029 round 1: a row or line that covers several repositories names why the pass did
//! not run only when the reason is true of every repository it joins, and never says "this
//! repository".
//!
//! The merged row the Not checked list, `rules_not_run` and the workbook read joins every
//! repository the rule did not run on, and a ledger entry of no single repository covers them
//! all. So the reason phrases name no repository, and the merged row, the merged entry and a
//! disclosure joined over several repositories take a reason only when every repository saved the
//! same one, decided by the saved reason and never by the form of the row's text.

use std::collections::HashMap;

use camerata_api_types::not_checked::PassNotRunWhy;

use crate::scan_ledger::RuleTier;

const API: &str = "acme/api";
const WEB: &str = "acme/web";
/// A Semgrep-backed rule, so its pass is the commodity taint pass.
const RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const PASS: &str = "commodity taint pass";
/// The tool's own words a note carries, which never reach the client text.
const TOOL_WORDS: &str = "semgrep exited 2 (fixture)";

/// How the pass did not run on one repository, as the preview pass meets it.
#[derive(Clone, Copy, Debug)]
enum Cause {
    /// The tool was never started for the repository.
    NotStarted,
    /// A note that the tool was started and failed.
    Failed,
    /// A note that the tool could not run on the repository.
    CouldNotRun,
}

fn note(repo: &str, cause: Cause) -> Option<crate::onboard::CoverageNote> {
    let tool_failed = match cause {
        Cause::NotStarted => return None,
        Cause::Failed => true,
        Cause::CouldNotRun => false,
    };
    Some(crate::onboard::CoverageNote {
        tool: "semgrep".to_string(),
        message: TOOL_WORDS.to_string(),
        repo: Some(repo.to_string()),
        tool_failed,
    })
}

fn finding(repo: &str, line: usize) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: repo.to_string(),
        path: format!("app{line}.py"),
        line,
        rule_id: RULE.to_string(),
        severity: "high".to_string(),
        snippet: "q = \"SELECT * FROM t WHERE id = \" + id".to_string(),
        detail: "A query built by concatenation.".to_string(),
        ..crate::onboard::Finding::default()
    }
}

/// Each repository with the tool rule recorded as "ran, 0 findings" before the preview pass,
/// `findings` rows under the rule's id from another check, and the tool not run for `cause`;
/// reconciled with the tool invoked on no repository.
fn at_the_preview_pass(repos: &[(&str, usize, Cause)]) -> crate::onboard::ScanReport {
    let names: Vec<String> = repos.iter().map(|(r, _, _)| r.to_string()).collect();
    let mut report = crate::onboard::ScanReport::gated(&names);
    for (repo, findings, cause) in repos {
        report
            .ledger
            .record_rule(repo, RULE, RuleTier::ExternalTool, true, None, 3, 0);
        for line in 1..=*findings {
            report.findings.push(finding(repo, line));
        }
        report.coverage_notes.extend(note(repo, *cause));
    }
    let nothing_invoked: std::collections::HashSet<&str> = std::collections::HashSet::new();
    crate::reconcile_external_tool_ledger(&mut report, &nothing_invoked, None);
    report
}

/// What the client reads about the rule.
struct Surfaces {
    /// The sealed report's Not checked list entry (the app's list).
    not_checked: String,
    /// The PDF's "Not checked in full in this inspection" lines naming the rule.
    pdf_lines: Vec<String>,
    /// `rules_not_run` of the PDF data, which `json/inspection.json` carries.
    json_not_run: String,
    /// The workbook's text.
    workbook: String,
}

fn surfaces(report: crate::onboard::ScanReport) -> Surfaces {
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let opts = crate::report_export::ReportOptions::default();
    let json = crate::report_export::build_report_json(&reviewed, None, &opts);
    let bytes = crate::xlsx_export::build_workbook(&reviewed, None, &opts).expect("the workbook");
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a workbook is a zip");
    let mut workbook = String::new();
    std::io::Read::read_to_string(
        &mut archive
            .by_name("xl/sharedStrings.xml")
            .expect("shared strings"),
        &mut workbook,
    )
    .expect("text");
    Surfaces {
        not_checked: sealed
            .ledger
            .excluded_rules()
            .iter()
            .find(|(id, _)| *id == RULE)
            .map(|(_, reason)| reason.to_string())
            .unwrap_or_else(|| {
                panic!(
                    "{RULE} is not checked: {:?}",
                    sealed.ledger.excluded_rules()
                )
            }),
        pdf_lines: json
            .methodology
            .failed_passes
            .iter()
            .filter(|l| l.contains(RULE))
            .cloned()
            .collect(),
        json_not_run: json
            .rules_not_run
            .iter()
            .find(|r| r.rule_id == RULE)
            .map(|r| r.reason.clone())
            .unwrap_or_else(|| panic!("{RULE} in rules_not_run: {:?}", json.rules_not_run)),
        workbook,
    }
}

/// The row text as the client reads it (#1726): the tool's name in place of its pass's.
fn client(text: &str) -> String {
    text.replace(PASS, "the Semgrep check")
}

/// The one row for the rule reads `text` on the Not checked list, in `rules_not_run` and in the
/// workbook; every PDF line naming the rule ends with it; and no surface says "this repository"
/// or the tool's own words.
fn assert_the_merged_row_reads(s: &Surfaces, text: &str, case: &str) {
    assert_the_merged_row_and_lines_read(s, text, &[], case);
}

/// [`assert_the_merged_row_reads`], where each PDF line is a repository's own when `lines` names
/// them: a line that names one repository reads that repository's reason, which the merged row
/// need not share.
fn assert_the_merged_row_and_lines_read(
    s: &Surfaces,
    text: &str,
    lines: &[(&str, String)],
    case: &str,
) {
    assert_eq!(s.not_checked, text, "{case}: the Not checked list");
    assert_eq!(s.json_not_run, client(text), "{case}: json/inspection.json");
    assert!(
        s.workbook.contains(&format!(">{}<", client(text))),
        "{case}: the workbook carries {text:?}"
    );
    assert!(!s.pdf_lines.is_empty(), "{case}: the PDF names the rule");
    if lines.is_empty() {
        for line in &s.pdf_lines {
            assert!(
                line.ends_with(&format!(": {}", client(text))),
                "{case}: the PDF line {line:?} reads {text:?}"
            );
        }
    } else {
        let want: Vec<String> = lines
            .iter()
            .map(|(repo, own)| format!("The Semgrep check on {repo}, {RULE}: {}", client(own)))
            .collect();
        assert_eq!(
            s.pdf_lines, want,
            "{case}: the PDF, one line per repository"
        );
    }
    for leak in ["this repository", TOOL_WORDS] {
        for (surface, said) in [
            ("Not checked", s.not_checked.as_str()),
            ("json", s.json_not_run.as_str()),
            ("workbook", s.workbook.as_str()),
        ] {
            assert!(!said.contains(leak), "{case}: {surface} says {leak:?}");
        }
        for line in &s.pdf_lines {
            assert!(
                !line.contains(leak),
                "{case}: the PDF says {leak:?}: {line}"
            );
        }
    }
}

fn because(why: &str) -> String {
    format!("Not reviewed: {PASS} did not run because {why}.")
}

fn without_a_reason() -> String {
    format!("Not reviewed: {PASS} did not run.")
}

/// Must-fix 1: two repositories, the tool started on neither, one finding each at the preview
/// pass and none left. The one row for both says why, and names no single repository.
#[test]
fn two_repositories_the_tool_never_started_on_read_one_row_with_the_reason() {
    let mut report =
        at_the_preview_pass(&[(API, 1, Cause::NotStarted), (WEB, 1, Cause::NotStarted)]);
    report.findings.clear();
    assert_the_merged_row_reads(
        &surfaces(report),
        &because("its tool was not started"),
        "not started on either",
    );
}

/// Must-fix 1: a ledger entry of no single repository covers every repository, and its PDF line
/// names them all, so its reason names none.
#[test]
fn a_row_of_no_single_repository_never_says_this_repository() {
    let mut report = crate::onboard::ScanReport::gated(&[API.to_string(), WEB.to_string()]);
    report
        .ledger
        .record_rule("", RULE, RuleTier::ExternalTool, true, None, 3, 0);
    report.findings.push(finding(API, 1));
    let nothing_invoked: std::collections::HashSet<&str> = std::collections::HashSet::new();
    crate::reconcile_external_tool_ledger(&mut report, &nothing_invoked, None);
    report.findings.clear();
    let s = surfaces(report);
    assert_the_merged_row_reads(&s, &because("its tool was not started"), "no single repo");
    assert!(
        s.pdf_lines
            .iter()
            .all(|l| l.contains(&format!("on {API}, {WEB}, {RULE}"))),
        "the line names both repositories: {:?}",
        s.pdf_lines
    );
}

/// Must-fix 2: the same reason on both repositories gives the reason.
#[test]
fn a_merged_row_names_the_reason_both_repositories_saved() {
    let mut report = at_the_preview_pass(&[(API, 1, Cause::Failed), (WEB, 1, Cause::Failed)]);
    report.findings.clear();
    assert_the_merged_row_reads(
        &surfaces(report),
        &because("its tool failed"),
        "failed on both",
    );
}

/// Must-fix 2: different reasons, both with a finding at the preview pass and none left, give
/// the text with no reason.
#[test]
fn a_merged_row_of_two_different_reasons_names_none() {
    let mut report = at_the_preview_pass(&[(API, 1, Cause::Failed), (WEB, 1, Cause::CouldNotRun)]);
    report.findings.clear();
    assert_the_merged_row_and_lines_read(
        &surfaces(report),
        &without_a_reason(),
        &[
            (API, because("its tool failed")),
            (WEB, because("its tool could not run")),
        ],
        "failed on one, could not run on the other",
    );
}

/// Must-fix 2, the mixed case: on acme/api the tool failed and the rule had no finding at the
/// preview pass, so its row keeps "<pass> did not run: <reason>"; on acme/web the tool was not
/// started and its one finding from another check is ruled out. The merged row joins both, so it
/// names no reason: the one acme/web saved is not true of acme/api.
#[test]
fn a_merged_row_joining_a_row_that_kept_its_not_run_reason_names_no_reason_it_does_not_share() {
    let mut report = at_the_preview_pass(&[(API, 0, Cause::Failed), (WEB, 1, Cause::NotStarted)]);
    report.findings.clear();
    let s = surfaces(report);
    assert_eq!(s.not_checked, without_a_reason(), "the Not checked list");
    assert_eq!(
        s.json_not_run,
        client(&without_a_reason()),
        "json/inspection.json"
    );
}

/// Must-fix 2: the merged entry's saved reason, and the reason a disclosure joined over several
/// repositories reads, follow the same agreement rule.
#[test]
fn the_ledger_names_a_reason_for_several_repositories_only_when_they_agree() {
    let joined = format!("{API}, {WEB}");
    for (case, api, web, want) in [
        (
            "the same reason",
            Cause::Failed,
            Cause::Failed,
            Some(PassNotRunWhy::ToolFailed),
        ),
        ("two reasons", Cause::Failed, Cause::CouldNotRun, None),
        ("two reasons", Cause::CouldNotRun, Cause::Failed, None),
    ] {
        let report = at_the_preview_pass(&[(API, 1, api), (WEB, 1, web)]);
        assert_eq!(
            report
                .ledger
                .rule(RULE)
                .and_then(|e| e.pass_not_run.as_ref())
                .map(|p| p.why),
            want,
            "{case}: the merged entry"
        );
        assert_eq!(
            report.ledger.pass_not_run(RULE, &joined).map(|p| p.why),
            want,
            "{case}: a disclosure that names both repositories"
        );
        // Each repository keeps its own.
        assert!(report.ledger.pass_not_run(RULE, API).is_some(), "{case}");
        assert!(report.ledger.pass_not_run(RULE, WEB).is_some(), "{case}");
    }
}
