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
    let (package, _) = built(report, Some(&corpus));
    assert_eq!(how(&package, JUDGED), "Not recorded");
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
