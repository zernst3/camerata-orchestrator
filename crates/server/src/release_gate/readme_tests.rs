//! The README of a CLIENT export says what each file is and how to import the tickets, and
//! nothing else. The operator's own (internal) README adds the provenance lines. The gate holds
//! both: an internal README equals the manifest, a client README carries none of it.

use std::collections::HashMap;

use super::tests::{client_options, rezip, scan_report};
use super::*;
use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, render_data_json, ReviewedReport};

/// A fixture scan that records the AI passes as having run, so the manifest holds model roles and
/// names that a README could leak.
fn scan_with_models() -> ScanReport {
    let mut report = scan_report();
    report.provenance.audit_model = Some("claude-sonnet-5".to_string());
    report.provenance.calibration_model = Some("claude-opus-5".to_string());
    report.provenance.clone_judge_model = Some("claude-haiku-5".to_string());
    report
}

fn package_for(internal: bool) -> ProductPackage {
    let sealed = scan_with_models().seal();
    let options = ReportOptions {
        model: Some(
            crate::ModelRecord::anthropic(crate::llm::ProjectBackend::Api)
                .with_client_engagement(true),
        ),
        internal,
        ..client_options()
    };
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in".to_vec()),
    )
    .expect("the package assembles")
}

/// What a client README must never name: how the inspection was run.
const OPERATOR_WORDS: [&str; 16] = [
    "Model (",
    "Model backend",
    "Model provider",
    "claude-",
    "sha256:",
    "Corpus version",
    "Corpus rules applied",
    "Engine version",
    "Scanned with",
    "Package built with",
    "commit",
    "Commit (",
    "Release checks",
    "Rules last reviewed",
    "Counted lines",
    "Client engagement",
];

#[test]
fn a_client_readme_names_no_model_role_hash_commit_or_release_check() {
    let package = package_for(false);
    // The manifest does hold them, so a README that stays silent is a choice and not a gap.
    let manifest = package.provenance.inspection_json();
    assert!(manifest["models"].as_array().is_some_and(|m| !m.is_empty()));
    assert!(manifest["release_checks"]
        .as_array()
        .is_some_and(|c| !c.is_empty()));
    for word in OPERATOR_WORDS {
        assert!(
            !package.readme.contains(word),
            "a client README must not name {word:?}:\n{}",
            package.readme
        );
    }
    assert!(!package.readme.contains("INTERNAL"), "{}", package.readme);
}

#[test]
fn a_client_readme_says_what_each_file_is_and_how_to_import_the_tickets() {
    let readme = package_for(false).readme;
    for expected in [
        "acme-inspection.pdf",
        "acme-inspection-findings.xlsx",
        "json/inspection.json",
        "json/decisions.json",
        "csv/tickets.csv",
        "manifest.json",
        "Jira",
        "Linear",
        "GitHub Issues",
        "Fix id",
    ] {
        assert!(readme.contains(expected), "missing {expected:?}:\n{readme}");
    }
    // Nothing follows the import steps but the end of the file.
    assert!(
        readme
            .trim_end()
            .ends_with(crate::tickets_paragraph_end().trim_end()),
        "{readme}"
    );
}

#[test]
fn an_internal_readme_carries_the_provenance_lines_and_the_disclaimer() {
    let readme = package_for(true).readme;
    for expected in [
        "Model backend: api\n",
        "Model (the inspection): claude-sonnet-5\n",
        "Package built with: Camerata ",
        "Scanned with: not recorded\n",
        "Release checks: ",
        "Repos inspected: ",
        "Prepared for: Example Client Ltd\n",
        "is not an assurance, warranty or guarantee",
    ] {
        assert!(readme.contains(expected), "missing {expected:?}:\n{readme}");
    }
}

#[test]
fn a_client_package_clears_the_gate_and_an_internal_one_clears_it_as_internal() {
    release(package_for(false)).expect("a client package with a plain README is released");
    release_internal(package_for(true)).expect("an internal package with the full README");
}

#[test]
fn the_gate_refuses_a_client_readme_that_carries_a_provenance_line() {
    let released = release(package_for(false)).expect("clean");
    let entries = read_zip_entries(&released.bytes).expect("zip");
    for line in [
        "Release checks: secrets, manifest (all passed)",
        "Model (the inspection): claude-sonnet-5",
        "Engine version: camerata 0.0.0",
        "Scanned with: Camerata 0.0.0, build 1a2b3c4d5e6f",
        "Scanned with and package built with: Camerata 0.0.0",
        "Package built with: Camerata 0.0.0",
        "Corpus version: sha256:abc",
        "Commit (acme/portal): abcdef1234567890",
        "Model backend: api",
    ] {
        let mut edited = entries.clone();
        let readme = edited.get_mut("README.txt").expect("README");
        readme.extend_from_slice(format!("\n{line}\n").as_bytes());
        let report = audit_zip(&rezip(&edited), None);
        assert!(
            report
                .checks
                .iter()
                .filter(|o| o.check == CheckId::Provenance)
                .flat_map(|o| o.problems.iter())
                .any(|p| p.file == "README.txt" && p.message.contains("client README")),
            "{line}: {:?}",
            report.problems().collect::<Vec<_>>()
        );
    }
}

#[test]
fn a_report_with_no_review_tree_adds_its_sentence_right_after_the_tickets_paragraph() {
    // The README of a report with no review tree (a run stored before the tree existed) says why
    // the tickets file holds its header alone, in a sentence put directly after the tickets
    // paragraph. The release gate's mutation run (#281 round 2) found nothing held the place:
    // inserting it before the paragraph's end (`at - len`) or past it (`at * len`) survived.
    // Sealing always builds a tree, so the fixture takes it away from the sealed report.
    let sealed = scan_report().seal().overlaid(|r| r.tree = None);
    let reviewed = ReviewedReport::unreviewed(&sealed, &HashMap::new());
    assert!(
        !crate::xlsx_export::no_tree_note(&reviewed).is_empty(),
        "the fixture must be a report with no review tree"
    );
    let options = client_options();
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let readme = assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in".to_vec()),
    )
    .expect("the package assembles")
    .readme;
    let end = crate::tickets_paragraph_end();
    let sentence = "  This report has no review tree, so the file has its header and no tickets;\n";
    assert!(
        readme.contains(&format!("{end}{sentence}")),
        "the no-tree sentence must follow {end:?} directly:\n{readme}"
    );
}

/// The README names the start date "Inspected on", the words the cover and the workbook use. An
/// older package said "Inspection started:" (#780) or "Generated:"; the parser still reads both, so
/// it keeps its value.
#[test]
fn the_readme_start_date_reads_under_its_new_and_its_old_label() {
    let new =
        parse_readme_provenance("Repos inspected: acme/web\nInspected on: 2026-12-04T23:59:30Z\n");
    assert_eq!(new.generated.as_deref(), Some("2026-12-04T23:59:30Z"));
    let old =
        parse_readme_provenance("Repos inspected: acme/web\nGenerated: 2026-12-04T23:59:30Z\n");
    assert_eq!(old.generated, new.generated);
    let started = parse_readme_provenance(
        "Repos inspected: acme/web\nInspection started: 2026-12-04T23:59:30Z\n",
    );
    assert_eq!(started.generated, new.generated);
}
