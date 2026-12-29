//! #742 round 1 (EM ruling on PR 982): the hold for an id with no decision.
//!
//! * A library rule whose id starts with `AI-` is never a name the finder made up, so a run
//!   that never asks the judge (no AI review, or one the compliance gate blocks) is not held
//!   for it.
//! * An app run's hold never names the command line's recheck, which refuses an app run, and a
//!   run stopped before rule fit is not told to recheck: its resume runs rule fit.
//! * A reviewer's own `AI-` id (an added finding or a rule id edit) never holds the run: rule fit
//!   and a recheck read the stored run, so no recheck could clear it.
//! * Round 2: a rule id edit exempts only the edited row's own id. The places merged into that
//!   row are in the stored run, so a made-up id among them still holds it.
//! * Round 3: that holds even when the edit gives the row the merged place's own made-up name.
//!
//! Synthetic rows only, in acme-* repositories.

use super::rule_fit_tests::row;
use super::tests::scan_report;
use crate::onboard::{MergedLocation, ScanReport};
use crate::report_export::apply_overlay;
use crate::rule_fit::HOLD_REASON_WORDS;

/// The library rule the `ai-app` browser provider checker raises.
const LIBRARY_AI_ID: &str =
    camerata_checks::ai_app::patterns::browser_provider::RULE_BROWSER_PROVIDER_CALLS;
const MADE_UP: &str = "AI-RETRY-STORM";
const REVIEWER_NAMED: &str = "AI-REVIEWER-NAMED";

fn holds(report: &ScanReport) -> Vec<String> {
    report
        .incomplete_reasons()
        .into_iter()
        .filter(|r| r.contains(HOLD_REASON_WORDS))
        .collect()
}

/// The reviewer's edit of `own`'s rule id to `new`.
fn rule_id_edit(own: &crate::onboard::Finding, new: &str) -> camerata_api_types::edits::Edit {
    use camerata_api_types::edits::{Edit, EditField};
    Edit {
        id: "edit-000001".to_string(),
        key: own.site_key.clone(),
        field: EditField::RuleId,
        old: own.rule_id.clone(),
        new: new.to_string(),
        reason: "the reviewer names the problem".to_string(),
        by: "REVIEWER".to_string(),
        at: "2026-12-10T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        fingerprint_at_edit: camerata_api_types::fingerprint::fingerprint(
            &own.rule_id,
            &own.snippet,
        ),
        stale: false,
        discarded_at: None,
        reapplied_from: None,
        group: None,
        group_node: None,
    }
}

// ── Item 1: a library rule with an `AI-` id ───────────────────────────────────────────────

/// A deterministic-only run (rule fit never runs, so the block is empty) whose checker raised
/// the library's `AI-APP-NO-BROWSER-PROVIDER-CALLS-1`, as a row and as a place merged into
/// another row, is complete: the id is the library's, not one the finder made up.
#[test]
fn a_library_rule_with_an_ai_id_never_holds_a_run_that_did_not_ask_the_judge() {
    let mut report = scan_report();
    assert!(
        report.incomplete_reasons().is_empty(),
        "anti-vacuity: the base report is complete: {:?}",
        report.incomplete_reasons()
    );
    report.findings.push(row(
        LIBRARY_AI_ID,
        "web/chat.ts",
        14,
        "The browser calls the model provider with the key",
    ));
    let mut merged = row(
        "ARCH-UNBOUNDED-QUERY-1",
        "src/list.rs",
        61,
        "The list query returns every row",
    );
    merged.also_locations = vec![MergedLocation::site(
        "acme/portal",
        "web/other.ts",
        9,
        LIBRARY_AI_ID,
        "fetch(provider)",
        false,
    )];
    report.findings.push(merged);
    report.assign_site_keys();
    assert!(report.ledger.rule_fit().is_empty(), "anti-vacuity");

    assert!(!crate::rule_fit::is_invented_id(LIBRARY_AI_ID));
    assert!(crate::rule_fit::invented_ids(&report.findings).is_empty());
    assert!(crate::rule_fit::not_judged_ids(&report).is_empty());
    assert!(
        report.incomplete_reasons().is_empty(),
        "{:?}",
        report.incomplete_reasons()
    );
}

/// No rule of the shipped library reads as a name the finder made up: the next library rule
/// with an `AI-` id fails here, not in a client's run.
#[tokio::test]
async fn no_rule_of_the_shipped_library_reads_as_made_up() {
    let corpus = camerata_rules::load_corpus(&camerata_rules::corpus_path())
        .await
        .expect("the shipped library loads");
    let ai_ids: Vec<&str> = corpus
        .iter()
        .map(|r| r.id_str())
        .filter(|id| id.starts_with("AI-"))
        .collect();
    assert!(
        ai_ids.contains(&LIBRARY_AI_ID),
        "anti-vacuity: the library holds an AI- id: {ai_ids:?}"
    );
    let read_as_made_up: Vec<&str> = corpus
        .iter()
        .map(|r| r.id_str())
        .filter(|id| crate::rule_fit::is_invented_id(id))
        .collect();
    assert!(read_as_made_up.is_empty(), "{read_as_made_up:?}");
}

// ── Item 2: the way on an app run's hold names ────────────────────────────────────────────

fn with_made_up_row(mut report: ScanReport) -> ScanReport {
    report
        .findings
        .push(row(MADE_UP, "src/retry.rs", 44, "Retries have no backoff"));
    report.assign_site_keys();
    report
}

/// Stopped before rule fit: a repository was not inspected, so the stage refused and the block
/// stays empty.
fn stopped_before_rule_fit() -> ScanReport {
    let mut report = with_made_up_row(scan_report());
    report
        .repos_not_inspected
        .push(("acme/billing".to_string(), "the folder is gone".to_string()));
    assert!(
        report.cross_repo_stage_refusal().is_some(),
        "anti-vacuity: the rule fit stage refuses this run"
    );
    report
}

fn names_the_command_line(reasons: &[String]) -> bool {
    reasons
        .iter()
        .any(|r| r.contains("--recheck-saved") || r.contains("camerata inspect"))
}

/// An app run stopped before rule fit (the stage refused, the block is empty, the app marks it
/// as the app's) is held by what stopped it; no reason names the command line's recheck, which
/// refuses an app run, and there is no rule fit line: the resume runs rule fit.
#[test]
fn an_app_run_stopped_before_rule_fit_never_names_the_command_line() {
    let mut report = stopped_before_rule_fit();
    crate::rule_fit::mark_app_run(&mut report);
    let reasons = report.incomplete_reasons();
    assert!(!reasons.is_empty(), "the run is held");
    assert!(!names_the_command_line(&reasons), "{reasons:?}");
    assert!(holds(&report).is_empty(), "{reasons:?}");
}

/// A command line run stopped before rule fit is not told to recheck either: its way on is the
/// resume of what stopped it, which runs rule fit.
#[test]
fn a_command_line_run_stopped_before_rule_fit_is_not_told_to_recheck() {
    let report = stopped_before_rule_fit();
    let reasons = report.incomplete_reasons();
    assert!(!reasons.is_empty(), "the run is held");
    assert!(
        !reasons.iter().any(|r| r.contains("--recheck-saved")),
        "{reasons:?}"
    );
}

/// An app run with an id that has no decision and nothing else holding it names the app's
/// resume. The app's mark survives a save, though the block holds no decision.
#[test]
fn an_app_run_with_no_decision_names_the_apps_resume_after_a_save() {
    let mut report = with_made_up_row(scan_report());
    crate::rule_fit::mark_app_run(&mut report);
    let saved: ScanReport =
        serde_json::from_str(&serde_json::to_string(&report).expect("save")).expect("load");
    assert!(saved.ledger.rule_fit().app_run, "the app's mark is saved");
    let held = holds(&saved);
    assert_eq!(held.len(), 1, "{:?}", saved.incomplete_reasons());
    assert!(held[0].contains("Run what remains"), "{held:?}");
    assert!(
        !names_the_command_line(&saved.incomplete_reasons()),
        "{held:?}"
    );
}

/// A run stored before rule fit existed carries no mark of who ran it. Its hold names the way of
/// each kind of run, so an app run is never sent only to a recheck that refuses it.
#[test]
fn a_run_with_no_rule_fit_record_names_the_way_of_each_kind_of_run() {
    let report = with_made_up_row(scan_report());
    assert!(report.ledger.rule_fit().is_empty(), "anti-vacuity");
    let held = holds(&report);
    assert_eq!(held.len(), 1, "{:?}", report.incomplete_reasons());
    assert!(held[0].contains("Run what remains"), "{held:?}");
    assert!(held[0].contains("--recheck-saved"), "{held:?}");
}

// ── Item 3: a reviewer's own `AI-` id ─────────────────────────────────────────────────────

/// A reviewer-added finding with an `AI-` id no decision covers never holds the run: rule fit
/// and a recheck read the stored run, which does not hold the reviewer's finding.
#[test]
fn a_reviewer_added_finding_with_a_new_ai_id_never_holds_the_run() {
    let mut report = scan_report();
    report.assign_site_keys();
    let sealed = report.seal();
    assert!(sealed.incomplete_reasons().is_empty(), "anti-vacuity");
    let mut finding = row(
        REVIEWER_NAMED,
        "src/added.rs",
        7,
        "The reviewer's own finding",
    );
    finding.site_key = String::new();
    let added = crate::edits::AddedFinding {
        finding,
        reason: "found in review".to_string(),
        by: "REVIEWER".to_string(),
        at: "2026-12-10T10:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
    };
    let reviewed = apply_overlay(&sealed, &[], &[], &[added]);
    assert!(
        reviewed
            .report()
            .findings
            .iter()
            .any(|f| f.rule_id == REVIEWER_NAMED),
        "anti-vacuity: the finding is added"
    );
    assert!(
        holds(reviewed.report()).is_empty(),
        "{:?}",
        reviewed.report().incomplete_reasons()
    );
}

/// A reviewer's rule id edit to an `AI-` id no decision covers never holds the run either.
#[test]
fn a_rule_id_edit_to_a_new_ai_id_never_holds_the_run() {
    let mut report = scan_report();
    report.findings.push(row(
        "ARCH-UNBOUNDED-QUERY-1",
        "src/list.rs",
        40,
        "The orders query has no limit",
    ));
    report.assign_site_keys();
    let sealed = report.seal();
    assert!(sealed.incomplete_reasons().is_empty(), "anti-vacuity");
    let own = sealed.findings.iter().find(|f| f.line == 40).unwrap();
    let edit = rule_id_edit(own, REVIEWER_NAMED);
    let reviewed = apply_overlay(&sealed, &[], &[edit], &[]);
    assert!(
        reviewed
            .report()
            .findings
            .iter()
            .any(|f| f.rule_id == REVIEWER_NAMED),
        "anti-vacuity: the edit is applied"
    );
    assert!(
        holds(reviewed.report()).is_empty(),
        "{:?}",
        reviewed.report().incomplete_reasons()
    );
}

// ── Round 2: a rule id edit exempts the edited row's own id alone ─────────────────────────

/// A sealed made-up row with a place of the same made-up id merged into it, in a run with no
/// decision for that id: the run is held. The reviewer edits the row's rule id to a library
/// rule. The merged place still reads the made-up id and is in the stored run, where a recheck
/// can judge it, so the hold stays.
#[test]
fn a_rule_id_edit_keeps_the_hold_for_the_made_up_id_of_a_merged_place() {
    let mut report = scan_report();
    let mut made_up = row(MADE_UP, "src/retry.rs", 77, "Retries with no backoff");
    made_up.also_locations.push(MergedLocation::site(
        made_up.repo.clone(),
        "src/retry_again.rs",
        30,
        MADE_UP,
        "loop { send() }",
        false,
    ));
    report.findings.push(made_up);
    report.assign_site_keys();
    let sealed = report.seal();
    assert!(
        sealed.ledger.rule_fit().decisions.is_empty(),
        "anti-vacuity: no decision for the made-up id"
    );
    assert_eq!(
        crate::rule_fit::not_judged_ids(&sealed),
        vec![MADE_UP.to_string()],
        "anti-vacuity: the sealed run holds for the made-up id"
    );
    assert_eq!(
        holds(&sealed).len(),
        1,
        "anti-vacuity: the sealed run is held"
    );

    let own = sealed
        .findings
        .iter()
        .find(|f| f.rule_id == MADE_UP)
        .unwrap();
    let edit = rule_id_edit(own, "ARCH-UNBOUNDED-QUERY-1");
    let reviewed = apply_overlay(&sealed, &[], &[edit], &[]);
    let edited = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.path == "src/retry.rs")
        .unwrap();
    assert_eq!(
        edited.rule_id, "ARCH-UNBOUNDED-QUERY-1",
        "anti-vacuity: the edit is applied"
    );
    assert_eq!(
        edited.also_locations[0].rule_id, MADE_UP,
        "the merged place keeps the finder's name"
    );
    assert_eq!(
        crate::rule_fit::not_judged_ids(reviewed.report()),
        vec![MADE_UP.to_string()]
    );
    assert_eq!(
        holds(reviewed.report()).len(),
        1,
        "{:?}",
        reviewed.report().incomplete_reasons()
    );
}

/// Round 3: the reviewer edits a stored row's rule id to the made-up name of a place merged into
/// it, in a run with no decision for that name. The place is in the stored run under that name, so
/// a recheck could judge it: the name still holds the run, though it is now the row's own id too.
#[test]
fn a_rule_id_edit_to_a_merged_places_made_up_name_keeps_its_hold() {
    const PLACE_ID: &str = "AI-PLACE-NAME";
    let mut report = scan_report();
    let mut made_up = row(MADE_UP, "src/retry.rs", 77, "Retries with no backoff");
    made_up.also_locations.push(MergedLocation::site(
        made_up.repo.clone(),
        "src/retry_again.rs",
        30,
        PLACE_ID,
        "loop { send() }",
        false,
    ));
    report.findings.push(made_up);
    report.assign_site_keys();
    let mut sealed_report = report;
    // The row's own id is judged (no fit), the place's id has no decision.
    let mut block = crate::rule_fit::RuleFitBlock::default();
    block.set(crate::rule_fit::RuleFitDecision {
        invented_id: MADE_UP.to_string(),
        outcome: crate::rule_fit::FitOutcome::NoFit,
        rule_id: String::new(),
        proposed: String::new(),
        reason: "no listed rule fits (test fixture)".to_string(),
        by: crate::rule_fit::FitBy::Engine,
        model: String::new(),
        effort: String::new(),
    });
    sealed_report.ledger.record_rule_fit(block);
    let sealed = sealed_report.seal();
    assert_eq!(
        crate::rule_fit::not_judged_ids(&sealed),
        vec![PLACE_ID.to_string()],
        "anti-vacuity: the sealed run holds for the place's made-up name"
    );

    let own = sealed
        .findings
        .iter()
        .find(|f| f.rule_id == MADE_UP)
        .unwrap();
    let reviewed = apply_overlay(&sealed, &[], &[rule_id_edit(own, PLACE_ID)], &[]);
    let edited = reviewed
        .report()
        .findings
        .iter()
        .find(|f| f.path == "src/retry.rs")
        .unwrap();
    assert_eq!(
        edited.rule_id, PLACE_ID,
        "anti-vacuity: the edit is applied"
    );
    assert_eq!(
        edited.also_locations[0].rule_id, PLACE_ID,
        "the merged place keeps the finder's name"
    );
    assert_eq!(
        crate::rule_fit::not_judged_ids(reviewed.report()),
        vec![PLACE_ID.to_string()]
    );
    assert_eq!(
        holds(reviewed.report()).len(),
        1,
        "{:?}",
        reviewed.report().incomplete_reasons()
    );
}
