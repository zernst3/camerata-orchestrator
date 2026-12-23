//! A hold of the export re-check (#559) reads the same in the PDF's data, the workbook and the JSON,
//! with the counts, the fix under its heading and the gate's answer (#1772).
//!
//! Three problems of one rule, of which the re-check held one. Its row is read before anybody
//! decides it and after a decision made since the hold. A decision made before the hold stands in
//! the package as the reviewer made it, and the gate still refuses.
//!
//! Synthetic code only.

use std::collections::BTreeMap;

use camerata_api_types::decisions::{Decision, DecisionState, Scope};
use serde_json::Value;

use super::client_reading_tests::{sheet, Row};
use super::fix_heading_tests::{library, problem, report_of};
use super::tasks_tests::{inspection, ungated_entries_of};
use super::tests::client_options;
use super::*;
use crate::export_recheck::HoldRecord;
use crate::onboard::{Finding, PRODUCED_TIER_CAPTURE};
use crate::report_export::{apply_overlay, build_report_json, finding_key, render_data_json};
use crate::xlsx_export::vocabulary as v;

const RULE: &str = "ARCH-SERVER-AUTHZ-1";
const HELD_AT: &str = "2026-11-26T10:00:00Z";
const BEFORE: &str = "2026-11-25T10:00:00Z";
const AFTER: &str = "2026-11-27T10:00:00Z";

/// A problem the model found, with a heading and a fix that name its file.
fn found(path: &str, line: usize) -> Finding {
    let mut f = problem(
        RULE,
        path,
        line,
        "medium",
        &format!("The route in {path} has no check"),
        Some(&format!("Check the caller in {path}.")),
    );
    f.captures
        .insert(PRODUCED_TIER_CAPTURE.to_string(), "semantic".to_string());
    f
}

/// The reviewer's own Confirmed on `f`, made at `at`.
fn confirmed(f: &Finding, at: &str) -> Decision {
    Decision {
        id: format!("d-{}", f.path),
        key: finding_key(f),
        state: DecisionState::Confirmed,
        reason: "read it".to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: "reviewer".to_string(),
        decided_at: at.to_string(),
        run_id: "run-1".to_string(),
        engine_version: "test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        revoked_at: None,
        ruling_scope: None,
        kept_own: Vec::new(),
        replaces: None,
    }
}

/// The client package of the three problems, with a hold on the files `held` and the decisions
/// `decided` (file and time).
fn package(
    corpus: &camerata_rules::RuleSet,
    held: &[&str],
    decided: &[(&str, &str)],
) -> ProductPackage {
    let rows = [
        found("src/a.ts", 5),
        found("src/b.ts", 9),
        found("src/c.ts", 14),
    ];
    let row = |p: &str| rows.iter().find(|f| f.path == p).unwrap().clone();
    let holds: BTreeMap<String, HoldRecord> = held
        .iter()
        .map(|p| {
            (
                finding_key(&row(p)),
                HoldRecord {
                    since: HELD_AT.to_string(),
                    path: p.to_string(),
                    reason: format!(
                        "the cited file {p} is not a regular file at the inspected commit"
                    ),
                    sites: Vec::new(),
                },
            )
        })
        .collect();
    let decisions: Vec<Decision> = decided
        .iter()
        .map(|(p, at)| confirmed(&row(p), at))
        .collect();
    let sealed = report_of(rows.to_vec()).seal();
    let reviewed = apply_overlay(&sealed, &decisions, &[], &[]).with_recheck_holds(&holds);
    let options = client_options();
    let json = build_report_json(&reviewed, Some(corpus), &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        Some(corpus),
        &options,
        "acme",
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("assembles")
}

const HELD: &str = "src/a.ts";
const OPEN: [&str; 2] = ["src/b.ts", "src/c.ts"];

/// What the three surfaces say of the problem in one file, as each words it: whether it waits for
/// a decision, whether a reviewer confirmed it and the fix that stands with its heading.
#[derive(Debug, PartialEq)]
struct Reads {
    waits: bool,
    confirmed: bool,
    fix: String,
}

/// The files of the problems that wait for a decision and of those to act on, sorted.
#[derive(Debug, PartialEq)]
struct Lists {
    waiting: Vec<String>,
    for_action: Vec<String>,
}

fn sorted(files: impl Iterator<Item = String>) -> Vec<String> {
    let mut files: Vec<String> = files.collect();
    files.sort();
    files
}

fn in_the_pdf(report: &AuditReportJson) -> Lists {
    let m = &report.matrix;
    Lists {
        waiting: sorted(m.held.iter().map(|r| r.path.clone())),
        for_action: sorted(
            [&m.do_now, &m.do_next, &m.plan]
                .into_iter()
                .flatten()
                .map(|r| r.path.clone()),
        ),
    }
}

fn in_the_workbook(package: &ProductPackage) -> Lists {
    // A sheet with nothing to list holds one line that says so, with no file.
    let files = |rows: Vec<Row>| {
        let files = rows.into_iter().map(|r| r[v::H_FILE].clone());
        sorted(files.filter(|f| !f.is_empty()))
    };
    let mut open = sheet(package, v::ALL_PROBLEMS);
    open.retain(|r| r[v::H_NEEDS_A_DECISION] != "Yes");
    Lists {
        waiting: files(sheet(package, v::NEEDS_A_DECISION)),
        for_action: files(open),
    }
}

fn in_the_json(doc: &Value) -> Lists {
    let files = |waits: bool| {
        let rows = doc["findings"].as_array().unwrap().iter();
        sorted(
            rows.filter(|r| r["needs_review"] == waits && (r["bucket"] == "held") == waits)
                .map(|r| r["path"].as_str().unwrap().to_string()),
        )
    };
    Lists {
        waiting: files(true),
        for_action: files(false),
    }
}

fn workbook_reads(package: &ProductPackage, file: &str) -> Reads {
    let rows = sheet(package, v::ALL_PROBLEMS);
    let row = rows.iter().find(|r| r[v::H_FILE] == file).unwrap();
    let waits = row[v::H_NEEDS_A_DECISION] == "Yes";
    assert_eq!(row[v::H_FIX_ORDER] == v::NEEDS_A_DECISION, waits, "{row:?}");
    assert!(row[v::H_PROBLEM].contains(file), "its own heading: {row:?}");
    Reads {
        waits,
        confirmed: row[v::H_DECISION_SO_FAR] == v::CONFIRMED_BY_REVIEWER,
        fix: row[v::H_WHAT_TO_DO_HERE].clone(),
    }
}

fn json_reads(doc: &Value, file: &str) -> Reads {
    let mut rows = doc["findings"].as_array().unwrap().iter();
    let row = rows.find(|r| r["path"] == file).unwrap();
    let waits = row["needs_review"] == true;
    let label = row["disposition_label"].as_str().unwrap();
    assert_eq!(label.starts_with(v::NEEDS_A_DECISION), waits, "{label}");
    assert!(row["headline"].as_str().unwrap().contains(file), "{row}");
    Reads {
        waits,
        confirmed: row["disposition_kind"] == "Confirmed",
        fix: row["fix_specific"].as_str().unwrap().to_string(),
    }
}

/// Every surface of `package` lists `waiting` and `for_action`, every count is the length of those
/// lists and each problem keeps the fix written for it.
fn assert_surfaces(package: &ProductPackage, waiting: &[&str], for_action: &[&str], name: &str) {
    let (entries, report) = ungated_entries_of(package);
    let doc = inspection(&entries);
    let list = |files: &[&str]| files.iter().map(|f| f.to_string()).collect::<Vec<_>>();
    let want = Lists {
        waiting: list(waiting),
        for_action: list(for_action),
    };
    assert_eq!(in_the_pdf(&report), want, "{name}: the PDF");
    assert_eq!(in_the_workbook(package), want, "{name}: the workbook");
    assert_eq!(in_the_json(&doc), want, "{name}: the JSON");

    let problems = &report.counts.problems;
    assert_eq!(problems.total, 3, "{name}: no problem is lost");
    assert_eq!(problems.needs_decision, waiting.len(), "{name}");
    assert_eq!(problems.for_action, for_action.len(), "{name}");
    assert_eq!(
        report.executive_summary.held_for_review,
        waiting.len(),
        "{name}: the summary"
    );
    assert_eq!(
        doc["counts"],
        serde_json::to_value(&report.counts).unwrap(),
        "{name}: the JSON carries the counts of the PDF"
    );

    for file in waiting.iter().chain(for_action) {
        let workbook = workbook_reads(package, file);
        assert_eq!(workbook, json_reads(&doc, file), "{name}: {file}");
        assert_eq!(workbook.waits, waiting.contains(file), "{name}: {file}");
        assert_eq!(
            workbook.fix,
            format!("Check the caller in {file}."),
            "{name}: {file}"
        );
    }
}

/// The checks that refuse the package, by name. Empty when the gate releases it.
fn refused_by(package: ProductPackage) -> Vec<CheckId> {
    match release(package) {
        Ok(_) => Vec::new(),
        Err(ReleaseError::Blocked(failure)) => failure.report.blocking_checks(),
        Err(other) => panic!("{other:?}"),
    }
}

/// Without a hold the three problems are to act on, so what the next tests read comes from it.
#[tokio::test]
async fn without_a_hold_nothing_waits_for_a_decision() {
    let corpus = library().await;
    let package = package(&corpus, &[], &[]);
    assert_surfaces(&package, &[], &[HELD, OPEN[0], OPEN[1]], "no hold");
    assert_eq!(refused_by(package), vec![]);
}

#[tokio::test]
async fn a_held_row_waits_for_a_decision_on_every_surface_and_the_counts_agree() {
    let corpus = library().await;
    let package = package(&corpus, &[HELD], &[]);
    assert_surfaces(&package, &[HELD], &OPEN, "undecided");
    assert_eq!(refused_by(package), vec![CheckId::EvidenceUnverified]);
}

#[tokio::test]
async fn a_decision_since_the_hold_reads_confirmed_everywhere_and_the_package_is_released() {
    let corpus = library().await;
    let package = package(&corpus, &[HELD], &[(HELD, AFTER)]);
    assert_surfaces(&package, &[], &[HELD, OPEN[0], OPEN[1]], "decided");
    let (entries, _) = ungated_entries_of(&package);
    assert!(workbook_reads(&package, HELD).confirmed);
    assert!(json_reads(&inspection(&entries), HELD).confirmed);
    // The hold is the operator's: no file a client opens as text speaks of it.
    for (file, bytes) in &entries {
        let text = String::from_utf8_lossy(bytes);
        for word in ["regular file at the inspected commit", "evidence_", HELD_AT] {
            assert!(!text.contains(word), "{file} says {word:?}");
        }
    }
    for name in [v::ALL_PROBLEMS, v::ALL_SOURCE_ROWS] {
        let said = format!("{:?}", sheet(&package, name));
        assert!(!said.contains("inspected commit"), "{name}: {said}");
    }
    assert_eq!(refused_by(package), vec![]);
}

/// The surfaces print the reviewer's answer as it stands. Only the gate knows that it was given
/// without knowing of the hold, so the package never leaves.
#[tokio::test]
async fn a_decision_from_before_the_hold_never_ships() {
    let corpus = library().await;
    let package = package(&corpus, &[HELD], &[(HELD, BEFORE)]);
    assert_surfaces(&package, &[], &[HELD, OPEN[0], OPEN[1]], "decided before");
    assert_eq!(refused_by(package), vec![CheckId::EvidenceUnverified]);
}
