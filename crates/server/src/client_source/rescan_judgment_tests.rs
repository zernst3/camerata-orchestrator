//! What the package says of the rules after "Rescan changes" (#1798): a rule that was not clean,
//! did not apply or was not checked in full does not read as clean because its files, or its
//! whole repository, did not change.
//!
//! The first inspection runs with the fake `claude` of the rescan tests. That one finds a problem
//! or nothing, so what a real review can also say of a rule is put on the saved inspection.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::audit::{ConventionObservedKind, FindingKind, ObservedOptionUsage};

use super::rescan::{rescan_changes, RescanOutcome};
use super::rescan_tests::{first_inspection, rig, wait_for_job, Rig, RULE};
use super::test_support::REPO;
use crate::ai_audit::agent_finder::run::with_agent_override;
use crate::ai_audit::{no_convention_findings, RuleRecommendation};
use crate::cockpit_stop_resume_tests::StandIn;
use crate::onboard::{Finding, ScanReport, PRODUCED_TIER_CAPTURE};
use crate::report_export::rule_results::{RuleOutcomes, RuleResult};
use crate::scan_ledger::RuleTier;
use crate::test_git::{commit_all, write_file};
use crate::tests::client_package::released_with;
use crate::xlsx_export::vocabulary as v;

pub(super) const LIB: &str = "acme/lib";
pub(super) const CLEAN: &str = "ARCH-EXACT-DECIMALS-1";
const NOT_APPLICABLE: &str = "ARCH-CURSOR-PAGINATION-1";
const NOT_A_PROBLEM: &str = "ARCH-API-VERSIONING-1";
const PARTLY: &str = "ARCH-IDEMPOTENCY-KEYS-1";
/// No Python file in either repository.
const NO_FILES: &str = "PYTHON-TYPE-HINTS-1";

/// A rule for JavaScript and TypeScript files with several accepted ways.
pub(super) const WAYS: &str = "JAVASCRIPT-TESTING-MOCK-AT-BOUNDARIES-1";
pub(super) const SPLIT: &str = "at the boundary (3 sites) / everywhere (2 sites)";

/// Two repositories inspected with every rule above; `judge` puts what the review said of them on
/// the saved inspection.
pub(super) async fn inspected(rig: &Rig, judge: impl FnOnce(&mut ScanReport)) -> ScanReport {
    let lib = rig.fx.add_repo(LIB);
    write_file(&lib, "src/money.ts", "export const cents = 100;\n");
    commit_all(&lib, "typescript in the library");
    rig.fx
        .state
        .projects
        .update(&rig.fx.project_id, |p| {
            for rule in [CLEAN, NOT_APPLICABLE, NOT_A_PROBLEM, PARTLY, NO_FILES, WAYS] {
                p.ruleset.selections.push(crate::project::RuleSelection {
                    rule_id: rule.to_string(),
                    ..Default::default()
                });
            }
        })
        .unwrap();
    let mut report = first_inspection(rig).await.report;
    judge(&mut report);
    let store = &rig.fx.state.inspections;
    assert!(store
        .update_latest_report(&rig.fx.project_id, report)
        .unwrap());
    latest(rig)
}

pub(super) fn latest(rig: &Rig) -> ScanReport {
    let store = &rig.fx.state.inspections;
    store.latest(&rig.fx.project_id).unwrap().report
}

fn judged(report: &mut ScanReport) {
    for repo in [REPO, LIB] {
        let ledger = &mut report.ledger;
        ledger.note_not_applicable_rule(repo, NOT_APPLICABLE);
        ledger.note_not_a_problem_rule(repo, NOT_A_PROBLEM);
        for rule in [NOT_APPLICABLE, NOT_A_PROBLEM] {
            ledger.record_rule(repo, rule, RuleTier::Semantic, true, None, 0, 0);
        }
    }
}

/// Change one file of the first repository and rescan.
pub(super) async fn change_and_rescan(rig: &Rig) -> ScanReport {
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        "export const changed = 2;\n",
    );
    commit_all(&rig.fx.checkout, "edit the changed file");
    rescan(rig).await
}

pub(super) async fn rescan(rig: &Rig) -> ScanReport {
    let outcome = rescan_changes(&rig.fx.state, &rig.fx.project_id, REPO)
        .await
        .expect("the delta starts");
    let RescanOutcome::Started { job_id, .. } = outcome else {
        panic!("expected a job, got {outcome:?}");
    };
    assert_eq!(wait_for_job(&rig.fx, &job_id).await, "done");
    let report = latest(rig);
    let carry = report.ledger.incremental().expect("files were carried");
    assert!(carry.carried_files > 0);
    report
}

fn results(report: &ScanReport) -> BTreeMap<String, RuleResult> {
    let outcomes = RuleOutcomes::of(report, &HashMap::new());
    [RULE, CLEAN, NOT_APPLICABLE, NOT_A_PROBLEM, PARTLY, NO_FILES]
        .into_iter()
        .map(|rule| (rule.to_string(), outcomes.get(rule).unwrap().result))
        .collect()
}

/// The released package of `report`, with every row confirmed.
pub(super) fn package_of(
    report: &ScanReport,
    corpus: &camerata_rules::RuleSet,
) -> crate::tests::client_package::ClientPackage {
    // The fake model answers no writing stage and is the command line one, which a client package
    // may not have used: neither is what these tests are about.
    let mut report = report.clone();
    report.failed_passes.clear();
    report.ledger.record_model_stages(Default::default());
    let confirmed = report
        .findings
        .iter()
        .map(|f| {
            let decision = crate::report_export::DispositionWire {
                state: "Confirmed".to_string(),
                ..Default::default()
            };
            (crate::report_export::finding_key(f), decision)
        })
        .collect();
    released_with(report, Some(corpus), &confirmed)
}

/// The Result cell of each rule on the Rules checked sheet of the released package.
fn package_results(report: &ScanReport, corpus: &camerata_rules::RuleSet) -> Vec<(String, String)> {
    let package = package_of(report, corpus);
    let rules = package.column(v::RULES_CHECKED, v::H_RULE_ID);
    let results = package.column(v::RULES_CHECKED, v::H_RESULT);
    let mut rows: Vec<_> = rules.into_iter().zip(results).collect();
    rows.sort();
    rows
}

fn result_of<'a>(rows: &'a [(String, String)], rule: &str) -> &'a str {
    &rows.iter().find(|(id, _)| id == rule).unwrap().1
}

/// The second repository did not change, and nothing is read in it.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_unchanged_repository_says_the_same_of_every_rule() {
    let rig = rig();
    let before = inspected(&rig, |report| {
        judged(report);
        report
            .ledger
            .note_partial_rule(PARTLY, LIB, "no answer for 1 part");
    })
    .await;
    let after = change_and_rescan(&rig).await;
    let cells = |report: &ScanReport| -> Vec<_> {
        let outcomes = RuleOutcomes::of(report, &HashMap::new());
        [CLEAN, NOT_APPLICABLE, NOT_A_PROBLEM, PARTLY, NO_FILES]
            .into_iter()
            .map(|rule| {
                let by_repo = &outcomes.get(rule).unwrap().by_repo;
                let lib = by_repo.iter().find(|r| r.repo == LIB).unwrap();
                (rule, lib.state.clone(), lib.gap)
            })
            .collect()
    };
    assert_eq!(cells(&after), cells(&before));
    let entry = after.ledger.rule_for_repo(NOT_APPLICABLE, LIB).unwrap();
    assert_eq!(
        entry.carried.as_ref().unwrap().from.as_deref(),
        before
            .provenance
            .audited_refs
            .iter()
            .find(|r| r.repo == LIB)
            .unwrap()
            .sha
            .as_deref(),
        "the judgment names the commit it comes from"
    );
}

/// One file of the first repository changed: what was said of its other files still counts.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_judgments_of_the_unchanged_files_of_a_changed_repository_are_kept() {
    let rig = rig();
    let before = inspected(&rig, judged).await;
    let after = change_and_rescan(&rig).await;
    let state = |rule: &str| after.ledger.cell_state(rule, REPO, true);
    let not_applicable = format!("{:?}", state(NOT_APPLICABLE));
    assert!(
        not_applicable.contains(
            "says of the files that have not changed since does not show that they keep the rule"
        ),
        "{not_applicable}"
    );
    let of = |report: &ScanReport| results(report);
    let (was, is) = (of(&before), of(&after));
    assert_eq!(was[NOT_A_PROBLEM], RuleResult::NotShownClean);
    assert_eq!(is[NOT_A_PROBLEM], RuleResult::NotShownClean);
    assert_eq!(was[NOT_APPLICABLE], RuleResult::NothingToCheck);
    assert_eq!(is[NOT_APPLICABLE], RuleResult::NotShownClean);
    for same in [RULE, CLEAN, NO_FILES] {
        assert_eq!(is[same], was[same], "{same}");
    }
    assert!(
        !after.ledger.healthy_rule_ids().contains(&RULE.to_string()),
        "a rule with a problem carried over is not clean"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_not_checked_in_full_stays_so_until_it_is() {
    let rig = rig();
    let before = inspected(&rig, |report| {
        report
            .ledger
            .note_partial_rule(PARTLY, REPO, "no answer for 1 part");
    })
    .await;
    assert_eq!(results(&before)[PARTLY], RuleResult::PartlyChecked);
    let after = change_and_rescan(&rig).await;
    assert_eq!(results(&after)[PARTLY], RuleResult::PartlyChecked);
    let outcomes = RuleOutcomes::of(&after, &HashMap::new());
    let listed = outcomes.listed().iter().find(|g| g.rule_id == PARTLY);
    assert!(listed.unwrap().reason.contains("no answer for 1 part"));
}

/// A commit that changes no file the inspection reads: the package is the same as before.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_package_says_the_same_of_every_rule_when_no_file_changed() {
    let rig = rig();
    let before = inspected(&rig, judged).await;
    crate::test_git::git(
        &rig.fx.checkout,
        &["commit", "--allow-empty", "-m", "a commit with no change"],
    );
    let after = rescan(&rig).await;
    assert_eq!(results(&after), results(&before));

    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let (was, is) = (
        package_results(&before, &corpus),
        package_results(&after, &corpus),
    );
    assert_eq!(is, was);
    // Said once in words, so an empty sheet or a wrong column cannot pass.
    assert!(result_of(&is, CLEAN).starts_with("Clean"));
    assert!(result_of(&is, NOT_APPLICABLE).starts_with("Nothing to check here"));
    assert!(result_of(&is, NOT_A_PROBLEM).starts_with("Nothing to report, not counted as clean"));
}

/// An inspection whose saved record says nothing of a rule still opens and can be rescanned, and
/// the package says that it was not recorded.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_older_inspection_without_judgments_is_rescanned_and_says_so() {
    let rig = rig();
    inspected(&rig, |report| {
        // As a rescan saved before the judgments came along.
        report
            .ledger
            .record_incremental(crate::scan_ledger::IncrementalCarry {
                carried_files: 3,
                judgments_carried: false,
                ..Default::default()
            });
    })
    .await;
    let after = change_and_rescan(&rig).await;
    assert_eq!(results(&after)[CLEAN], RuleResult::PartlyChecked);

    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    let rows = package_results(&after, &corpus);
    let cell = result_of(&rows, CLEAN);
    assert!(
        cell.starts_with("Not fully checked, see the Not checked sheet"),
        "{cell}"
    );
    assert!(
        cell.contains("the earlier inspection did not record what came of this rule"),
        "{cell}"
    );
}

/// Put `row` of [`WAYS`] on the saved inspection as the review writes it: a row, counted.
pub(super) fn with_way(report: &mut ScanReport, mut row: Finding) {
    row.captures
        .insert(PRODUCED_TIER_CAPTURE.to_string(), "semantic".to_string());
    report
        .ledger
        .record_rule(REPO, WAYS, RuleTier::Semantic, true, None, 0, 1);
    report.findings.push(row);
}

/// The one row of a rule that the whole repository follows in more than one way.
pub(super) fn no_single_way() -> Finding {
    let option = |id: &str, label: &str, sites| ObservedOptionUsage {
        option_id: id.to_string(),
        label: label.to_string(),
        sites: Some(sites),
    };
    let split = RuleRecommendation {
        rule_id: WAYS.to_string(),
        applicable: true,
        no_convention: true,
        observed_options: vec![
            option("boundary", "at the boundary", 3),
            option("everywhere", "everywhere", 2),
        ],
        ..Default::default()
    };
    let row = no_convention_findings(REPO, &[split]).remove(0);
    assert_eq!((row.path.as_str(), row.snippet.as_str()), ("", SPLIT));
    row
}

/// A row that records the way the repository follows, seen in `path`.
pub(super) fn followed_way(path: &str) -> Finding {
    Finding {
        repo: REPO.to_string(),
        path: path.to_string(),
        line: 2,
        rule_id: WAYS.to_string(),
        severity: "info".to_string(),
        snippet: "return base;".to_string(),
        detail: "The code follows one way.".to_string(),
        kind: Some(FindingKind::ConventionObserved(ConventionObservedKind {
            convention_option_id: "boundary".to_string(),
            convention_label: "at the boundary".to_string(),
            standard_source: None,
            differs_from_default: None,
            other_places: 0,
            open_places: 0,
            checked_places: Some(5),
        })),
        ..Finding::default()
    }
}

/// The rows of `rule` in the first repository: path and code.
pub(super) fn rows_of<'a>(report: &'a ScanReport, rule: &str) -> Vec<(&'a str, &'a str)> {
    let rows = report.findings.iter();
    rows.filter(|f| f.repo == REPO && f.rule_id == rule)
        .map(|f| (f.path.as_str(), f.snippet.as_str()))
        .collect()
}

/// The result of `rule` in the first repository.
pub(super) fn result_in_repo(report: &ScanReport, rule: &str) -> crate::scan_ledger::CellState {
    let outcomes = RuleOutcomes::of(report, &HashMap::new());
    let by_repo = &outcomes.get(rule).unwrap().by_repo;
    by_repo
        .iter()
        .find(|r| r.repo == REPO)
        .unwrap()
        .state
        .clone()
}

/// [`rescan`] in a project of today's default finder, which says of each rule whether the files
/// read again had one for it. Its stand-in reads every file and finds nothing.
pub(super) async fn rescan_with_the_agent_finder(rig: &Rig) -> ScanReport {
    let projects = &rig.fx.state.projects;
    projects
        .update(&rig.fx.project_id, |p| {
            p.review.finder = camerata_api_types::project::ProjectFinder::Agent;
        })
        .unwrap();
    let agent = std::sync::Arc::new(StandIn::default());
    let report = with_agent_override(agent.clone(), rescan(rig)).await;
    assert_eq!(agent.seen().len(), 1, "the changed files were read");
    report
}

pub(super) async fn package_says(report: &ScanReport, rule: &str) -> String {
    let (corpus, _) = camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    result_of(&package_results(report, &corpus), rule).to_string()
}

pub(super) fn delete_and_commit(rig: &Rig, path: &str) {
    std::fs::remove_file(rig.fx.checkout.join(path)).unwrap();
    commit_all(&rig.fx.checkout, "delete a file");
}

/// Only a file the rule does not cover changed, so the review says that it had no file to look
/// at. That is no answer: the repository still has no single way.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_rule_with_no_file_to_read_again_keeps_its_row_about_the_repository() {
    let rig = rig();
    let before = inspected(&rig, |report| with_way(report, no_single_way())).await;
    write_file(&rig.fx.checkout, "db/orders.sql", "select 1;\n");
    commit_all(&rig.fx.checkout, "a file in another language");
    let after = rescan_with_the_agent_finder(&rig).await;

    assert_eq!(rows_of(&after, WAYS), [("", SPLIT)]);
    assert_eq!(result_in_repo(&after, WAYS), result_in_repo(&before, WAYS));
    let said = package_says(&after, WAYS).await;
    assert_eq!(said, package_says(&before, WAYS).await);
    assert!(said.contains("acme/app: No single way"), "{said}");
}

/// The review of the one changed file sees a single way in it. The whole repository was found to
/// have none, and a part of it does not overrule that.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_way_seen_in_the_changed_files_does_not_replace_the_row_of_the_whole_repository() {
    let rig = rig();
    let before = inspected(&rig, |report| with_way(report, no_single_way())).await;
    rig.answer(
        "'export const changed'",
        &serde_json::json!({
            "findings": [], "proposed_rules": [], "needs_files": [],
            "recommendations": [{
                "rule_id": WAYS,
                "recommended_option_id": "mocks-replace-external-boundaries-not-own-domain-logic",
                "recommendation_reasoning": "The file does it this way.",
                "applicable": true,
                "currently_followed": true,
                "evidence": "src/changed.ts:1",
                "sites_total": 1,
            }],
        }),
    );
    let after = change_and_rescan(&rig).await;

    assert_eq!(rows_of(&after, WAYS), [("", SPLIT)]);
    assert_eq!(result_in_repo(&after, WAYS), result_in_repo(&before, WAYS));
    let entry = after.ledger.rule_for_repo(WAYS, REPO).unwrap();
    assert_eq!(entry.findings_emitted, 1, "one row, counted once");
    let said = package_says(&after, WAYS).await;
    assert!(said.contains("acme/app: No single way"), "{said}");
}

pub(super) const NOT_CLEAN: &str = "Nothing to report, not counted as clean";

/// The commit deletes the one file with the rule's problem: the row goes and so does its count.
/// Every other file was looked at and had nothing.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_problem_whose_file_was_deleted_is_not_counted_any_more() {
    let rig = rig();
    let before = inspected(&rig, |_| {}).await;
    assert!(package_says(&before, RULE).await.starts_with("Found"));
    delete_and_commit(&rig, "src/stable.ts");
    let after = rescan(&rig).await;
    assert!(rows_of(&after, RULE).is_empty());
    let entry = after.ledger.rule_for_repo(RULE, REPO).unwrap();
    assert_eq!(entry.findings_emitted, 0);
    let said = package_says(&after, RULE).await;
    assert!(said.starts_with("Clean"), "{said}");
}

/// The commit deletes the file that showed the way the repository follows. Nothing says any more
/// which way that is: no problem was found, and the rule does not read as clean.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_followed_way_whose_example_was_deleted_is_neither_found_nor_clean() {
    let rig = rig();
    inspected(&rig, |report| {
        with_way(report, followed_way("src/stable.ts"));
    })
    .await;
    delete_and_commit(&rig, "src/stable.ts");
    let after = rescan(&rig).await;
    assert!(rows_of(&after, WAYS).is_empty());
    let said = package_says(&after, WAYS).await;
    assert!(said.starts_with(NOT_CLEAN), "{said}");
}

/// The other repository changes before each rescan, so each one carries on what the one before
/// it kept of the repository with the deleted file.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn what_a_deleted_file_leaves_is_the_same_in_the_next_rescan() {
    let rig = rig();
    inspected(&rig, |report| {
        with_way(report, followed_way("src/stable.ts"));
    })
    .await;
    delete_and_commit(&rig, "src/stable.ts");
    let lib = rig.fx.checkout.with_file_name("lib");
    for cents in [200, 300] {
        let money = format!("export const cents = {cents};\n");
        write_file(&lib, "src/money.ts", &money);
        commit_all(&lib, "change the library");
        let after = rescan(&rig).await;
        assert!(rows_of(&after, RULE).is_empty() && rows_of(&after, WAYS).is_empty());
        let said = package_says(&after, RULE).await;
        assert!(said.starts_with("Clean"), "{cents}: {said}");
        let said = package_says(&after, WAYS).await;
        assert!(said.starts_with(NOT_CLEAN), "{cents}: {said}");
    }
}

/// The example went and, in the same commit, only files of another language changed: the review
/// had nothing to read for the rule, and still the way is not known any more.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_deleted_example_counts_when_the_rule_had_no_file_to_read_again() {
    let rig = rig();
    inspected(&rig, |report| {
        with_way(report, followed_way("src/stable.ts"));
    })
    .await;
    write_file(&rig.fx.checkout, "db/orders.sql", "select 1;\n");
    delete_and_commit(&rig, "src/stable.ts");
    let after = rescan_with_the_agent_finder(&rig).await;
    let said = package_says(&after, WAYS).await;
    assert!(said.starts_with(NOT_CLEAN), "{said}");
}

/// The saved record counts a problem that none of the review's rows shows, as when a tool's row
/// took it over. Its place is not known, so it is not known to be gone either.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_counted_problem_without_a_row_never_becomes_clean() {
    let rig = rig();
    inspected(&rig, |report| {
        report
            .ledger
            .record_rule(REPO, CLEAN, RuleTier::Semantic, true, None, 0, 1);
    })
    .await;
    let after = change_and_rescan(&rig).await;
    let said = package_says(&after, CLEAN).await;
    assert!(said.starts_with(NOT_CLEAN), "{said}");
}
