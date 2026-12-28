//! The unrouted coverage note: its wording, its round trip and which notes a report carries
//! (fixtures only; the repos are made up).

use super::tests_routing::{lookup_over, rule_with, selected};
use super::*;
use crate::onboard::ScanReport;
use crate::scan_ledger::{RuleTier, ScanLedger};
use camerata_rules::EnforcementKind;
use std::collections::HashMap;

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

/// What the report JSON's executive summary writes for `sealed`: the export output the client
/// package carries, not a re-run of the note filter.
fn export_failed_passes(sealed: &crate::onboard::SealedReport) -> Vec<String> {
    let reviewed = crate::report_export::ReviewedReport::unreviewed(sealed, &HashMap::new());
    let json = crate::report_export::build_report_json(
        &reviewed,
        None,
        &crate::report_export::ReportOptions::default(),
    );
    json.executive_summary.failed_passes
}

/// Run a deterministic-only inspection of a tiny repo over `selected`. The floor, the
/// architectural checkers and the ledger recording all run; no model is called.
async fn deterministic_inspection(
    selected: &[SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
) -> ScanReport {
    let dir = tempfile::tempdir().expect("tempdir");
    std::fs::create_dir_all(dir.path().join(".git")).expect("git dir");
    std::fs::write(
        dir.path().join("main.rs"),
        "const KEY: &str = \"-----BEGIN RSA PRIVATE KEY-----\\nMIIEowIBAAK\\n-----END RSA PRIVATE KEY-----\";\n",
    )
    .expect("write main.rs");
    let sources = vec![(REPO.to_string(), dir.path().to_path_buf())];
    let (report, _) = crate::onboard::audit_repos(
        &crate::credentials::MemoryCredentialStore::new(),
        &sources,
        selected,
        Vec::new(),
        None,
        None,
        crate::ai_audit::ScanMode::Parallel,
        false,
        None,
        None,
        None,
        false,
        true,
        false,
        true,
        None,
        crate::llm::BackendResolution::Api,
        corpus,
        &HashMap::new(),
    )
    .await;
    report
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
    let sealed = report.seal();
    assert_eq!(
        unrouted_rules(&sealed.coverage_notes),
        vec!["ACME-NOT-RUN-1"]
    );
    let written = export_failed_passes(&sealed);
    assert_eq!(
        written
            .iter()
            .filter(|line| line.as_str() == crate::report_export::NO_PREVIEW_TOOL_LINE)
            .count(),
        1,
        "the export writes the line for the note that survives: {written:?}"
    );

    // When the ledger shows every rule ran, the app-bound report has no note and the export
    // writes no line either.
    let mut all_ran = ScanReport::gated(&[REPO.to_string()]);
    for rule in [KEY_RULE, "ACME-RAN-1"] {
        let mut note = unrouted_note(rule);
        note.repo = Some(REPO.to_string());
        all_ran.coverage_notes.push(note);
        all_ran
            .ledger
            .record_rule(REPO, rule, RuleTier::Semantic, true, None, 3, 0);
    }
    let sealed = all_ran.seal();
    assert!(unrouted_rules(&sealed.coverage_notes).is_empty());
    let written = export_failed_passes(&sealed);
    assert!(
        !written
            .iter()
            .any(|line| line == crate::report_export::NO_PREVIEW_TOOL_LINE),
        "the export writes no line when no note survives: {written:?}"
    );
}

#[test]
fn a_rule_a_floor_answers_gets_no_unrouted_note() {
    // The three secret floor rules have no scan tool and the floor runs them on every repo.
    let ids = [
        "SEC-NO-PRIVATE-KEY-1",
        "SEC-NO-SECRET-FILE-1",
        "SEC-NO-VENDOR-TOKEN-1",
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
        "a rule the floor runs is not unrouted: {:?}",
        ungrouped.iter().map(|s| &s.id).collect::<Vec<_>>()
    );
    // A rule the corpus does not know always keeps the note: the ledger is the one judge.
    let none = |_: &str| -> Option<&Rule> { None };
    let (_, ungrouped) = group_by_tool(&sel, &none, None);
    assert_eq!(ungrouped.len(), ids.len(), "{ungrouped:?}");
}

#[tokio::test]
async fn a_gateway_rule_the_floor_runs_ends_with_a_ledger_entry_that_says_it_ran() {
    let id = "SEC-NO-PRIVATE-KEY-1";
    assert!(crate::onboard::AUDIT_RULES.contains(&id));
    let rules = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&rules);
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(ungrouped.is_empty(), "the floor runs it on every repo");
    let report = deterministic_inspection(&[selected(id)], None).await;
    let entry = report
        .ledger
        .rules()
        .find(|e| e.rule_id == id && e.repo == REPO)
        .expect("the ledger records the rule for the repo");
    assert!(entry.ran, "the floor ran the rule: {entry:?}");
    assert!(
        report.findings.iter().any(|f| f.rule_id == id),
        "the floor found the planted key: {:?}",
        report.findings
    );
}

#[test]
fn a_gateway_rule_the_floor_does_not_run_keeps_its_note() {
    let id = "GOV-1";
    assert!(camerata_gateway::lookup_arm(id).is_some());
    assert!(!crate::onboard::AUDIT_RULES.contains(&id));
    let rules = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&rules);
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert_eq!(ungrouped.len(), 1);
    assert_eq!(ungrouped[0].id, id);
    // Not in the corpus at all: the note is kept too.
    let none = |_: &str| -> Option<&Rule> { None };
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &none, None);
    assert_eq!(ungrouped.len(), 1);
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_semgrep_rule_whose_tool_cannot_run_keeps_a_note() {
    let _env = camerata_test_env::EnvGuard::set(DISABLE_SEMGREP_ENV_VAR, "1");
    let id = "SEC-NO-RAW-SQL-CONCAT-1";
    let rules = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&rules);
    let dir = tempfile::tempdir().expect("tempdir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (_findings, notes, attempted, _) = run_scan_tools(
        REPO,
        dir.path(),
        &[selected(id)],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    assert!(attempted.contains("semgrep"), "{attempted:?}");
    assert!(
        notes
            .iter()
            .any(|n| n.tool == "semgrep" && n.message.contains(DISABLE_SEMGREP_ENV_VAR)),
        "a semgrep rule whose tool cannot run ends with a note: {notes:?}"
    );
}

#[test]
fn a_semgrep_rule_outside_the_corpus_keeps_its_note() {
    let id = "SEC-NO-RAW-SQL-CONCAT-1";
    assert!(crate::mechanical_gate::semgrep_covered_rule_ids().contains(id));
    let none = |_: &str| -> Option<&Rule> { None };
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &none, None);
    assert_eq!(
        ungrouped.len(),
        1,
        "the corpus-less semgrep rule keeps its note"
    );
    let rules = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&rules);
    let sel = [selected(id)];
    let (by_tool, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(
        by_tool
            .get(&ScanTool::Semgrep)
            .is_some_and(|v| v.iter().any(|s| s.id == id)),
        "a corpus semgrep rule routes to the semgrep tool: {by_tool:?}"
    );
    assert!(ungrouped.is_empty());
}

#[tokio::test]
async fn an_arch_checker_rule_ends_with_a_ledger_entry_that_says_it_ran() {
    let id = "ARCH-ONE-IMPORT-PATH-1";
    let checker_ids = camerata_checks::arch_checker::all_checker_rule_ids();
    let semgrep_ids = crate::mechanical_gate::semgrep_covered_rule_ids();
    assert_eq!(
        crate::mechanical_gate::detector_channel(id, &checker_ids, &semgrep_ids, None),
        Some("arch_checker")
    );
    // The preview skips an architectural rule; the architectural pass owns it.
    let rules = vec![rule_with(id, EnforcementKind::Architectural, false, &[])];
    let lookup = lookup_over(&rules);
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(ungrouped.is_empty());
    // A mechanical rule the checker answers needs no note either.
    let mechanical = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&mechanical);
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(ungrouped.is_empty());
    // Not in the corpus at all: the note is kept.
    let none = |_: &str| -> Option<&Rule> { None };
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &none, None);
    assert_eq!(ungrouped.len(), 1);

    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "corpus must load cleanly: {errors:?}");
    let report = deterministic_inspection(&[selected(id)], Some(&corpus)).await;
    let entry = report
        .ledger
        .rules()
        .find(|e| e.rule_id == id && e.repo == REPO)
        .expect("the architectural pass records the rule");
    assert!(
        entry.ran || entry.coverage_note.is_some(),
        "the ledger says it ran or carries its note: {entry:?}"
    );
}

#[test]
fn a_clone_advisory_rule_ends_with_a_ledger_entry_that_says_it_ran_or_a_note() {
    use crate::onboard::clone_advisory::{record_in_ledger, JudgeCounts, JudgeOutcome};
    use camerata_checks::clone_rules::CloneRule;
    let id = "ARCH-SINGLE-SOURCE-LOGIC-1";
    // The preview skips the architectural rule; the clone advisory seam owns it.
    let rules = vec![rule_with(id, EnforcementKind::Architectural, false, &[])];
    let lookup = lookup_over(&rules);
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(ungrouped.is_empty());
    // A mechanical rule the clone seam answers needs no note either.
    let mechanical = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&mechanical);
    let sel = [selected(id)];
    let (_, ungrouped) = group_by_tool(&sel, &lookup, None);
    assert!(ungrouped.is_empty());

    // A rule with no candidates ran clean.
    let mut ran = ScanLedger::new();
    let outcome = JudgeOutcome {
        model_available: true,
        counts: [(CloneRule::SingleSourceLogic, JudgeCounts::default())]
            .into_iter()
            .collect(),
        ..JudgeOutcome::default()
    };
    record_in_ledger(&mut ran, REPO, &outcome);
    let entry = ran
        .rules()
        .find(|e| e.rule_id == id)
        .expect("the ledger records the clone rule");
    assert!(entry.ran, "{entry:?}");

    // Candidates with no model: a not-run entry that carries its note.
    let mut unavailable = ScanLedger::new();
    let outcome = JudgeOutcome {
        model_available: false,
        counts: [(
            CloneRule::SingleSourceLogic,
            JudgeCounts {
                found: 1,
                unjudged: 1,
                ..JudgeCounts::default()
            },
        )]
        .into_iter()
        .collect(),
        ..JudgeOutcome::default()
    };
    record_in_ledger(&mut unavailable, REPO, &outcome);
    let entry = unavailable
        .rules()
        .find(|e| e.rule_id == id)
        .expect("the ledger records the clone rule");
    assert!(!entry.ran);
    assert_eq!(
        entry.coverage_note.as_deref(),
        Some(crate::scan_ledger::ADVISORY_UNAVAILABLE_NOTE)
    );
}

#[tokio::test]
async fn the_note_repo_and_the_ledger_repo_use_the_same_production_spelling() {
    let id = "ACME-NO-TOOL-1";
    let rules = vec![rule_with(id, EnforcementKind::Mechanical, false, &[])];
    let lookup = lookup_over(&rules);
    let dir = tempfile::tempdir().expect("tempdir");
    let tools = crate::pinned_tools::fixtures::FakeTools::new();
    let (_findings, notes, _attempted, _) = run_scan_tools(
        REPO,
        dir.path(),
        &[selected(id)],
        &lookup,
        None,
        None,
        crate::client_lock::ClientTooling::INTERNAL,
        false,
        &tools.env,
    )
    .await
    .expect("no provisioning stop");
    let note = notes
        .iter()
        .find(|n| unrouted_note_rule(n) == Some(id))
        .expect("the unrouted note");
    let note_repo = note
        .repo
        .clone()
        .expect("production code set the note's repo");

    let report = deterministic_inspection(&[selected(id)], None).await;
    let entry = report
        .ledger
        .rules()
        .find(|e| e.rule_id == id)
        .expect("production code recorded the ledger entry");
    let ledger_repo = entry.repo.clone();
    assert_eq!(
        note_repo, ledger_repo,
        "the note and the ledger entry must name the repo the same way"
    );
    assert!(!entry.ran);

    // The production spelling drops a false note and keeps a true one.
    let seal_with = |ran: bool, repo: &str| {
        let mut report = ScanReport::gated(&[REPO.to_string()]);
        report.coverage_notes.push(note.clone());
        report
            .ledger
            .record_rule(repo, id, RuleTier::Semantic, ran, None, 1, 0);
        report.seal()
    };
    assert!(unrouted_rules(&seal_with(true, &ledger_repo).coverage_notes).is_empty());
    assert_eq!(
        unrouted_rules(&seal_with(false, &ledger_repo).coverage_notes),
        vec![id]
    );
    // A different spelling cannot stand in for the production repo name.
    assert_eq!(
        unrouted_rules(&seal_with(true, &ledger_repo.to_ascii_uppercase()).coverage_notes),
        vec![id]
    );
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
