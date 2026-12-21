//! The unrouted coverage note: its wording, its round trip and which notes a report carries
//! (fixtures only; the repos are made up).

use super::tests_routing::{lookup_over, rule_with, selected};
use super::*;
use crate::onboard::ScanReport;
use crate::scan_ledger::RuleTier;
use camerata_rules::EnforcementKind;

const SUFFIX: &str =
    " was not checked in this inspection: no tool here checks it and the AI review did not run on it.";
const REPO: &str = "acme/api";
const KEY_RULE: &str = "SEC-NO-PRIVATE-KEY-1";

/// A one-repo report with an unrouted note for `rule` in `repo` and a ledger entry of `ran`.
fn report_with(rule: &str, ledger_repo: Option<&str>, ran: bool) -> ScanReport {
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    let mut note = unrouted_note(rule);
    note.repo = Some(REPO.to_string());
    report.coverage_notes.push(note);
    if let Some(repo) = ledger_repo {
        report
            .ledger
            .record_rule(repo, rule, RuleTier::Semantic, ran, None, 3, 0);
    }
    report
}

fn unrouted_rules(notes: &[CoverageNote]) -> Vec<&str> {
    notes.iter().filter_map(unrouted_note_rule).collect()
}

#[test]
fn the_note_carries_the_new_wording_and_reads_its_rule_back() {
    let note = unrouted_note(KEY_RULE);
    assert_eq!(
        note.message,
        "SEC-NO-PRIVATE-KEY-1 was not checked in this inspection: no tool here checks it and \
         the AI review did not run on it."
    );
    assert_eq!(unrouted_note_rule(&note), Some(KEY_RULE));
    for old in ["Could not preview", "enforces once wired"] {
        assert!(!note.message.contains(old), "{}", note.message);
    }
}

#[test]
fn only_an_unrouted_note_of_one_rule_id_reads_back() {
    let mut other_tool = unrouted_note(KEY_RULE);
    other_tool.tool = "eslint".to_string();
    assert_eq!(unrouted_note_rule(&other_tool), None);
    let mut words = unrouted_note(KEY_RULE);
    words.message = format!("two words{SUFFIX}");
    assert_eq!(unrouted_note_rule(&words), None);
    let mut empty = unrouted_note(KEY_RULE);
    empty.message = SUFFIX.to_string();
    assert_eq!(unrouted_note_rule(&empty), None);
    let mut foreign = unrouted_note(KEY_RULE);
    foreign.message = format!("{KEY_RULE} was not checked.");
    assert_eq!(unrouted_note_rule(&foreign), None);
}

#[test]
fn a_report_whose_ledger_shows_the_rule_ran_in_that_repo_carries_no_note() {
    let sealed = report_with(KEY_RULE, Some(REPO), true).seal();
    assert!(
        unrouted_rules(&sealed.coverage_notes).is_empty(),
        "{:?}",
        sealed.coverage_notes
    );
}

#[test]
fn a_report_whose_ledger_shows_the_rule_not_run_keeps_the_note() {
    let sealed = report_with(KEY_RULE, Some(REPO), false).seal();
    assert_eq!(unrouted_rules(&sealed.coverage_notes), vec![KEY_RULE]);
    assert!(
        sealed.coverage_notes[0]
            .message
            .ends_with("no tool here checks it and the AI review did not run on it."),
        "{}",
        sealed.coverage_notes[0].message
    );
}

#[test]
fn a_rule_with_no_ledger_entry_keeps_the_note() {
    let sealed = report_with(KEY_RULE, None, true).seal();
    assert_eq!(unrouted_rules(&sealed.coverage_notes), vec![KEY_RULE]);
}

#[test]
fn a_rule_that_ran_in_another_repo_keeps_the_note_for_this_one() {
    let sealed = report_with(KEY_RULE, Some("acme/web"), true).seal();
    assert_eq!(unrouted_rules(&sealed.coverage_notes), vec![KEY_RULE]);
}

#[test]
fn a_note_of_another_tool_is_never_filtered() {
    let mut report = report_with(KEY_RULE, Some(REPO), true);
    report.coverage_notes.push(CoverageNote {
        tool: "eslint".to_string(),
        message: "eslint exited 2".to_string(),
        repo: Some(REPO.to_string()),
        tool_failed: true,
    });
    let sealed = report.seal();
    assert_eq!(
        sealed.coverage_notes.len(),
        1,
        "{:?}",
        sealed.coverage_notes
    );
    assert_eq!(sealed.coverage_notes[0].tool, "eslint");
}

#[test]
fn the_export_and_the_app_bound_report_carry_the_same_notes() {
    let mut report = report_with(KEY_RULE, Some(REPO), true);
    for (rule, ran) in [("ACME-NOT-RUN-1", false), ("ACME-RAN-1", true)] {
        let mut note = unrouted_note(rule);
        note.repo = Some(REPO.to_string());
        report.coverage_notes.push(note);
        report
            .ledger
            .record_rule(REPO, rule, RuleTier::Semantic, ran, None, 3, 0);
    }
    let raw = report.coverage_notes.clone();
    let ledger = report.ledger.clone();
    let sealed = report.seal();
    let export = crate::report_export::notes_the_ledger_backs(&raw, &ledger);
    let key = |notes: &[CoverageNote]| -> Vec<(String, String, Option<String>)> {
        notes
            .iter()
            .map(|n| (n.tool.clone(), n.message.clone(), n.repo.clone()))
            .collect()
    };
    assert_eq!(key(&sealed.coverage_notes), key(&export));
    assert_eq!(
        unrouted_rules(&sealed.coverage_notes),
        vec!["ACME-NOT-RUN-1"]
    );
}

#[test]
fn a_rule_a_floor_answers_gets_no_unrouted_note() {
    // The three secret floor rules and a checker rule have no scan tool and are still checked.
    let checker = camerata_checks::arch_checker::all_checker_rule_ids()
        .into_iter()
        .min()
        .expect("at least one registered checker");
    let ids = [
        "SEC-NO-PRIVATE-KEY-1",
        "SEC-NO-SECRET-FILE-1",
        "SEC-NO-VENDOR-TOKEN-1",
        checker,
    ];
    let rules: Vec<Rule> = ids
        .iter()
        .map(|id| rule_with(id, EnforcementKind::Mechanical, false, &[]))
        .collect();
    let lookup = lookup_over(&rules);
    let sel: Vec<SelectedRule> = ids.iter().map(|id| selected(id)).collect();
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(
        ungrouped.is_empty(),
        "a rule a detector answers is not unrouted: {:?}",
        ungrouped.iter().map(|s| &s.id).collect::<Vec<_>>()
    );
    // Not in the corpus at all: a floor still answers it.
    let none = |_: &str| -> Option<&Rule> { None };
    let (_, ungrouped) = group_by_tool(&sel, &none, None);
    assert!(ungrouped.is_empty(), "{ungrouped:?}");
}

#[test]
fn a_rule_no_detector_answers_keeps_its_unrouted_entry() {
    let rules = vec![rule_with(
        "ACME-NO-TOOL-1",
        EnforcementKind::Mechanical,
        false,
        &[],
    )];
    let lookup = lookup_over(&rules);
    let one = [selected("ACME-NO-TOOL-1")];
    let (_, ungrouped) = group_by_tool(&one, &lookup, None);
    assert_eq!(ungrouped.len(), 1);
    let none = |_: &str| -> Option<&Rule> { None };
    let absent = [selected("ACME-NOT-IN-CORPUS-1")];
    let (_, ungrouped) = group_by_tool(&absent, &none, None);
    assert_eq!(ungrouped.len(), 1);
}

#[test]
fn a_note_saved_with_the_old_wording_still_reads_its_rule_back_and_is_filtered() {
    let mut report = report_with(KEY_RULE, Some(REPO), true);
    report.coverage_notes[0].message = format!(
        "Could not preview {KEY_RULE} \u{2014} no scan-runnable tool wired for its linter \
         source; it enforces once wired into CI."
    );
    assert_eq!(
        unrouted_note_rule(&report.coverage_notes[0]),
        Some(KEY_RULE)
    );
    let sealed = report.seal();
    assert!(
        sealed.coverage_notes.is_empty(),
        "{:?}",
        sealed.coverage_notes
    );
}

#[test]
fn a_ledger_entry_of_no_single_repo_speaks_for_every_repo() {
    let sealed = report_with(KEY_RULE, Some(""), true).seal();
    assert!(
        sealed.coverage_notes.is_empty(),
        "{:?}",
        sealed.coverage_notes
    );
}

#[test]
fn a_note_that_names_no_repo_is_backed_when_any_entry_of_the_rule_ran() {
    let mut report = report_with(KEY_RULE, Some("acme/web"), true);
    report.coverage_notes[0].repo = None;
    assert!(report.seal().coverage_notes.is_empty());
}
