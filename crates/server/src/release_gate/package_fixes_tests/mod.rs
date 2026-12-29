//! What two independent reviewers of a client package found, each held by a test over a whole
//! package: the PDF's data, the workbook, the machine files, the tickets and the README.
//! How each point works is in `docs/design/2026-12-28_client-package-eight-fixes.md`.
//!
//! Synthetic rows only, in acme-* repositories.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::consistency::counts_problems;
use super::counts_tests::{messages, package_with_dispositions};
use super::tasks_tests::{column, inspection, sheet, tickets};
use super::tests::scan_report;
use super::*;
use crate::onboard::{Finding, ScanReport};
use crate::report_export::{build_report_json, finding_key, render_data_json, DispositionWire};
use crate::xlsx_export::vocabulary as v;

mod after_review;
mod client_word;
mod contradictions_said;
mod estimates;
mod first_page;
mod large;
mod moved_upgrades;
mod order;
mod pdf_pages;
mod questions;
mod random_packages;
mod texts;
mod waived_line;

type Entries = BTreeMap<String, Vec<u8>>;

fn row(rule: &str, path: &str, line: usize, severity: &str, words: &str) -> Finding {
    Finding {
        repo: "acme/shop".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("const x{line} = \"{path}\";"),
        detail: words.to_string(),
        ..Finding::default()
    }
}

fn report_of(rows: Vec<Finding>) -> ScanReport {
    let mut report = scan_report();
    report.repos = vec!["acme/shop".to_string()];
    report.findings = rows;
    report
}

fn wire(state: &str, reason: &str) -> DispositionWire {
    DispositionWire {
        state: state.to_string(),
        reason: reason.to_string(),
        ..DispositionWire::default()
    }
}

/// The decision `wire` on every row `which` picks.
fn decided(
    report: &ScanReport,
    which: impl Fn(&Finding) -> bool,
    wire: &DispositionWire,
) -> HashMap<String, DispositionWire> {
    let sealed = report.clone().seal();
    sealed
        .findings
        .iter()
        .filter(|f| which(f))
        .map(|f| (finding_key(f), wire.clone()))
        .collect()
}

/// The entries of the package as it is written, whether or not the gate lets it go.
fn written(
    report: ScanReport,
    dispositions: &HashMap<String, DispositionWire>,
) -> (Entries, AuditReportJson) {
    let p = package_with_dispositions(report, dispositions);
    let json = p.report_json.clone();
    let zip = zip_package(&p, &p.pdf).expect("zips");
    (read_zip_entries(&zip).expect("a zip"), json)
}

/// [`written`] with the rule library, whose texts the package then holds.
async fn written_with_the_library(
    report: ScanReport,
    dispositions: &HashMap<String, DispositionWire>,
) -> (Entries, AuditReportJson) {
    let (corpus, errors) =
        camerata_rules::load_corpus_lenient(&camerata_rules::corpus_path()).await;
    assert!(errors.is_empty(), "{errors:?}");
    let sealed = report.seal();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, dispositions);
    written_of(&reviewed, Some(&corpus))
}

/// The entries of the package of `reviewed`, whether or not the gate lets it go.
fn written_of(
    reviewed: &crate::report_export::ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> (Entries, AuditReportJson) {
    written_for(reviewed, corpus, &super::tests::client_options())
}

/// [`written_of`] with other names on the cover.
fn written_for(
    reviewed: &crate::report_export::ReviewedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    options: &crate::report_export::ReportOptions,
) -> (Entries, AuditReportJson) {
    let json = build_report_json(reviewed, corpus, options);
    let data = render_data_json(&json).expect("data.json renders");
    let pdf = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    let p = assemble_package(
        reviewed,
        corpus,
        options,
        "acme-inspection",
        (json, data, pdf),
    )
    .expect("the package assembles");
    let zip = zip_package(&p, &p.pdf).expect("zips");
    (
        read_zip_entries(&zip).expect("a zip"),
        p.report_json.clone(),
    )
}

/// The release gate counts the package again from its files and finds what the package says.
fn agrees(entries: &Entries, json: &AuditReportJson) {
    let problems = counts_problems(entries, json);
    assert!(problems.is_empty(), "{}", messages(&problems));
}
