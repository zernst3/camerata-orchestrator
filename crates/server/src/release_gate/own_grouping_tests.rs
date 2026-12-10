//! #850: the release gate keeps its own copies of the definitions it checks, named the way the
//! producer names them (`review_tree/places.rs`, "Open and to do"). A gate that borrows the
//! producer's grouping cannot catch a grouping bug: the grid check groups the package's rows with
//! the gate's own code, and a grid built from a different grouping is refused. Synthetic rows only.

use std::collections::{BTreeMap, HashMap};

use super::consistency::pdf_count_reconciliation_problems;
use super::counts_tests::messages;
use super::tests::{client_options, production_call_sites, production_part, scan_report};
use super::*;
use crate::onboard::Finding;
use crate::report_export::{build_report_json, render_data_json, AuditReportJson};

const STAND_IN_PDF: &[u8] = b"%PDF-1.7 stand-in for the gate tests";

fn row(path: &str, line: usize, rule: &str, held: bool) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: format!("let v{line} = input;"),
        detail: format!("{rule} at line {line}"),
        needs_review: held,
        ..Finding::default()
    }
}

/// Two places of one file: line 5 holds one row for action, line 9 a held row and a row for
/// action, so line 5 is in the grid and line 9 needs a decision.
fn two_places() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let mut report = scan_report();
    report.findings = vec![
        row("src/a.rs", 5, "SYN-A-1", false),
        row("src/a.rs", 9, "SYN-B-1", true),
        row("src/a.rs", 9, "SYN-C-1", false),
    ];
    report.assign_site_keys();
    let sealed = report.seal();
    let options = client_options();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, STAND_IN_PDF.to_vec()),
    )
    .expect("the package assembles");
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, STAND_IN_PDF).expect("the zip");
    (
        read_zip_entries(&bytes).expect("the zip reads"),
        report_json,
    )
}

/// The (path, line) of each place in the grid.
fn grid_places(report: &AuditReportJson) -> Vec<(String, usize)> {
    report
        .priority_grid
        .rows
        .iter()
        .flat_map(|r| &r.cells)
        .flat_map(|c| &c.findings)
        .map(|t| (t.path.clone(), t.line))
        .collect()
}

#[test]
fn the_untouched_package_passes_the_grid_check() {
    let (entries, report) = two_places();
    assert_eq!(
        grid_places(&report),
        vec![("src/a.rs".to_string(), 5)],
        "anti-vacuity: line 5 is for action and line 9 needs a decision"
    );
    let problems = pdf_count_reconciliation_problems(&entries, &report);
    assert!(
        !problems
            .iter()
            .any(|p| p.location.starts_with("priority_grid")),
        "{}",
        messages(&problems)
    );
}

/// A producer whose grouping files the held row of line 9 under line 5 builds a grid that holds
/// line 9 instead of line 5. The counts by severity still add up (one place in the grid, one left
/// out, two in all), so only a gate that groups the package's rows itself sees it.
#[test]
fn a_planted_grouping_difference_between_producer_and_gate_is_caught() {
    let (entries, mut report) = two_places();
    let held = report
        .matrix
        .held
        .iter_mut()
        .find(|f| f.line == 9)
        .expect("anti-vacuity: the held row of line 9");
    held.line = 5;
    report.priority_grid =
        crate::report_export::build_priority_grid(&report.matrix, &report.counts);
    assert_eq!(
        grid_places(&report),
        vec![("src/a.rs".to_string(), 9)],
        "anti-vacuity: the planted grouping moves the grid to line 9"
    );
    let problems = pdf_count_reconciliation_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.file == "PDF data"
            && p.location == "priority_grid.high"
            && p.message.contains("src/a.rs")),
        "the gate must refuse a grid grouped differently from the package's rows:\n{}",
        messages(&problems)
    );
}

/// The gate's grid check never calls the producer's grouping: no production source of the gate
/// calls a function of `review_tree/places.rs` that groups rows or classes a place, nor the PDF
/// data's `problem_places`.
#[test]
fn the_gate_groups_with_its_own_code() {
    let mut borrowed = Vec::new();
    for producer in [
        "problem_places",
        "places_of",
        "group_by_place",
        "class_of_place",
        "class_of_fix",
    ] {
        borrowed.extend(
            production_call_sites(producer)
                .into_iter()
                .filter(|site| site.starts_with("server/src/release_gate")),
        );
    }
    assert!(
        borrowed.is_empty(),
        "the gate borrows the producer's grouping at {borrowed:?}"
    );
}

/// The gate's own copies say "to do" for a row whose change is still to make, as the producer
/// does; "open" is the head rule's word and never means work left.
#[test]
fn the_gates_copies_of_to_do_say_to_do() {
    for (file, source, retired, kept) in [
        (
            "counts_check.rs",
            production_part(include_str!("counts_check.rs")),
            ["held.open", "open: Option<usize>"].as_slice(),
            ["held.to_do", "to_do: Option<usize>"].as_slice(),
        ),
        (
            "tasks_check.rs",
            production_part(include_str!("tasks_check.rs")),
            ["is_open", "open_rows", "open_deps"].as_slice(),
            ["is_to_do", "to_do_rows", "to_do_deps"].as_slice(),
        ),
    ] {
        for name in retired {
            assert!(!source.contains(name), "{file} still says {name}");
        }
        for name in kept {
            assert!(source.contains(name), "{file} must say {name}");
        }
    }
}
