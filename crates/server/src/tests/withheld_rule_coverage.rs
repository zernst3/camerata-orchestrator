//! #1099: a rule whose tool was withheld or started and failed never reads as run, even when
//! another check filed a finding under the rule's id.
//!
//! The preview pass counts a tool as attempted before any tool runs, and a withheld tool counts
//! too. So "attempted" cannot say the tool ran. The reconciliation looks up the tool's own note
//! for the repository first, and credits the rule as run only when the tool was invoked and has no
//! note. Each case below reconciles a report, then reads the rule where the client reads it: the
//! Not checked list, the ledger row and the pass disclosures.
//!
//! The twins show that a tool that ran cleanly is still credited as run, with and without findings.

use std::collections::{HashMap, HashSet};

use crate::scan_ledger::RuleTier;

const REPO: &str = "acme/api";
/// A clippy-backed rule of the real corpus: clippy executes the repository's code, so a client
/// engagement without Run client tooling withholds it.
const CLIPPY_RULE: &str = "RUST-NO-UNWRAP-1";
const CLIPPY_PASS: &str = "the clippy preview pass";
/// A semgrep-backed rule, so its pass is the commodity taint pass.
const SEMGREP_RULE: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const SEMGREP_PASS: &str = "commodity taint pass";

fn finding(rule: &str, line: usize) -> crate::onboard::Finding {
    crate::onboard::Finding {
        repo: REPO.to_string(),
        path: format!("src/app{line}.rs"),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: "let v = value.unwrap();".to_string(),
        detail: "A finding another check filed under the rule's id.".to_string(),
        ..crate::onboard::Finding::default()
    }
}

/// The note the preview pass keeps for a tool: withheld by the client lock, started and failed, or
/// unable to run.
#[derive(Clone, Copy, Debug)]
enum Note {
    /// No note: the tool ran.
    None,
    /// The client lock withheld the tool.
    Withheld,
    /// The tool was started and failed.
    Failed,
}

/// The note as the preview pass builds it (`repo: None`), then stamped with the repository it is
/// about, as it is when it joins the report (`run_scan_tools` and `merge_scan_preview` both stamp
/// it). [`at_the_preview_pass_unstamped`] keeps the unstamped shape.
fn note_for(tool: &str, note: Note) -> Option<crate::onboard::CoverageNote> {
    let (message, tool_failed) = match note {
        Note::None => return None,
        Note::Withheld => (
            crate::scan_tools::client_tooling_skipped_message(tool, 1),
            false,
        ),
        Note::Failed => (format!("{tool} exited 2 (fixture)"), true),
    };
    Some(crate::onboard::CoverageNote {
        tool: tool.to_string(),
        message,
        repo: Some(REPO.to_string()),
        tool_failed,
    })
}

/// A report with `rule` recorded as "ran, 0 findings" before the preview pass, `findings` rows
/// under its id from another check, and `note` kept for `tool`, reconciled with the tool counted
/// as attempted on the repository (as `run_scan_tools` counts it before any tool runs).
async fn at_the_preview_pass(
    tool: &'static str,
    rule: &str,
    findings: usize,
    note: Note,
) -> crate::onboard::ScanReport {
    let (corpus, _errs) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(
        corpus.get_by_id(rule).is_some(),
        "precondition: the real corpus carries {rule}"
    );
    at_the_preview_pass_with(tool, rule, findings, note_for(tool, note), &corpus)
}

/// [`at_the_preview_pass`] with the note exactly as the preview pass builds it, before it is
/// stamped with a repository (`repo: None`). Such a note is about the whole scan.
async fn at_the_preview_pass_unstamped(
    tool: &'static str,
    rule: &str,
    findings: usize,
    note: Note,
) -> crate::onboard::ScanReport {
    let (corpus, _errs) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let unstamped = note_for(tool, note).map(|mut n| {
        n.repo = None;
        n
    });
    at_the_preview_pass_with(tool, rule, findings, unstamped, &corpus)
}

fn at_the_preview_pass_with(
    tool: &'static str,
    rule: &str,
    findings: usize,
    note: Option<crate::onboard::CoverageNote>,
    corpus: &camerata_rules::RuleSet,
) -> crate::onboard::ScanReport {
    let mut report = crate::onboard::ScanReport::gated(&[REPO.to_string()]);
    report
        .ledger
        .record_rule(REPO, rule, RuleTier::ExternalTool, true, None, 3, 0);
    for line in 1..=findings {
        report.findings.push(finding(rule, line));
    }
    report.coverage_notes.extend(note);
    let mut attempted: HashMap<String, HashSet<&'static str>> = HashMap::new();
    attempted.entry(REPO.to_string()).or_default().insert(tool);
    crate::reconcile_external_tool_ledger(&mut report, &attempted, Some(corpus));
    report
}

fn row_ran(report: &crate::onboard::ScanReport, rule: &str) -> bool {
    report
        .ledger
        .rules()
        .find(|r| r.rule_id == rule && r.repo == REPO)
        .unwrap_or_else(|| panic!("{rule} has a row"))
        .ran
}

/// The Not checked list entry of the sealed report, as the app's list reads it.
fn sealed_not_checked(report: crate::onboard::ScanReport, rule: &str) -> String {
    report
        .seal()
        .ledger
        .excluded_rules()
        .into_iter()
        .find(|(id, _)| *id == rule)
        .map(|(_, reason)| reason.to_string())
        .unwrap_or_else(|| panic!("{rule} is on the sealed Not checked list"))
}

fn not_checked<'a>(report: &'a crate::onboard::ScanReport, rule: &str) -> Option<&'a str> {
    report
        .ledger
        .excluded_rules()
        .into_iter()
        .find(|(id, _)| *id == rule)
        .map(|(_, reason)| reason)
}

/// Red first: a client engagement without Run client tooling withholds clippy. One finding from
/// another check sits under the clippy rule's id. The row reads not run and the rule is on the
/// Not checked list "because a setting turned it off."
#[tokio::test]
async fn a_withheld_clippy_rule_with_a_finding_from_another_check_reads_not_run() {
    let report = at_the_preview_pass("clippy", CLIPPY_RULE, 1, Note::Withheld).await;

    assert!(
        !row_ran(&report, CLIPPY_RULE),
        "a withheld tool's rule must not read as run"
    );
    let listed = not_checked(&report, CLIPPY_RULE)
        .unwrap_or_else(|| panic!("the rule is on the Not checked list"));
    assert!(
        listed.contains(CLIPPY_PASS) && listed.contains("did not run"),
        "{listed}"
    );
    let entry = report
        .ledger
        .rules()
        .find(|r| r.rule_id == CLIPPY_RULE)
        .expect("the row");
    assert_eq!(
        entry.pass_not_run.as_ref().map(|p| p.why),
        Some(camerata_api_types::not_checked::PassNotRunWhy::TurnedOffBySetting),
        "the row says a setting turned it off"
    );
    // With the finding still in the final rows, the Not checked list says the finding came from
    // another check (#911: the findings forms say nothing of the reason).
    let line = sealed_not_checked(report.clone(), CLIPPY_RULE);
    assert!(line.contains("came from another check"), "{line}");
    // Once no finding is left under the rule's id (merged away or ruled out), the same row says
    // why the pass did not run (#999).
    let mut none_left = report.clone();
    none_left.findings.clear();
    assert_eq!(
        sealed_not_checked(none_left, CLIPPY_RULE),
        format!("Not reviewed: {CLIPPY_PASS} did not run because a setting turned it off.")
    );
    // The finding stays: it came from another check.
    assert_eq!(
        report
            .findings
            .iter()
            .filter(|f| f.rule_id == CLIPPY_RULE)
            .count(),
        1
    );
}

/// Red first: the same for a semgrep that was started and failed.
#[tokio::test]
async fn a_failed_semgrep_rule_with_a_finding_from_another_check_reads_not_run() {
    let report = at_the_preview_pass("semgrep", SEMGREP_RULE, 1, Note::Failed).await;

    assert!(
        !row_ran(&report, SEMGREP_RULE),
        "a failed tool's rule must not read as run"
    );
    let listed = not_checked(&report, SEMGREP_RULE)
        .unwrap_or_else(|| panic!("the rule is on the Not checked list"));
    assert!(
        listed.contains(SEMGREP_PASS) && listed.contains("did not run"),
        "{listed}"
    );
    let entry = report
        .ledger
        .rules()
        .find(|r| r.rule_id == SEMGREP_RULE)
        .expect("the row");
    assert_eq!(
        entry.pass_not_run.as_ref().map(|p| p.why),
        Some(camerata_api_types::not_checked::PassNotRunWhy::ToolFailed),
        "the row says its tool failed"
    );
    let mut none_left = report.clone();
    none_left.findings.clear();
    assert_eq!(
        sealed_not_checked(none_left, SEMGREP_RULE),
        format!("Not reviewed: {SEMGREP_PASS} did not run because its tool failed.")
    );
    assert!(
        report
            .failed_passes
            .iter()
            .any(|f| f.pass == SEMGREP_PASS && !f.scope_note),
        "a started and failed tool is a failed part: {:?}",
        report.failed_passes
    );
}

/// The several-findings case reads not run too, with the findings from other checks kept.
#[tokio::test]
async fn a_withheld_rule_with_several_findings_from_other_checks_reads_not_run() {
    let report = at_the_preview_pass("clippy", CLIPPY_RULE, 3, Note::Withheld).await;
    assert!(!row_ran(&report, CLIPPY_RULE));
    assert!(not_checked(&report, CLIPPY_RULE).is_some());
}

/// Twin: a clippy that ran cleanly (no note) with findings is credited as run, with the count.
#[tokio::test]
async fn a_clippy_that_ran_with_findings_is_credited_as_run() {
    let report = at_the_preview_pass("clippy", CLIPPY_RULE, 2, Note::None).await;
    assert!(row_ran(&report, CLIPPY_RULE));
    assert_eq!(
        report
            .ledger
            .rules()
            .find(|r| r.rule_id == CLIPPY_RULE)
            .expect("the row")
            .findings_emitted,
        2
    );
    assert!(not_checked(&report, CLIPPY_RULE).is_none());
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
}

/// Twin: a semgrep that ran cleanly with no findings is credited as run.
#[tokio::test]
async fn a_semgrep_that_ran_cleanly_with_no_findings_is_credited_as_run() {
    let report = at_the_preview_pass("semgrep", SEMGREP_RULE, 0, Note::None).await;
    assert!(row_ran(&report, SEMGREP_RULE));
    assert!(not_checked(&report, SEMGREP_RULE).is_none());
    assert!(
        report.failed_passes.is_empty(),
        "{:?}",
        report.failed_passes
    );
}

/// Twin: a semgrep that ran cleanly with findings is credited as run.
#[tokio::test]
async fn a_semgrep_that_ran_cleanly_with_findings_is_credited_as_run() {
    let report = at_the_preview_pass("semgrep", SEMGREP_RULE, 2, Note::None).await;
    assert!(row_ran(&report, SEMGREP_RULE));
    assert!(not_checked(&report, SEMGREP_RULE).is_none());
}

/// The other note shape: a withheld note that names no repository is about the whole scan, so it
/// reads for this repository too and the rule reads not run, with its reason.
#[tokio::test]
async fn a_withheld_note_that_names_no_repo_reads_not_run_for_the_repo() {
    let report = at_the_preview_pass_unstamped("clippy", CLIPPY_RULE, 1, Note::Withheld).await;
    assert!(report.coverage_notes.iter().all(|n| n.repo.is_none()));
    assert!(!row_ran(&report, CLIPPY_RULE));
    let entry = report
        .ledger
        .rules()
        .find(|r| r.rule_id == CLIPPY_RULE)
        .expect("the row");
    assert_eq!(
        entry.pass_not_run.as_ref().map(|p| p.why),
        Some(camerata_api_types::not_checked::PassNotRunWhy::TurnedOffBySetting)
    );
}
