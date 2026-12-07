//! #855 golden: the workbook's Coverage sheet (Not checked) for a repo with a smart contract file,
//! a file of a type nothing reads, a Kotlin file and a package.json naming ethers. The rows the
//! change adds are pinned exactly: kind of gap, what, repo.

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
            *g == v::GAP_RULES_APPLIED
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
                v::GAP_RULES_APPLIED,
                "Rules applied: Javascript, Universal.",
                "",
                REPO
            ],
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
