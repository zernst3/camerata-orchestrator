//! What the package says of how a rule was checked and who found a problem comes from what ran in
//! this inspection (#1772), never from the rule: neither its tier nor the standard it cites. About
//! 30 rules carry a tier that promises a check by code although only the model reads the code for
//! them.
//!
//! Synthetic rows only.

use super::fix_heading_tests::{built, library, problem, report_of, sheet_column};
use super::tasks_tests::inspection;
use crate::onboard::{ScanReport, PRODUCED_TIER_CAPTURE};
use crate::scan_ledger::{RuleTier, DETERMINISTIC_DESELECTED_REASON};
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "acme/portal";
/// `mechanical` and cited, and nothing but the model checks it.
const MODEL_ONLY: &str = "SUPABASE-AUTH-EDGE-JWT-1";
const FLOOR: &str = "SEC-NO-VENDOR-TOKEN-1";
const FLOOR_AND_MODEL: &str = "SEC-NO-HARDCODED-SECRETS-1";
const BY_TOOL: &str = "JAVASCRIPT-NO-VAR-1";
const NOT_RUN: &str = "ARCH-EXACT-DECIMALS-1";

fn found_by_the_model(rule: &str, line: usize) -> crate::onboard::Finding {
    let mut f = problem(rule, "src/a.ts", line, "high", "A check is missing", None);
    f.captures
        .insert(PRODUCED_TIER_CAPTURE.to_string(), "semantic".to_string());
    f.confidence = Some("high".to_string());
    f
}

fn record(report: &mut ScanReport, rule: &str, tier: RuleTier, not_run: Option<&str>) {
    let ran = not_run.is_none();
    report
        .ledger
        .record_rule(REPO, rule, tier, ran, not_run.map(str::to_string), 3, 0);
    let ids = &mut report.provenance.audited_rule_ids;
    if !ids.iter().any(|id| id == rule) {
        ids.push(rule.to_string());
    }
}

/// "How we checked" of `rule` on Rules checked.
fn how(package: &super::ProductPackage, rule: &str) -> String {
    let ids = sheet_column(package, v::RULES_CHECKED, v::H_RULE_ID);
    let at = ids.iter().position(|id| id == rule).expect("the rule");
    sheet_column(package, v::RULES_CHECKED, v::H_HOW_WE_CHECKED)[at].clone()
}

#[tokio::test]
async fn how_a_rule_was_checked_is_what_ran_for_it() {
    let corpus = library().await;
    let mut report = report_of(vec![
        found_by_the_model(MODEL_ONLY, 3),
        found_by_the_model(FLOOR_AND_MODEL, 9),
    ]);
    record(&mut report, MODEL_ONLY, RuleTier::Semantic, None);
    record(&mut report, FLOOR, RuleTier::Deterministic, None);
    record(&mut report, FLOOR_AND_MODEL, RuleTier::Deterministic, None);
    record(&mut report, BY_TOOL, RuleTier::ExternalTool, None);
    record(
        &mut report,
        NOT_RUN,
        RuleTier::Semantic,
        Some("the review stopped"),
    );
    let (package, _) = built(report, Some(&corpus));
    let said: Vec<(&str, String)> = [MODEL_ONLY, FLOOR, FLOOR_AND_MODEL, BY_TOOL, NOT_RUN]
        .into_iter()
        .map(|rule| (rule, how(&package, rule)))
        .collect();
    let want: Vec<(&str, String)> = [
        (MODEL_ONLY, "Model-reviewed"),
        (FLOOR, "Deterministic"),
        (FLOOR_AND_MODEL, "Deterministic, Model-reviewed"),
        (BY_TOOL, "Tool"),
        (NOT_RUN, "Not checked"),
    ]
    .map(|(rule, how)| (rule, how.to_string()))
    .to_vec();
    assert_eq!(said, want);
}

/// Our own code finds the candidates of this rule and a model decides which are real.
const JUDGED: &str = "ARCH-SINGLE-SOURCE-LOGIC-1";

/// A duplicate the model confirmed, as `clone_advisory::findings` writes its rows.
pub(super) fn confirmed_duplicate(path: &str, line: usize) -> crate::onboard::Finding {
    let heading = "The premium discount is worked out in two places";
    let mut f = problem(JUDGED, path, line, "medium", heading, None);
    f.preview = true;
    f.preview_tool = Some(crate::onboard::ARCH_PREVIEW_TOOL.to_string());
    f.confidence = Some("high".to_string());
    f.captures
        .insert("family".to_string(), "family-1".to_string());
    f
}

/// What the judging of the duplicates left in the ledger, by the function a run calls.
pub(super) fn record_the_judging(report: &mut ScanReport, found: u32, confirmed: u32) {
    use crate::onboard::clone_advisory::{record_in_ledger, JudgeCounts, JudgeOutcome};
    let outcome = JudgeOutcome {
        findings: report
            .findings
            .iter()
            .filter(|f| f.rule_id == JUDGED)
            .cloned()
            .collect(),
        counts: std::iter::once((
            camerata_checks::clone_rules::CloneRule::SingleSourceLogic,
            JudgeCounts {
                found,
                judged: found,
                confirmed,
                rejected: found - confirmed,
                ..JudgeCounts::default()
            },
        ))
        .collect(),
        model_calls: u32::from(found > 0),
        model_available: true,
        files_read: 7,
        ..JudgeOutcome::default()
    };
    record_in_ledger(&mut report.ledger, REPO, &outcome);
    let ids = &mut report.provenance.audited_rule_ids;
    if !ids.iter().any(|id| id == JUDGED) {
        ids.push(JUDGED.to_string());
    }
}

/// A problem that a model confirmed is never called deterministic, although our own code found the
/// candidate: a second run can decide it the other way.
#[tokio::test]
async fn a_duplicate_the_model_confirmed_is_model_reviewed_in_every_file() {
    let corpus = library().await;
    let mut report = report_of(vec![
        confirmed_duplicate("src/cart.ts", 3),
        confirmed_duplicate("src/checkout.ts", 9),
    ]);
    record_the_judging(&mut report, 1, 1);
    let (package, entries) = built(report, Some(&corpus));
    let doc = inspection(&entries);
    let sources = sheet_column(&package, v::ALL_PROBLEMS, v::H_SOURCE);
    let found_by: Vec<&str> = doc["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["provenance"].as_str().unwrap())
        .collect();
    assert_eq!(sources, ["Model-reviewed", "Model-reviewed"]);
    assert_eq!(found_by, ["AI-advisory", "AI-advisory"]);
    assert_eq!(how(&package, JUDGED), "Deterministic, Model-reviewed");
}

/// The model decided that no candidate is a problem: no row says so, and the rule still was not
/// settled by code alone.
#[tokio::test]
async fn a_rule_whose_candidates_the_model_ruled_out_says_that_a_model_decided() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    record_the_judging(&mut report, 3, 0);
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, JUDGED), "Deterministic, Model-reviewed");
}

/// No candidate at all: our own code settled the rule and no model was asked.
#[tokio::test]
async fn a_rule_with_no_candidate_was_settled_by_code() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    record_the_judging(&mut report, 0, 0);
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, JUDGED), "Deterministic");
}

/// A run saved before the ledger kept whether a model decided: with no row to tell, the column
/// says that it was not recorded, and claims neither.
#[tokio::test]
async fn an_older_run_of_a_judged_rule_with_no_row_says_that_it_was_not_recorded() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    record(&mut report, JUDGED, RuleTier::Architectural, None);
    as_an_older_run(&mut report);
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, JUDGED), "Not recorded");
}

/// The ledger of `report` as a run saved before it kept whether a model took part.
fn as_an_older_run(report: &mut ScanReport) {
    let mut saved = serde_json::to_value(&report.ledger).unwrap();
    for rule in saved["rules"].as_array_mut().expect("the rules") {
        rule.as_object_mut().unwrap().remove("model_took_part");
    }
    report.ledger = serde_json::from_value(saved).unwrap();
}

/// An older run with the model review on: the model may have read the code for a rule our own code
/// or a tool checks, and nothing says so. With the review off there is nothing to doubt.
#[tokio::test]
async fn an_older_run_with_the_model_review_on_claims_no_check_by_code_alone() {
    let corpus = library().await;
    let mut report = report_of(vec![found_by_the_model(FLOOR_AND_MODEL, 9)]);
    record(&mut report, FLOOR, RuleTier::Deterministic, None);
    record(&mut report, BY_TOOL, RuleTier::ExternalTool, None);
    record(&mut report, FLOOR_AND_MODEL, RuleTier::Deterministic, None);
    let mut review_off = report.clone();
    record(&mut report, MODEL_ONLY, RuleTier::Semantic, None);
    let today = report.clone();
    let said = |report: ScanReport| {
        let (package, _) = built(report, Some(&corpus));
        [FLOOR, BY_TOOL, FLOOR_AND_MODEL].map(|rule| how(&package, rule))
    };
    let both = "Deterministic, Model-reviewed";
    assert_eq!(said(today), ["Deterministic", "Tool", both]);
    as_an_older_run(&mut report);
    assert_eq!(said(report), ["Not recorded", "Not recorded", both]);
    as_an_older_run(&mut review_off);
    assert_eq!(said(review_off), ["Deterministic", "Tool", both]);
}

/// Our own code checked the rule and the model read the code for it too: both ran, whether or not
/// the model found anything.
#[tokio::test]
async fn a_rule_that_code_checks_and_the_model_reads_says_both() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    record(&mut report, FLOOR, RuleTier::Deterministic, None);
    record(&mut report, FLOOR, RuleTier::Semantic, None);
    // The model's pass did not run for this one.
    record(&mut report, FLOOR_AND_MODEL, RuleTier::Deterministic, None);
    record(
        &mut report,
        FLOOR_AND_MODEL,
        RuleTier::Semantic,
        Some("the review stopped"),
    );
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, FLOOR), "Deterministic, Model-reviewed");
    assert_eq!(how(&package, FLOOR_AND_MODEL), "Deterministic");
}

const TOOL_OFF: &str = "the eslint preview pass did not run: disabled via the project's settings";

/// The model read the code for the rule of an outside tool, and the tool did not run after it.
fn read_and_tool_did_not_run(report: &mut ScanReport, repo: &str, why: &str, found: usize) {
    let l = &mut report.ledger;
    l.record_rule(repo, BY_TOOL, RuleTier::ExternalTool, true, None, 3, 0);
    l.record_rule(repo, BY_TOOL, RuleTier::Semantic, true, None, 3, found);
    l.correct_rule_after_external_pass(repo, BY_TOOL, false, Some(why.to_string()), found);
    let ids = &mut report.provenance.audited_rule_ids;
    if !ids.iter().any(|id| id == BY_TOOL) {
        ids.push(BY_TOOL.to_string());
    }
}

/// The rows of `rule` on the Not checked sheet as (Kind of gap, Why).
fn gaps_of(package: &super::ProductPackage, rule: &str) -> Vec<(String, String)> {
    let gaps = sheet_column(package, v::NOT_CHECKED, v::H_GAP);
    let why = sheet_column(package, v::NOT_CHECKED, v::H_WHY);
    sheet_column(package, v::NOT_CHECKED, v::H_RULE_ID)
        .iter()
        .zip(gaps.into_iter().zip(why))
        .filter(|(id, _)| *id == rule)
        .map(|(_, row)| row)
        .collect()
}

/// The whole Result cell of `rule` on Rules checked.
fn result_of(package: &super::ProductPackage, rule: &str) -> String {
    let ids = sheet_column(package, v::RULES_CHECKED, v::H_RULE_ID);
    let at = ids.iter().position(|id| id == rule).expect("the rule");
    sheet_column(package, v::RULES_CHECKED, v::H_RESULT)[at].clone()
}

fn assert_no_rule_claim(package: &super::ProductPackage) {
    let found = &package.rule_claim_problems;
    assert!(found.is_empty(), "{found:?}");
}

/// The model read the code for a rule whose tool did not run: no sheet calls the rule not run
/// beside one that says that a model reviewed it, and the gap carries the tool's reason.
#[tokio::test]
async fn a_rule_a_model_read_whose_tool_did_not_run_says_the_same_everywhere() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    read_and_tool_did_not_run(&mut report, REPO, TOOL_OFF, 0);
    let (package, entries) = built(report, Some(&corpus));
    let why = "A model read the code for this rule. The ESLint check did not run: it was turned \
               off for this inspection.";
    assert_eq!(how(&package, BY_TOOL), "Model-reviewed");
    assert_eq!(
        gaps_of(&package, BY_TOOL),
        [("Rule checked in part".to_string(), why.to_string())]
    );
    assert_eq!(
        result_of(&package, BY_TOOL),
        "Not fully checked, see the Not checked sheet"
    );
    let coverage: serde_json::Value =
        serde_json::from_slice(&entries["json/coverage.json"]).unwrap();
    let row = &coverage.as_array().unwrap()[0];
    assert_eq!(row["rule_id"], BY_TOOL);
    assert_eq!(row["how_checked"], "Model-reviewed");
    assert_eq!(row["result"], "partly_checked");
    assert_eq!(row["not_fully_checked"], true);
    assert_eq!(row["findings_count"], 0);
    let of_pdf: Vec<(&str, &str)> = package
        .report_json
        .rules_not_run
        .iter()
        .map(|r| (r.rule_id.as_str(), r.reason.as_str()))
        .collect();
    assert_eq!(of_pdf, [(BY_TOOL, why)], "the PDF's data");
    let other = &package.report_json.counts.other;
    assert_eq!((other.rules_checked, other.rules_with_gap), (0, 1));
    assert_no_rule_claim(&package);
}

/// A finding under the rule from another check: the words say so, and never "not reviewed".
#[tokio::test]
async fn a_rule_a_model_read_that_has_a_problem_is_not_called_not_reviewed() {
    let corpus = library().await;
    let mut report = report_of(vec![found_by_the_model(BY_TOOL, 3)]);
    let stored = camerata_api_types::not_checked::not_reviewed_with_findings_from_other_checks(
        "the eslint preview pass",
        1,
    );
    read_and_tool_did_not_run(&mut report, REPO, &stored, 1);
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, BY_TOOL), "Model-reviewed");
    assert_eq!(
        result_of(&package, BY_TOOL),
        "Found 1 place\nNot fully checked, see the Not checked sheet"
    );
    assert_eq!(
        gaps_of(&package, BY_TOOL),
        [(
            "Rule checked in part".to_string(),
            "A model read the code for this rule. The ESLint check did not run. The finding under \
             this rule came from another check, so there may be more."
                .to_string()
        )]
    );
    assert_no_rule_claim(&package);
}

/// The rule in two repos: the model read the code of the first, and `second` says what happened in
/// the other.
fn read_in_one_of_two(second: Option<&str>) -> ScanReport {
    let mut report = report_of(Vec::new());
    report.repos = vec!["acme/api".to_string(), "acme/web".to_string()];
    read_and_tool_did_not_run(&mut report, "acme/api", TOOL_OFF, 0);
    let (ran, why) = (second.is_none(), second.map(str::to_string));
    report
        .ledger
        .record_rule("acme/web", BY_TOOL, RuleTier::ExternalTool, ran, why, 3, 0);
    report
}

/// The tool ran on neither repo and the model read the code of one: the gap names it.
#[tokio::test]
async fn the_gap_names_the_repo_whose_code_a_model_read() {
    let corpus = library().await;
    let (package, _) = built(read_in_one_of_two(Some(TOOL_OFF)), Some(&corpus));
    assert_eq!(how(&package, BY_TOOL), "Model-reviewed");
    assert_eq!(
        gaps_of(&package, BY_TOOL),
        [(
            "Rule checked in part".to_string(),
            "A model read the code for this rule on acme/api. The ESLint check did not run: it \
             was turned off for this inspection."
                .to_string()
        )]
    );
    assert_eq!(
        result_of(&package, BY_TOOL),
        "Not reviewed in every service\n\
         acme/api: Not fully checked: a model read the code for this rule. The ESLint check did \
         not run: it was turned off for this inspection.\n\
         acme/web: Not reviewed: the ESLint check did not run: it was turned off for this \
         inspection."
    );
    assert_no_rule_claim(&package);
}

/// The tool ran on one repo and only the model read the other: the gap never says that the rule
/// did not run there.
#[tokio::test]
async fn a_repo_only_a_model_read_is_not_called_not_run_beside_one_the_tool_checked() {
    let corpus = library().await;
    let (package, _) = built(read_in_one_of_two(None), Some(&corpus));
    assert_eq!(how(&package, BY_TOOL), "Tool, Model-reviewed");
    assert_eq!(
        gaps_of(&package, BY_TOOL),
        [(
            "Rule checked in part".to_string(),
            "checked on acme/web; checked in part, by a model, on acme/api: the ESLint check did \
             not run: it was turned off for this inspection."
                .to_string()
        )]
    );
    assert_eq!(
        result_of(&package, BY_TOOL),
        "Not fully checked, see the Not checked sheet\n\
         acme/api: Not fully checked: a model read the code for this rule. The ESLint check did \
         not run: it was turned off for this inspection.\n\
         acme/web: Clean"
    );
    assert_no_rule_claim(&package);

    // The tool read part of the other repo: no text says that it was checked in full.
    let mut report = read_in_one_of_two(None);
    report
        .ledger
        .note_partial_rule(BY_TOOL, "acme/web", "read 4 of 10 files");
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(
        gaps_of(&package, BY_TOOL),
        [(
            "Rule checked in part".to_string(),
            "acme/web: read 4 of 10 files; checked on acme/web; checked in part, by a model, on \
             acme/api: the ESLint check did not run: it was turned off for this inspection."
                .to_string()
        )]
    );
}

/// The model judged some of the candidates and the rest were over the limit: our code and the
/// model both worked on the rule, so the sheet does not call it "not run".
#[tokio::test]
async fn a_rule_whose_candidates_were_judged_in_part_is_not_called_not_run() {
    use crate::onboard::clone_advisory::{record_in_ledger, JudgeCounts, JudgeOutcome};
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    let counts = JudgeCounts {
        found: 3,
        judged: 1,
        rejected: 1,
        over_cap: 2,
        ..JudgeCounts::default()
    };
    let outcome = JudgeOutcome {
        counts: std::iter::once((
            camerata_checks::clone_rules::CloneRule::SingleSourceLogic,
            counts,
        ))
        .collect(),
        model_calls: 1,
        model_available: true,
        files_read: 7,
        ..JudgeOutcome::default()
    };
    record_in_ledger(&mut report.ledger, REPO, &outcome);
    report.provenance.audited_rule_ids.push(JUDGED.to_string());
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, JUDGED), "Deterministic, Model-reviewed");
    let gaps = gaps_of(&package, JUDGED);
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    assert_eq!(gaps[0].0, "Rule checked in part");
    assert!(!gaps[0].1.contains("A model read"), "{gaps:?}");
    assert_no_rule_claim(&package);
}

/// The checks by code were turned off and the model read the code for their rules.
#[tokio::test]
async fn a_rule_of_a_check_that_was_off_says_that_the_model_read_it() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    record(
        &mut report,
        FLOOR,
        RuleTier::Deterministic,
        Some(DETERMINISTIC_DESELECTED_REASON),
    );
    record(&mut report, FLOOR, RuleTier::Semantic, None);
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, FLOOR), "Model-reviewed");
}

/// Who found a problem: the row's own producer, whatever standard its rule cites.
#[tokio::test]
async fn a_problem_the_model_found_is_never_called_deterministic() {
    let corpus = library().await;
    let mut by_code = problem(FLOOR, "src/k.ts", 5, "high", "A key is in the code", None);
    by_code.captures.insert(
        PRODUCED_TIER_CAPTURE.to_string(),
        "deterministic".to_string(),
    );
    let mut report = report_of(vec![
        found_by_the_model(MODEL_ONLY, 3),
        found_by_the_model(FLOOR_AND_MODEL, 9),
        by_code,
    ]);
    record(&mut report, MODEL_ONLY, RuleTier::Semantic, None);
    record(&mut report, FLOOR_AND_MODEL, RuleTier::Deterministic, None);
    record(&mut report, FLOOR, RuleTier::Deterministic, None);
    let (package, entries) = built(report, Some(&corpus));

    let ids = sheet_column(&package, v::ALL_PROBLEMS, v::H_RULE_IDS);
    let sources = sheet_column(&package, v::ALL_PROBLEMS, v::H_SOURCE);
    let doc = inspection(&entries);
    let mut said: Vec<(String, String, String)> = doc["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            let rule = r["rule_id"].as_str().unwrap().to_string();
            let at = ids.iter().position(|id| *id == rule).expect("on the sheet");
            let json = r["provenance"].as_str().unwrap().to_string();
            (rule, sources[at].clone(), json)
        })
        .collect();
    said.sort();
    let want = [
        (FLOOR_AND_MODEL, "Model-reviewed", "AI-advisory"),
        (FLOOR, "Deterministic", "Deterministic"),
        (MODEL_ONLY, "Model-reviewed", "AI-advisory"),
    ]
    .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(said, want);
}

/// A rule an old inspection left out says that it was not checked, and nothing about what the
/// client's own build does.
#[tokio::test]
async fn a_rule_left_out_of_an_old_inspection_promises_nothing_about_the_clients_build() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    report.excluded_mechanical_rules = vec![BY_TOOL.to_string()];
    let (package, _) = built(report, Some(&corpus));
    let grid = super::xlsx_sheet_grid(&package.xlsx, v::NOT_CHECKED).unwrap();
    let row = grid
        .iter()
        .find(|r| r.iter().any(|c| c == BY_TOOL))
        .expect("the rule is listed")
        .join(" | ");
    assert!(!row.contains("CI"), "{row}");
    assert!(row.contains("not checked"), "{row}");
}

/// A report saved before the run recorded its rules: a rule with no problem reads clean there, so
/// the column says that the record is missing and claims neither a check nor its absence.
#[tokio::test]
async fn a_report_with_no_run_record_says_that_it_was_not_recorded() {
    let corpus = library().await;
    let mut report = report_of(Vec::new());
    report.provenance.audited_rule_ids = vec![MODEL_ONLY.to_string()];
    assert!(report.ledger.rules().next().is_none(), "anti-vacuity");
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, MODEL_ONLY), "Not recorded");
}
