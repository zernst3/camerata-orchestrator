//! What the package says of the rules after "Rescan changes" (#1798): a rule that was not clean,
//! did not apply or was not checked in full does not read as clean because its files, or its
//! whole repository, did not change.
//!
//! The first inspection runs with the fake `claude` of the rescan tests. That one finds a problem
//! or nothing, so what a real review can also say of a rule is put on the saved inspection.

use std::collections::{BTreeMap, HashMap};

use super::rescan::{rescan_changes, RescanOutcome};
use super::rescan_tests::{first_inspection, rig, wait_for_job, Rig, RULE};
use super::test_support::REPO;
use crate::onboard::ScanReport;
use crate::report_export::rule_results::{RuleOutcomes, RuleResult};
use crate::scan_ledger::RuleTier;
use crate::test_git::{commit_all, write_file};
use crate::tests::client_package::released_with;
use crate::xlsx_export::vocabulary as v;

const LIB: &str = "acme/lib";
const CLEAN: &str = "ARCH-EXACT-DECIMALS-1";
const NOT_APPLICABLE: &str = "ARCH-CURSOR-PAGINATION-1";
const NOT_A_PROBLEM: &str = "ARCH-API-VERSIONING-1";
const PARTLY: &str = "ARCH-IDEMPOTENCY-KEYS-1";
/// No Python file in either repository.
const NO_FILES: &str = "PYTHON-TYPE-HINTS-1";

/// Two repositories inspected with every rule above; `judge` puts what the review said of them on
/// the saved inspection.
async fn inspected(rig: &Rig, judge: impl FnOnce(&mut ScanReport)) -> ScanReport {
    let lib = rig.fx.add_repo(LIB);
    write_file(&lib, "src/money.ts", "export const cents = 100;\n");
    commit_all(&lib, "typescript in the library");
    rig.fx
        .state
        .projects
        .update(&rig.fx.project_id, |p| {
            for rule in [CLEAN, NOT_APPLICABLE, NOT_A_PROBLEM, PARTLY, NO_FILES] {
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

fn latest(rig: &Rig) -> ScanReport {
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
async fn change_and_rescan(rig: &Rig) -> ScanReport {
    write_file(
        &rig.fx.checkout,
        "src/changed.ts",
        "export const changed = 2;\n",
    );
    commit_all(&rig.fx.checkout, "edit the changed file");
    rescan(rig).await
}

async fn rescan(rig: &Rig) -> ScanReport {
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

/// The Result cell of each rule on the Rules checked sheet of the released package.
fn package_results(report: &ScanReport, corpus: &camerata_rules::RuleSet) -> Vec<(String, String)> {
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
    let package = released_with(report, Some(corpus), &confirmed);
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
        not_applicable.contains("nothing was found in the files read again"),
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
