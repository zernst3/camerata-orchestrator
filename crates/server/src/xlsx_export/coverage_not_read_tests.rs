//! #855 golden: the workbook's Coverage sheet (Not checked) for a repo with a smart contract file,
//! a file of a type nothing reads, a Kotlin file and a package.json naming ethers. The rows the
//! change adds are pinned exactly: kind of gap, what, repo. "Rules applied" is not a gap: it is a
//! row of Rules checked, and a clean run still says "Everything in scope was checked.".

use std::collections::HashMap;

use crate::onboard::propose::detect_stack;
use crate::scan_ledger::{RepoSkips, RuleTier, ScanInputFacts, SkippedFileList};
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "owner/repo";

fn report() -> crate::onboard::ScanReport {
    let mut report = super::tests::report_with(Vec::new(), vec!["SEC-NO-HARDCODED-SECRETS-1"]);
    let files: Vec<(String, String)> = [
        (
            "package.json",
            r#"{"dependencies":{"ethers":"^6.13.0","react":"^18"}}"#,
        ),
        ("src/app.tsx", "export const A = () => null;\n"),
        ("android/Main.kt", "fun main() {}\n"),
    ]
    .iter()
    .map(|(p, c)| (p.to_string(), c.to_string()))
    .collect();
    report.stacks = vec![detect_stack(REPO, &files)];
    let sizes = HashMap::from([
        ("contracts/Token.sol".to_string(), 120u64),
        ("notes.zzz".to_string(), 6u64),
    ]);
    let mut list = SkippedFileList::default();
    list.record_repo(
        REPO,
        RepoSkips {
            too_deeply_nested: Vec::new(),
            oversize: Vec::new(),
            beyond_cap: Vec::new(),
            not_text: Vec::new(),
            excluded_by_agreement: Vec::new(),
            long_line: Vec::new(),
            generated: Vec::new(),
            generated_unsearched: Vec::new(),
            not_inspected_type: vec!["contracts/Token.sol".to_string()],
            unrecognized: vec!["notes.zzz".to_string()],
            unrecognized_types: vec![(".zzz".to_string(), 1)],
            excluded_never_read: Vec::new(),
            symlink: Vec::new(),
            submodule: Vec::new(),
            name_not_text: Vec::new(),
            sizes: &sizes,
            file_cap: crate::onboard::files::HARD_CAP_FILES,
        },
    );
    let skipped_totals = list.totals();
    let unrecognized_types = list.unrecognized_types();
    let (skipped_files, skipped_beyond_cap_total) = list.finish();
    report.ledger.record_input(ScanInputFacts {
        skipped_files,
        skipped_beyond_cap_total,
        skipped_totals,
        unrecognized_types,
        ..ScanInputFacts::default()
    });
    for rule in [
        "SEC-NO-HARDCODED-SECRETS-1",
        "JAVASCRIPT-PUBLIC-ENV-PREFIX-SECRET-1",
    ] {
        report
            .ledger
            .record_rule(REPO, rule, RuleTier::Semantic, true, None, 3, 0);
    }
    report
}

#[test]
fn the_coverage_sheet_carries_both_groups_and_the_general_rules_lines() {
    let report = report();
    let bytes = super::build_workbook(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    )
    .unwrap();
    let grid = crate::release_gate::xlsx_sheet_grid(&bytes, v::NOT_CHECKED).unwrap();
    let col = |name: &str| {
        grid[0]
            .iter()
            .position(|h| h == name)
            .unwrap_or_else(|| panic!("no {name:?} column: {:?}", grid[0]))
    };
    let (gap, what, why, repo) = (col(v::H_GAP), col(v::H_WHAT), col(v::H_WHY), col(v::H_REPO));
    let rows: Vec<[&str; 4]> = grid
        .iter()
        .skip(1)
        .map(|r| {
            let cell = |i: usize| r.get(i).map(String::as_str).unwrap_or_default();
            [cell(gap), cell(what), cell(why), cell(repo)]
        })
        .filter(|[g, w, why, _]| {
            *g == v::RULES_APPLIED_AREA
                || *g == v::GAP_GENERAL_RULES_ONLY
                || w.contains(".zzz")
                || w.contains(".sol")
                || why.contains("Smart contract")
        })
        .collect();
    assert_eq!(
        rows,
        [
            [
                v::GAP_GENERAL_RULES_ONLY,
                "Kotlin: read under the general rules only; no rules written for Kotlin yet.",
                "",
                REPO
            ],
            [
                v::GAP_GENERAL_RULES_ONLY,
                "Blockchain client (ethers): read under the general rules only; no blockchain \
                 rules yet.",
                "",
                REPO
            ],
            [
                v::GAP_FILE_NOT_READ,
                "contracts/Token.sol",
                "Smart contract code (outside this inspection)",
                REPO
            ],
            [
                v::GAP_FILE_NOT_READ,
                "notes.zzz",
                "File type not recognized",
                REPO
            ],
            [
                v::GAP_FILE_NOT_READ,
                "File type not recognized (.zzz, 1 file)",
                "",
                REPO
            ],
        ],
        "{grid:?}"
    );
    // Neither file is counted: the summary says both were not read and not searched.
    let summary = grid
        .iter()
        .skip(1)
        .find(|r| {
            r.get(what)
                .is_some_and(|w| w.contains("not read for the inspection"))
        })
        .map(|r| r[what].clone())
        .unwrap_or_else(|| panic!("no summary row: {grid:?}"));
    assert!(
        summary.starts_with(
            "2 files were not read for the inspection: 1 of smart contract code (outside this \
             inspection), 1 of a file type not recognized."
        ),
        "{summary}"
    );
}

/// A submodule that was not fetched has its own row on the Not checked sheet, by path.
#[test]
fn a_submodule_that_was_not_fetched_has_a_row_with_its_path() {
    let mut list = SkippedFileList::default();
    list.push(
        REPO,
        "libs/shared".to_string(),
        crate::scan_ledger::SkipReason::Submodule,
    );
    let skipped_totals = list.totals();
    let (skipped_files, _) = list.finish();
    let mut report = report();
    report.ledger.record_input(ScanInputFacts {
        skipped_files,
        skipped_totals,
        ..ScanInputFacts::default()
    });
    let rows = rows_starting(&workbook(report), v::NOT_CHECKED, v::GAP_FILE_NOT_READ);
    let row = rows
        .iter()
        .find(|r| r.iter().any(|c| c == "libs/shared"))
        .unwrap_or_else(|| panic!("not named: {rows:?}"));
    assert!(
        row.contains(
            &"a Git submodule that was not fetched; none of its files were read".to_string()
        ),
        "{row:?}"
    );
}

/// The rows of `sheet` whose first column is `first`.
fn rows_starting(bytes: &[u8], sheet: &str, first: &str) -> Vec<Vec<String>> {
    crate::release_gate::xlsx_sheet_grid(bytes, sheet)
        .unwrap()
        .into_iter()
        .filter(|r| r.first().is_some_and(|c| c == first))
        .collect()
}

fn workbook(report: crate::onboard::ScanReport) -> Vec<u8> {
    super::build_workbook(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    )
    .unwrap()
}

/// Review round 2: "Rules applied" is on the Rules checked sheet, one row per repo, and never on
/// Not checked.
#[test]
fn rules_applied_is_a_row_of_rules_checked_not_a_gap() {
    let bytes = workbook(report());
    let applied = rows_starting(&bytes, v::RULES_CHECKED, v::RULES_APPLIED_AREA);
    assert_eq!(applied.len(), 1, "{applied:?}");
    assert_eq!(applied[0][1], REPO, "{applied:?}");
    assert_eq!(applied[0][2], "Javascript, Universal.", "{applied:?}");
    assert!(rows_starting(&bytes, v::NOT_CHECKED, v::RULES_APPLIED_AREA).is_empty());
}

/// Review round 2: a run with nothing left out still reads as clean. The workbook's Not checked
/// sheet says "Everything in scope was checked.", the PDF data has no gap (so no "not reviewed"
/// card), and the Rules applied line is still stated.
#[test]
fn a_clean_run_still_reads_everything_in_scope_was_checked() {
    let mut report = super::tests::report_with(Vec::new(), vec!["SEC-NO-HARDCODED-SECRETS-1"]);
    report.ledger.record_rule(
        REPO,
        "SEC-NO-HARDCODED-SECRETS-1",
        RuleTier::Semantic,
        true,
        None,
        3,
        0,
    );
    let grid =
        crate::release_gate::xlsx_sheet_grid(&workbook(report.clone()), v::NOT_CHECKED).unwrap();
    assert!(
        grid.iter().any(|r| r
            .first()
            .is_some_and(|c| c == "Everything in scope was checked.")),
        "{grid:?}"
    );
    // What no inspection covers stands above the table on every workbook, also on a clean one.
    let with_notes =
        crate::release_gate::xlsx_sheet_grid_with_notes(&workbook(report.clone()), v::NOT_CHECKED)
            .unwrap();
    let above: Vec<&str> = with_notes[..2]
        .iter()
        .map(|r| r.first().map_or("", String::as_str))
        .collect();
    assert_eq!(
        above,
        [
            "No penetration testing or live exploitation was performed.",
            "Legal and regulatory requirements, such as HIPAA, were not assessed.",
        ]
    );
    // They are no rows of the table: Start here still says that nothing was left out.
    let start =
        crate::release_gate::xlsx_sheet_grid(&workbook(report.clone()), v::START_HERE).unwrap();
    let listed = start
        .iter()
        .find(|r| r.iter().any(|c| c == v::NOT_CHECKED))
        .unwrap_or_else(|| panic!("Start here lists the sheet: {start:?}"));
    assert!(listed.iter().any(|c| c == "0"), "{listed:?}");
    let pdf = crate::report_export::build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&report.seal(), &HashMap::new()),
        Some(crate::export_rules::test_support::bundled_rules()),
        &crate::report_export::ReportOptions::default(),
    );
    assert!(pdf.coverage_gaps.is_empty(), "{:?}", pdf.coverage_gaps);
    assert_eq!(pdf.coverage_gaps.rules_applied.len(), 1);
    assert!(pdf.coverage_gaps.rules_applied[0]
        .text
        .starts_with("Rules applied: "));
}

/// Review round 3: a run with no rule rows still says "No rules were recorded as checked for this
/// inspection.", first, above its Rules applied row (before, that row hid the empty note), and
/// Start here counts both rows the sheet holds.
#[test]
fn a_run_with_no_rules_still_says_so_above_rules_applied() {
    let none = workbook(super::tests::report_with(Vec::new(), Vec::new()));
    let grid = crate::release_gate::xlsx_sheet_grid(&none, v::RULES_CHECKED).unwrap();
    let body: Vec<&Vec<String>> = grid.iter().skip(1).collect();
    assert_eq!(body.len(), 2, "{grid:?}");
    assert!(
        body[0]
            .iter()
            .any(|c| c == "No rules were recorded as checked for this inspection."),
        "{grid:?}"
    );
    assert_eq!(body[1][0], v::RULES_APPLIED_AREA, "{grid:?}");
    assert_eq!(body[1][2], "none ran on this repository.", "{grid:?}");
    let start = crate::release_gate::xlsx_sheet_grid(&none, v::START_HERE).unwrap();
    let row = start
        .iter()
        .find(|r| r.first().is_some_and(|c| c == v::RULES_CHECKED))
        .expect("Rules checked on Start here");
    assert_eq!(row[2], "2", "{row:?}");
}
