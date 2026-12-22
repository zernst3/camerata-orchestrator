//! What a package says about dependencies is what the dependency audit and the reviewer said.

use std::collections::HashMap;

use super::archive::xlsx_sheet_grid;
use super::tests::{client_options, scan_report};
use super::*;
use crate::onboard::{CoverageNote, Finding, ScanReport};
use crate::report_export::{finding_key, DispositionWire, ReviewedReport};
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::{json_path, DS_DEPENDENCIES, DS_FALSE_POSITIVES};

const NO_ADVISORY: &str = "No known vulnerable dependencies were found.";

fn advisory(package: &str, id: &str, severity: &str) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: "package-lock.json".to_string(),
        rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
        severity: severity.to_string(),
        snippet: package.to_string(),
        detail: format!("{package}: a known weakness ({id})."),
        ..Finding::default()
    }
}

/// The gate's own report with a dependency audit that ran everywhere.
fn audited() -> ScanReport {
    let mut report = scan_report();
    report.provenance.osv_scanner_version = Some("1.9.0".to_string());
    report
}

fn package_ruling_out(report: ScanReport, out: &[&Finding]) -> ProductPackage {
    let sealed = report.seal();
    let rulings: HashMap<String, DispositionWire> = out
        .iter()
        .map(|f| {
            (
                finding_key(f),
                DispositionWire {
                    state: "FalsePositive".to_string(),
                    reason: "The package is not shipped.".to_string(),
                    ..DispositionWire::default()
                },
            )
        })
        .collect();
    let reviewed = ReviewedReport::unreviewed(&sealed, &rulings);
    let options = client_options();
    let json = crate::report_export::build_report_json(&reviewed, None, &options);
    let data = crate::report_export::render_data_json(&json).expect("data.json renders");
    let pdf = b"%PDF-1.7 stand-in for the gate tests".to_vec();
    assemble_package(&reviewed, None, &options, "acme-portal", (json, data, pdf))
        .expect("the package assembles")
}

fn rows_of(package: &ProductPackage, dataset: &str) -> Vec<serde_json::Value> {
    let bytes = &package
        .datasets
        .iter()
        .find(|(name, _)| *name == json_path(dataset))
        .expect("the dataset")
        .1;
    serde_json::from_slice(bytes).expect("it parses")
}

#[test]
fn a_ruled_out_advisory_is_on_ruled_out_and_the_package_releases() {
    for (all, out) in [(1, 1), (2, 1), (9, 2)] {
        let mut report = audited();
        let advisories: Vec<Finding> = (0..all)
            .map(|i| advisory(&format!("pkg-{i}@1.0.{i}"), &format!("GHSA-{i}"), "medium"))
            .collect();
        report.findings.extend(advisories.clone());
        let ruled: Vec<&Finding> = advisories.iter().take(out).collect();
        let package = package_ruling_out(report, &ruled);
        let open = all - out;
        assert_eq!(rows_of(&package, DS_DEPENDENCIES).len(), open);
        assert_eq!(rows_of(&package, DS_FALSE_POSITIVES).len(), out);
        assert_eq!(package.report_json.counts.rows.dependency, open);
        assert_eq!(package.report_json.dependency_snapshot.rows.len(), open);
        if let Err(e) = release(package) {
            panic!("{out} of {all} advisories ruled out must not block the export: {e}");
        }
    }
}

fn dependencies_sheet(package: &ProductPackage) -> String {
    xlsx_sheet_grid(&package.xlsx, v::DEPENDENCIES)
        .expect("the sheet reads")
        .concat()
        .join("\n")
}

#[test]
fn an_audit_that_did_not_run_never_reads_as_no_advisory_found() {
    let mut never_started = audited();
    never_started.provenance.osv_scanner_version = None;

    let mut failed = audited();
    failed.coverage_notes.push(CoverageNote {
        tool: "osv-scanner".to_string(),
        message: "osv-scanner could not run: the tool could not be downloaded".to_string(),
        repo: Some("acme/portal".to_string()),
        tool_failed: true,
    });

    let mut stamped_not_checked = audited();
    stamped_not_checked.provenance.vulnerability_data = Some(
        crate::vuln_intel::VulnDataStamp::all_not_checked("the dependency audit did not run"),
    );

    // Every false claim of every case at once, so a failure names each surface that lies.
    let mut lies: Vec<String> = Vec::new();
    for (case, report) in [
        ("never started", never_started),
        ("failed", failed),
        ("stamped not checked", stamped_not_checked),
    ] {
        let package = package_ruling_out(report, &[]);
        if package.report_json.dependency_snapshot.clean {
            lies.push(format!("{case}: the PDF's Dependencies"));
        }
        if package.report_json.whats_healthy.dependency_clean {
            lies.push(format!("{case}: the PDF's healthy list"));
        }
        let sheet = dependencies_sheet(&package);
        if sheet.contains(NO_ADVISORY) || !sheet.contains("not fully checked") {
            lies.push(format!("{case}: the Dependencies sheet"));
        }
    }
    assert!(lies.is_empty(), "says no advisory was found: {lies:#?}");
}

#[test]
fn an_audit_that_ran_and_found_nothing_says_so() {
    let package = package_ruling_out(audited(), &[]);
    assert!(package.report_json.dependency_snapshot.clean);
    assert!(dependencies_sheet(&package).contains(NO_ADVISORY));
}

#[test]
fn every_advisory_ruled_out_is_not_the_same_as_none_found() {
    let mut report = audited();
    let only = advisory("pkg@1.0.0", "GHSA-1", "medium");
    report.findings.push(only.clone());
    let package = package_ruling_out(report, &[&only]);
    let sheet = dependencies_sheet(&package);
    assert!(!sheet.contains(NO_ADVISORY), "{sheet}");
    assert!(sheet.contains("ruled out"), "{sheet}");
    assert!(!package.report_json.dependency_snapshot.clean);
}

/// The PDF template prints the sentence the report worked out: a sentence of its own said that no
/// fix was due first while a dependency fix was.
#[test]
fn the_template_has_no_sentence_of_its_own_for_an_empty_three_things_box() {
    let template = include_str!("../../templates/audit_report.typ");
    assert!(!template.contains("No fix is due first"));
    assert_eq!(
        template
            .matches("#d.three_things.total_hours_label")
            .count(),
        2
    );
}
