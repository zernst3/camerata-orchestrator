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
use crate::report_export::{finding_key, DispositionWire};
use crate::xlsx_export::vocabulary as v;

mod questions;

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

/// The release gate counts the package again from its files and finds what the package says.
fn agrees(entries: &Entries, json: &AuditReportJson) {
    let problems = counts_problems(entries, json);
    assert!(problems.is_empty(), "{}", messages(&problems));
}
