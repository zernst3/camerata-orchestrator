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
