//! A selected rule that never ran is never called checked, clean or healthy, on any surface.

use super::archive::xlsx_sheet_grid;
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::ScanReport;
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::{json_path, DS_COVERAGE};

const REPO: &str = "acme/portal";
const RAN: &str = "SEC-NO-RAW-SQL-CONCAT-1";
const NEVER: &str = "ARCH-HANDLER-NO-DB-1";
const EMPTY: &str = "ARCH-DEAD-CODE-1";
const PART: &str = "RUST-NO-UNWRAP-1";
const CLEAN: &str = "ARCH-NO-LEAKY-ERROR-DETAILS-1";

/// Five selected rules: one found something, one ran clean, one never ran, one had no file to
/// look at and one ran on part of the code.
fn five_rules() -> ScanReport {
    let mut report = scan_report();
    report.provenance.audited_rule_ids = [RAN, NEVER, EMPTY, PART, CLEAN]
        .map(str::to_string)
        .to_vec();
    let l = &mut report.ledger;
    l.record_rule(REPO, RAN, RuleTier::Semantic, true, None, 10, 1);
    l.record_rule(REPO, CLEAN, RuleTier::Semantic, true, None, 10, 0);
    l.record_rule(
        REPO,
        NEVER,
        RuleTier::Semantic,
        false,
        Some("the spend limit stopped the review".to_string()),
        0,
        0,
    );
    l.record_rule(
        REPO,
        EMPTY,
        RuleTier::Semantic,
        false,
        Some("no file in this inspection's file set is one this rule applies to".to_string()),
        0,
        0,
    );
    l.record_rule(REPO, PART, RuleTier::Semantic, true, None, 4, 0);
    l.note_partial_rule(PART, REPO, "read 4 of 10 files");
    report
}

fn package_of(report: ScanReport) -> ProductPackage {
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(
        &sealed,
        &std::collections::HashMap::new(),
    );
    let options = client_options();
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let pdf = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    assemble_package(&reviewed, None, &options, "acme-portal", (json, data, pdf))
        .expect("the package assembles")
}

/// Each row of a sheet as (Rule id, the cell under `header`).
fn by_rule(package: &ProductPackage, sheet: &str, header: &str) -> Vec<(String, String)> {
    let grid = xlsx_sheet_grid(&package.xlsx, sheet).expect("the sheet reads");
    let at = |h: &str| grid[0].iter().position(|c| c == h).expect("the column");
    let (id, cell) = (at(v::H_RULE_ID), at(header));
    let get = |r: &Vec<String>, i: usize| r.get(i).cloned().unwrap_or_default();
    grid.iter()
        .skip(1)
        .map(|r| (get(r, id), get(r, cell)))
        .collect()
}

fn cell(rows: &[(String, String)], rule: &str) -> String {
    rows.iter()
        .find(|(id, _)| id == rule)
        .unwrap_or_else(|| panic!("{rule} has no row: {rows:?}"))
        .1
        .clone()
}

#[test]
fn the_rules_checked_sheet_calls_only_a_rule_that_ran_everywhere_clean() {
    let package = package_of(five_rules());
    let results = by_rule(&package, v::RULES_CHECKED, v::H_RESULT);
    assert_eq!(cell(&results, CLEAN), "Clean");
    assert_eq!(cell(&results, RAN), "Found 1 place");
    for rule in [NEVER, EMPTY, PART] {
        let result = cell(&results, rule);
        assert!(!result.starts_with("Clean"), "{rule}: {result:?}");
    }
    let gaps = by_rule(&package, v::NOT_CHECKED, v::H_GAP);
    assert_eq!(cell(&gaps, NEVER), "Rule not run");
    assert_eq!(
        cell(&gaps, PART),
        "Rule checked part of the files",
        "a rule that ran on part of the code is never said not to have run"
    );
}

#[test]
fn the_scorecard_the_counts_and_the_start_line_count_only_the_rules_that_ran() {
    let package = package_of(five_rules());
    let rows = &package.report_json.scorecard.rows;
    let sum = |f: fn(&crate::report_export::CategoryRowJson) -> usize| -> usize {
        rows.iter().map(f).sum()
    };
    assert_eq!(sum(|r| r.audited_rules), 2, "{rows:?}");
    assert_eq!(sum(|r| r.clean_rules), 1, "{rows:?}");
    assert_eq!(package.report_json.counts.other.rules_checked, 2);
    let start = xlsx_sheet_grid(&package.xlsx, v::START_HERE).expect("Start here reads");
    let line = start
        .iter()
        .flatten()
        .find(|c| c.starts_with("We checked "))
        .expect("the line");
    assert!(line.starts_with("We checked 2 rules against"), "{line}");
    assert!(
        line.contains("A further 2 could not be fully checked"),
        "{line}"
    );
    assert!(line.contains("1 had nothing to check here"), "{line}");
}

#[test]
fn an_area_with_no_rule_checked_is_never_clean() {
    let mut report = scan_report();
    report.findings.clear();
    report.provenance.audited_rule_ids = vec![NEVER.to_string()];
    report
        .ledger
        .record_rule(REPO, NEVER, RuleTier::Semantic, false, None, 0, 0);
    let package = package_of(report);
    let rows = &package.report_json.scorecard.rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].status, "Not checked");
    let start = xlsx_sheet_grid(&package.xlsx, v::START_HERE).expect("Start here reads");
    assert!(
        !start
            .iter()
            .flatten()
            .any(|c| c.contains("came back clean")),
        "nothing ran, so nothing came back clean"
    );
}

#[test]
fn the_coverage_file_says_what_happened_to_each_rule() {
    let package = package_of(five_rules());
    let bytes = &package
        .datasets
        .iter()
        .find(|(name, _)| *name == json_path(DS_COVERAGE))
        .expect("the coverage file")
        .1;
    let rows: Vec<serde_json::Value> = serde_json::from_slice(bytes).expect("it parses");
    let got: Vec<(&str, &str)> = rows
        .iter()
        .map(|r| {
            (
                r["rule_id"].as_str().unwrap_or_default(),
                r["result"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            (RAN, "found"),
            (NEVER, "not_checked"),
            (EMPTY, "nothing_to_check"),
            (PART, "partly_checked"),
            (CLEAN, "clean"),
        ]
    );
}

#[test]
fn an_honest_package_has_no_rule_claim_problem() {
    let package = package_of(five_rules());
    assert!(
        package.rule_claim_problems.is_empty(),
        "{:?}",
        package.rule_claim_problems
    );
}

#[test]
fn the_gate_refuses_each_surface_that_calls_a_rule_checked_that_never_ran() {
    let report = five_rules();
    let package = package_of(report.clone());
    let check = |json: &crate::report_export::AuditReportJson, datasets: &[(String, Vec<u8>)]| {
        rule_claim::problems(&report, json, datasets, &package.xlsx, "w.xlsx")
    };
    let honest = &package.report_json;
    assert!(check(honest, &package.datasets).is_empty());

    let mut wrong = honest.clone();
    wrong.scorecard.rows[0].clean_rules += 4;
    assert_eq!(check(&wrong, &package.datasets).len(), 1);

    let mut wrong = honest.clone();
    wrong.counts.other.rules_checked = 5;
    assert_eq!(check(&wrong, &package.datasets).len(), 1);

    let mut wrong = honest.clone();
    wrong.counts.other.rules_with_gap = 1;
    assert_eq!(check(&wrong, &package.datasets).len(), 1);

    let mut wrong = honest.clone();
    let mut healthy = honest.whats_healthy.rules[0].clone();
    healthy.rule_id = NEVER.to_string();
    wrong.whats_healthy.rules.push(healthy);
    assert_eq!(check(&wrong, &package.datasets).len(), 1);

    let mut datasets = package.datasets.clone();
    for (name, bytes) in &mut datasets {
        if *name == json_path(DS_COVERAGE) {
            *bytes = String::from_utf8_lossy(bytes)
                .replace("\"not_checked\"", "\"clean\"")
                .into_bytes();
        }
    }
    assert_eq!(check(honest, &datasets).len(), 1);

    // The workbook of the same report with the rule recorded as run.
    let mut ran = scan_report();
    ran.provenance = report.provenance.clone();
    for rule in [RAN, NEVER, EMPTY, PART, CLEAN] {
        let found = usize::from(rule == RAN);
        ran.ledger
            .record_rule(REPO, rule, RuleTier::Semantic, true, None, 10, found);
    }
    let clean_book = package_of(ran).xlsx;
    let problems = rule_claim::problems(&report, honest, &package.datasets, &clean_book, "w.xlsx");
    for rule in [NEVER, EMPTY, PART] {
        assert!(
            problems
                .iter()
                .any(|p| p.location.contains(rule) && p.message.contains("\"Clean\"")),
            "{rule} reads Clean: {problems:?}"
        );
    }
    // Its Not checked sheet names neither NEVER nor PART.
    assert!(
        problems.iter().any(|p| p.message.contains("names 0")),
        "{problems:?}"
    );
}

/// The gate computes the summary again from the counts, so what the summary says of the rules that
/// did not run has to come from the counts too.
#[test]
fn a_package_with_no_problem_and_a_rule_that_never_ran_says_so_and_is_released() {
    let mut report = five_rules();
    report.findings.clear();
    let package = package_of(report);
    let narrative = package.report_json.executive_summary.narrative.clone();
    assert!(
        narrative.contains("found no problems")
            && narrative.contains("2 rules were not fully checked"),
        "{narrative}"
    );
    if let Err(e) = release(package) {
        panic!("an honest package must be released: {e}");
    }
}

#[test]
fn the_gate_records_a_rule_claim_under_the_content_check() {
    let mut package = package_of(five_rules());
    package.rule_claim_problems = vec![Problem::new("a", "b", "made up", None)];
    match release(package) {
        Err(ReleaseError::Blocked(blocked)) => {
            assert!(blocked.to_string().contains("made up"), "{blocked}");
        }
        other => panic!("a false rule claim must block the release: {other:?}"),
    }
}
