//! A new report version of a complete run (#646) tells the client exactly one thing: the date of
//! the report it replaces. The seal stays in the operator's files.

use std::collections::HashMap;

use super::tests::{empty_opts, finding, report_with};
use super::*;
use crate::run_store::engine_pin::{BuildId, ReportVersion, RerunRecord};

fn version() -> ReportVersion {
    ReportVersion {
        number: 2,
        replaces_seal: "ab".repeat(32),
        replaces_dated: "2026-11-03 14:20 UTC".to_string(),
    }
}

fn report(version: Option<ReportVersion>) -> crate::onboard::ScanReport {
    let mut report = report_with(
        vec![finding("SEC-NO-HARDCODED-SECRETS-1", "src/a.rs", 1, "high")],
        vec!["SEC-NO-HARDCODED-SECRETS-1"],
    );
    let mut rerun = RerunRecord::new(&BuildId::current(), &BuildId::current());
    rerun.version = version;
    report.ledger.record_rerun(rerun);
    report
}

#[test]
fn a_new_version_says_which_report_it_replaces_in_one_line_and_names_no_seal() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(Some(version())).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert_eq!(
        json.cover.replaces_note.as_deref(),
        Some("Replaces the report dated 2026-11-03 14:20 UTC.")
    );
    let text = serde_json::to_string(&json).unwrap();
    assert!(!text.contains(&version().replaces_seal), "no seal");
}

#[test]
fn any_other_report_has_no_replaces_line() {
    let json = build_report_json(
        &ReviewedReport::unreviewed(&report(None).seal(), &HashMap::new()),
        None,
        &empty_opts(),
    );
    assert!(json.cover.replaces_note.is_none());
    let text = serde_json::to_string(&json.cover).unwrap();
    assert!(
        !text.contains("replaces_note"),
        "the cover data is unchanged"
    );
}

#[test]
fn only_an_internal_manifest_and_readme_state_the_version_and_its_seal() {
    let mut provenance = crate::ManifestProvenance::default();
    assert!(provenance.inspection_json().get("report_version").is_none());
    assert!(!provenance.readme_lines().contains("Report version"));
    provenance.report_version = Some((2, version().replaces_seal));
    let manifest = provenance.inspection_json();
    assert_eq!(manifest["report_version"], 2);
    assert_eq!(manifest["replaces_report_seal"], version().replaces_seal);
    assert!(provenance.readme_lines().contains(&format!(
        "Report version: 2, replacing the version sealed {}\n",
        version().replaces_seal
    )));
}
