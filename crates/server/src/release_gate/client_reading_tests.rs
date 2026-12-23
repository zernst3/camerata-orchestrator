//! One report that holds, at once, the three things a client read wrongly before (#1772), and
//! every file of its package read as the client reads it:
//!
//! * two problems on one line, where the heading of one is in other words than its rule's title;
//! * a duplicate that our own code found and a model confirmed;
//! * a rule that found a problem in one file and could not read another one it needs.
//!
//! Synthetic code only.

use std::collections::{BTreeMap, HashSet};

use serde_json::Value;

use super::fix_heading_tests::{built, library, problem, report_of, sheet_column};
use super::how_checked_tests::{confirmed_duplicate, record_the_judging};
use super::tasks_tests::{inspection, tickets};
use super::*;
use crate::onboard::{ScanReport, PRODUCED_TIER_CAPTURE};
use crate::scan_ledger::RuleTier;
use crate::xlsx_export::vocabulary as v;

const REPO: &str = "acme/portal";
const SERVER: &str = "ARCH-SERVER-AUTHZ-1";
const AUDIT: &str = "SQL-PRIVILEGED-WRITE-AUDIT-1";
const DUPLICATE: &str = "ARCH-SINGLE-SOURCE-LOGIC-1";
const RULES_FILES: &str = "FIREBASE-RULES-OPEN-1";
const ADMIN_HEADING: &str = "Any signed-in user can grant themselves the admin role";
const CHECK: &str = "Check on the server that the caller is an admin before the role is changed.";
const RECORD: &str = "Insert a row into audit_log in the same transaction.";

/// `firebase.json` names a rules file that is not among the files read, and another rules file
/// grants open access. The rows are the real check's own; no model is involved.
pub(super) fn rules_files_rows() -> Vec<crate::onboard::Finding> {
    let files = vec![
        (
            "firebase.json".to_string(),
            r#"{"firestore": {"rules": "firestore.rules"}, "storage": {"rules": "storage.rules"}}"#
                .to_string(),
        ),
        (
            "firestore.rules".to_string(),
            "rules_version = '2';\nservice cloud.firestore {\n  match /databases/{database}/documents {\n    match /orders/{id} {\n      allow read, write: if true;\n    }\n  }\n}\n"
                .to_string(),
        ),
    ];
    crate::onboard::audit_architectural(
        REPO,
        &files,
        &HashSet::from([RULES_FILES]),
        camerata_checks::extract::highlight_budget::HighlightBudget::unhurried(),
    )
    .into_iter()
    .filter(|f| f.rule_id == RULES_FILES)
    .collect()
}

fn all_three() -> ScanReport {
    let by_the_model = |rule, severity, heading, fix| {
        let mut f = problem(rule, "db/roles.sql", 12, severity, heading, Some(fix));
        f.captures
            .insert(PRODUCED_TIER_CAPTURE.to_string(), "semantic".to_string());
        f
    };
    let mut findings = vec![
        by_the_model(SERVER, "critical", ADMIN_HEADING, CHECK),
        by_the_model(AUDIT, "high", "The role change leaves no record", RECORD),
        confirmed_duplicate("src/cart.ts", 3),
        confirmed_duplicate("src/checkout.ts", 9),
    ];
    let rules_files = rules_files_rows();
    assert_eq!(rules_files.len(), 2, "one problem, one unread file");
    let emitted = rules_files.len();
    findings.extend(rules_files);
    let mut report = report_of(findings);
    record_the_judging(&mut report, 1, 1);
    let l = &mut report.ledger;
    l.record_rule(REPO, SERVER, RuleTier::Semantic, true, None, 7, 1);
    l.record_rule(REPO, AUDIT, RuleTier::Semantic, true, None, 7, 1);
    l.record_rule(
        REPO,
        RULES_FILES,
        RuleTier::Architectural,
        true,
        None,
        7,
        emitted,
    );
    let ids = &mut report.provenance.audited_rule_ids;
    ids.sort();
    ids.dedup();
    report
}

/// One row of a sheet or of a CSV file, by its headers.
pub(super) type Row = BTreeMap<String, String>;

/// The rows of a sheet as the client reads them.
pub(super) fn sheet(package: &ProductPackage, name: &str) -> Vec<Row> {
    let grid = xlsx_sheet_grid(&package.xlsx, name).expect("the sheet reads");
    grid.iter()
        .skip(1)
        .map(|r| grid[0].iter().cloned().zip(r.iter().cloned()).collect())
        .collect()
}

pub(super) fn csv_rows(entries: &BTreeMap<String, Vec<u8>>, name: &str) -> Vec<Row> {
    let mut reader = csv::Reader::from_reader(entries[name].as_slice());
    let head = reader.headers().unwrap().clone();
    reader
        .records()
        .map(|r| {
            let r = r.unwrap();
            head.iter()
                .map(str::to_string)
                .zip(r.iter().map(str::to_string))
                .collect()
        })
        .collect()
}

pub(super) fn of_rule<'a>(rows: &'a [Row], header: &str, rule: &str) -> &'a Row {
    rows.iter()
        .find(|r| r[header] == rule)
        .unwrap_or_else(|| panic!("no row of {rule}"))
}

pub(super) fn json_of<'a>(rows: &'a Value, rule: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["rule_id"] == rule)
        .unwrap_or_else(|| panic!("no row of {rule}"))
}

#[tokio::test]
async fn two_problems_on_one_line_each_keep_the_fix_written_for_them() {
    let corpus = library().await;
    let (package, entries) = built(all_three(), Some(&corpus));
    let title = |rule: &str| corpus.get_by_id(rule).unwrap().title.clone();

    // The PDF: the first problem of the list, with its own fix and no other.
    let data: Value = serde_json::from_str(&package.data_json).unwrap();
    let first = &data["escalations"]["items"][0];
    assert!(first["headline"]
        .as_str()
        .unwrap()
        .starts_with(ADMIN_HEADING));
    assert_eq!(first["what_to_do"], CHECK);

    // The workbook: one row for the place, both fixes, each under the name of its problem.
    let problems = sheet(&package, v::ALL_PROBLEMS);
    let row = problems
        .iter()
        .find(|r| r[v::H_PROBLEM].starts_with(ADMIN_HEADING))
        .expect("the problem");
    assert_eq!(
        row[v::H_WHAT_TO_DO_HERE],
        format!(
            "Flagged as {}: {CHECK}\n\nAlso flagged as {}: {RECORD}",
            title(SERVER),
            title(AUDIT)
        )
    );

    // The data files: each row its own fix.
    let doc = inspection(&entries);
    let csv = csv_rows(&entries, "csv/all-findings.csv");
    for (rule, fix) in [(SERVER, CHECK), (AUDIT, RECORD)] {
        assert_eq!(json_of(&doc["findings"], rule)["fix_specific"], fix);
        assert_eq!(of_rule(&csv, "rule_id", rule)["fix_specific"], fix);
    }

    // The tickets: where the audit fix stands, the name of its problem stands before it.
    let all = tickets(&entries);
    assert!(all.iter().any(|t| t["Description"].contains(CHECK)));
    for text in all.iter().map(|t| &t["Description"]) {
        for (rule, fix) in [(SERVER, CHECK), (AUDIT, RECORD)] {
            if text.contains(CHECK) && text.contains(RECORD) {
                let at = text.find(fix).unwrap();
                assert!(
                    text[..at].ends_with(&format!("{}: ", title(rule))),
                    "{text}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_duplicate_the_model_confirmed_is_called_deterministic_in_no_file() {
    let corpus = library().await;
    let (package, entries) = built(all_three(), Some(&corpus));
    let both = "Deterministic, Model-reviewed";

    let ids = sheet_column(&package, v::ALL_PROBLEMS, v::H_RULE_IDS);
    let sources = sheet_column(&package, v::ALL_PROBLEMS, v::H_SOURCE);
    let of_duplicate: Vec<&String> = ids
        .iter()
        .zip(&sources)
        .filter(|(id, _)| *id == DUPLICATE)
        .map(|(_, s)| s)
        .collect();
    assert_eq!(of_duplicate, ["Model-reviewed", "Model-reviewed"]);

    let checked = sheet(&package, v::RULES_CHECKED);
    let how = |rule| &of_rule(&checked, v::H_RULE_ID, rule)[v::H_HOW_WE_CHECKED];
    assert_eq!(how(DUPLICATE), both);
    assert_eq!(how(SERVER), "Model-reviewed");
    assert_eq!(how(RULES_FILES), "Deterministic");

    let doc = inspection(&entries);
    let csv = csv_rows(&entries, "csv/all-findings.csv");
    for row in doc["findings"].as_array().unwrap() {
        if row["rule_id"] == DUPLICATE {
            assert_eq!(row["provenance"], "AI-advisory");
        }
    }
    assert_eq!(
        of_rule(&csv, "rule_id", DUPLICATE)["provenance"],
        "AI-advisory"
    );

    // The words the two columns use are explained: what "both" means, and that a model's answer
    // can stand on a candidate that code found.
    let glossary = sheet(&package, v::GLOSSARY);
    let says = |term: &str| {
        glossary
            .iter()
            .find_map(|r| r.values().any(|c| c == term).then(|| r.values()))
            .map(|cells| cells.cloned().collect::<Vec<_>>().join(" "))
            .unwrap_or_default()
    };
    assert!(
        says("How we checked").contains("a model decides which of them are real"),
        "{}",
        says("How we checked")
    );
    assert!(
        says("Model-reviewed").contains("confirmed by a model"),
        "{}",
        says("Model-reviewed")
    );
}

#[tokio::test]
async fn a_rule_that_found_something_and_could_not_finish_says_both() {
    let corpus = library().await;
    let (package, entries) = built(all_three(), Some(&corpus));

    let checked = sheet(&package, v::RULES_CHECKED);
    let result = &of_rule(&checked, v::H_RULE_ID, RULES_FILES)[v::H_RESULT];
    assert_eq!(
        result,
        "Found 1 place\nNot fully checked, see the Not checked sheet"
    );
    // The same number as the rows the client can count.
    let on_all_problems = sheet_column(&package, v::ALL_PROBLEMS, v::H_RULE_IDS)
        .iter()
        .filter(|id| *id == RULES_FILES)
        .count();
    assert_eq!(on_all_problems, 1);

    let gaps: Vec<String> = sheet(&package, v::NOT_CHECKED)
        .iter()
        .filter(|r| r[v::H_RULE_ID] == RULES_FILES)
        .map(|r| r[v::H_GAP].clone())
        .collect();
    assert!(
        gaps.iter().any(|g| g == v::GAP_RULE_COULD_NOT_COMPLETE)
            && gaps.iter().any(|g| g == v::GAP_RULE_PART_OF_FILES),
        "{gaps:?}"
    );

    let coverage: Value = serde_json::from_slice(&entries["json/coverage.json"]).unwrap();
    let row = json_of(&coverage, RULES_FILES);
    assert_eq!(row["result"], "found");
    assert_eq!(row["not_fully_checked"], true);
    assert_eq!(row["findings_count"], 1);
    let csv = csv_rows(&entries, "csv/coverage.csv");
    let of_csv = of_rule(&csv, "rule_id", RULES_FILES);
    assert_eq!(
        (
            of_csv["result"].as_str(),
            of_csv["not_fully_checked"].as_str(),
            of_csv["findings_count"].as_str()
        ),
        ("found", "true", "1")
    );

    // One number everywhere: this is the only rule of the report with a gap, and it found a
    // problem, so it is among the rules checked too.
    let other = &package.report_json.counts.other;
    assert_eq!((other.rules_checked, other.rules_with_gap), (4, 1));
    let of_areas: usize = package
        .report_json
        .scorecard
        .rows
        .iter()
        .map(|r| r.rules_with_gap)
        .sum();
    assert_eq!(of_areas, 1);
}

/// Rules checked as a whole: every rule of the report with its whole result.
#[tokio::test]
async fn every_result_of_the_report_reads_in_full() {
    let corpus = library().await;
    let (package, _) = built(all_three(), Some(&corpus));
    let mut said: Vec<(String, String, String)> = sheet(&package, v::RULES_CHECKED)
        .into_iter()
        .filter(|r| !r[v::H_RULE_ID].is_empty())
        .map(|r| {
            let cell = |h: &str| r[h].clone();
            (
                cell(v::H_RULE_ID),
                cell(v::H_RESULT),
                cell(v::H_HOW_WE_CHECKED),
            )
        })
        .collect();
    said.sort();
    let want = [
        (SERVER, "Found 1 place", "Model-reviewed"),
        (DUPLICATE, "Found 2 places", "Deterministic, Model-reviewed"),
        (
            RULES_FILES,
            "Found 1 place\nNot fully checked, see the Not checked sheet",
            "Deterministic",
        ),
        (AUDIT, "Found 1 place", "Model-reviewed"),
    ]
    .map(|(a, b, c)| (a.to_string(), b.to_string(), c.to_string()));
    assert_eq!(said, want);
}

/// The gate reads the rows of the package itself: a coverage file that hides that the check did not
/// finish is refused.
#[tokio::test]
async fn the_gate_refuses_a_found_rule_that_hides_that_it_could_not_finish() {
    let corpus = library().await;
    let report = all_three();
    let (package, _) = built(report.clone(), Some(&corpus));
    let mut datasets = package.datasets.clone();
    let name = camerata_api_types::package_paths::json_path(
        camerata_api_types::package_paths::DS_COVERAGE,
    );
    let (_, bytes) = datasets.iter_mut().find(|(n, _)| *n == name).unwrap();
    let mut rows: Value = serde_json::from_slice(bytes).unwrap();
    for row in rows.as_array_mut().unwrap() {
        if row["rule_id"] == RULES_FILES {
            row["not_fully_checked"] = Value::Bool(false);
        }
    }
    *bytes = serde_json::to_vec(&rows).unwrap();
    let said = |datasets: &[(String, Vec<u8>)]| {
        rule_claim::problems(
            &report,
            &package.report_json,
            datasets,
            &package.xlsx,
            "w.xlsx",
        )
        .into_iter()
        .filter(|p| {
            p.message
                .contains("found a problem and could not be completed")
        })
        .map(|p| p.location)
        .collect::<Vec<_>>()
    };
    assert_eq!(said(&package.datasets), Vec::<String>::new());
    assert_eq!(said(&datasets), [RULES_FILES]);
}

/// The release gate lets the whole package out, so none of its own checks reads the three cases
/// differently.
#[tokio::test]
async fn the_gate_releases_the_report_with_all_three() {
    let corpus = library().await;
    let (package, _) = built(all_three(), Some(&corpus));
    if let Err(ReleaseError::Blocked(failure)) = release(package) {
        let found: Vec<String> = failure
            .report
            .problems()
            .map(|(_, p)| format!("{} | {} | {}", p.file, p.location, p.message))
            // The reviewer's decisions on the serious problems are a step of its own.
            .filter(|m| !m.contains("no reviewer decision is recorded for it"))
            .collect();
        assert!(found.is_empty(), "{}", found.join("\n"));
    }
}
