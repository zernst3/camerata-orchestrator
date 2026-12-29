//! The package a client gets from a report, for tests that read a sentence where it ends up: the
//! production assembly and the release gate around a stand-in PDF. Synthetic rows only.

use std::collections::{BTreeMap, HashMap};

use crate::onboard::{Finding, ScanReport};
use crate::report_export::{
    build_report_json, render_data_json, DispositionWire, ReportOptions, ReviewedReport,
};

/// What a client opens: the files of the released zip.
pub(crate) struct ClientPackage {
    pub(crate) files: BTreeMap<String, Vec<u8>>,
}

impl ClientPackage {
    /// The rows of a sheet of the workbook, the header first.
    pub(crate) fn sheet(&self, name: &str) -> Vec<Vec<String>> {
        let (_, book) = self
            .files
            .iter()
            .find(|(path, _)| path.ends_with(".xlsx"))
            .expect("the workbook");
        crate::release_gate::xlsx_sheet_grid(book, name).expect("the sheet")
    }

    /// The cells of one column of a sheet, by row.
    pub(crate) fn column(&self, sheet: &str, header: &str) -> Vec<String> {
        let grid = self.sheet(sheet);
        let at = grid[0]
            .iter()
            .position(|h| h == header)
            .unwrap_or_else(|| panic!("no {header:?} in {:?}", grid[0]));
        grid[1..]
            .iter()
            .map(|row| row.get(at).cloned().unwrap_or_default())
            .collect()
    }
}

/// The released client package of `report` with nothing decided.
pub(crate) fn released(
    report: ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
) -> ClientPackage {
    released_with(report, corpus, &HashMap::new())
}

/// The released client package of `report` with the reviewer's decisions.
pub(crate) fn released_with(
    report: ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
    decisions: &HashMap<String, DispositionWire>,
) -> ClientPackage {
    let (_, zip) = released_zip(report, corpus, decisions);
    ClientPackage {
        files: crate::release_gate::read_zip_entries(&zip.bytes).expect("the zip reads"),
    }
}

/// [`released_with`], as the reviewed report and the released zip itself.
pub(crate) fn released_zip(
    report: ScanReport,
    corpus: Option<&camerata_rules::RuleSet>,
    decisions: &HashMap<String, DispositionWire>,
) -> (ReviewedReport, crate::release_gate::ReleasedZip) {
    let sealed = report.seal();
    let reviewed = ReviewedReport::unreviewed(&sealed, decisions);
    let options = ReportOptions {
        client_name: "Example Client Ltd".to_string(),
        ..ReportOptions::default()
    };
    let json = build_report_json(&reviewed, corpus, &options);
    let data = render_data_json(&json).expect("the PDF's data renders");
    let pdf = b"%PDF-1.7 stand-in for these tests".to_vec();
    let package = crate::release_gate::assemble_package(
        &reviewed,
        corpus,
        &options,
        "acme-inspection",
        (json, data, pdf),
    )
    .expect("the package assembles");
    let zip = match crate::release_gate::release(package) {
        Ok(zip) => zip,
        Err(why) => panic!("the release gate refused the package: {why}"),
    };
    (reviewed, zip)
}

/// A finding of `rule` in `repo`.
pub(crate) fn finding(repo: &str, rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let value_{line} = read();"),
        detail: format!("The value of {rule} is not checked here."),
        ..Finding::default()
    }
}

/// A finished inspection of `repo` with `findings`, whose sites and groups are assigned as a run
/// assigns them.
pub(crate) fn inspected(repo: &str, findings: Vec<Finding>) -> ScanReport {
    let mut report = ScanReport::gated(&[repo.to_string()]);
    report.gated = false;
    report.files_scanned = 10;
    report.findings = findings;
    report.provenance.started_at = "2026-12-01T10:00:00Z".to_string();
    report.provenance.finished_at = "2026-12-01T10:05:00Z".to_string();
    report.assign_site_keys();
    report
}
