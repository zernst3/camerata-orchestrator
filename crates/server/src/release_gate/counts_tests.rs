//! The gate's check of every count (single counts, work order B). A real package is built through
//! `assemble_package` around a stand-in PDF, like the gate's other tests, so these run without
//! Typst. Synthetic rows only.
//!
//! `counts_problems` is built and tested here but NOT wired into the release path: the surfaces
//! still count on their own, so it refuses today's package (the last test records by how much).
//! Work order C makes the surfaces read the object and then wires the check in.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};

use super::consistency::counts_problems;
use super::counts_check::{counts_problems_with, CountsChecks};
use super::tests::{client_options, drop_sheet_rows_with_text, rewrite_xlsx_part, scan_report};
use super::*;
use crate::onboard::Finding;
use crate::report_export::{build_report_json, render_data_json};

const STEM: &str = "acme-inspection";

pub(super) fn package_for(report: crate::onboard::ScanReport) -> ProductPackage {
    package_with_dispositions(report, &HashMap::new())
}

/// A package whose reviewer dispositions are `dispositions` (keyed by finding key).
pub(super) fn package_with_dispositions(
    report: crate::onboard::ScanReport,
    dispositions: &HashMap<String, crate::report_export::DispositionWire>,
) -> ProductPackage {
    package_with_dispositions_via(report, dispositions, true)
}

/// As [`package_with_dispositions`]; `unfold = false` is the backstop path, a reviewed report the
/// overlay did not unfold (the carried places stay on the ruled-out row).
fn package_with_dispositions_via(
    report: crate::onboard::ScanReport,
    dispositions: &HashMap<String, crate::report_export::DispositionWire>,
    unfold: bool,
) -> ProductPackage {
    let sealed = report.seal();
    let options = client_options();
    let dispositions = &with_highs_decided(&sealed, dispositions);
    let reviewed = || {
        if unfold {
            crate::report_export::ReviewedReport::unreviewed(&sealed, dispositions)
        } else {
            crate::report_export::ReviewedReport::unreviewed_without_unfold(&sealed, dispositions)
        }
    };
    let json = build_report_json(&reviewed(), None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    assemble_package(
        &reviewed(),
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles")
}

/// `dispositions`, and a confirmation for every high row none of them decides. These tests are
/// about the counts and the Tasks, which name the tiers, so their rows are rated high on purpose;
/// the release gate refuses an undecided high (#1133), so a package that must clear it is one the
/// reviewer decided them in. A critical or unsure row is left as the test wrote it, and the gate's
/// own tests (`needs_decision_tests.rs`, `major_decision_tests.rs`) build their packages without
/// this.
fn with_highs_decided(
    sealed: &crate::onboard::SealedReport,
    dispositions: &HashMap<String, crate::report_export::DispositionWire>,
) -> HashMap<String, crate::report_export::DispositionWire> {
    let mut all = dispositions.clone();
    for f in &sealed.findings {
        // `why` reads the severity first, so an unsure high reads as High: it is left undecided
        // like every unsure row.
        let unsure = f.needs_review || f.confidence.as_deref() == Some("needs-review");
        if !unsure && crate::release_gate::needs_decision::why(f) == Some(needs_decision::Why::High)
        {
            all.entry(crate::report_export::finding_key(f))
                .or_insert_with(|| crate::report_export::DispositionWire {
                    state: "Confirmed".to_string(),
                    reason: "read it in person".to_string(),
                    ..crate::report_export::DispositionWire::default()
                });
        }
    }
    all
}

pub(super) fn entries_of(package: ProductPackage) -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let report_json = package.report_json.clone();
    let released = release(package).expect("a clean package clears the gate");
    (
        read_zip_entries(&released.bytes).expect("the zip reads"),
        report_json,
    )
}

/// A package whose surfaces all agree with the counts: today's one-row package.
fn consistent() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    entries_of(package_for(scan_report()))
}

pub(super) fn edit_json(
    entries: &mut BTreeMap<String, Vec<u8>>,
    name: &str,
    f: impl FnOnce(&mut Value),
) {
    let mut value: Value = serde_json::from_slice(&entries[name]).unwrap();
    f(&mut value);
    entries.insert(name.to_string(), serde_json::to_vec(&value).unwrap());
}

pub(super) fn messages(problems: &[super::report::Problem]) -> String {
    problems
        .iter()
        .map(|p| format!("{} | {} | {}", p.file, p.location, p.message))
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_package_whose_surfaces_agree_with_the_counts_passes() {
    let (entries, report) = consistent();
    assert_eq!(report.counts.problems.total, 1, "anti-vacuity");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_gate_refuses_a_count_sentence_that_differs_from_the_counts() {
    let (entries, mut report) = consistent();
    // One digit of the narrative changed: the files analyzed.
    report.executive_summary.narrative = report
        .executive_summary
        .narrative
        .replacen("10 files", "11 files", 1);
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "executive_summary.narrative"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_next_steps_sentence_that_states_other_counts() {
    let (entries, mut report) = consistent();
    report.methodology.next_steps =
        "Fix rate not yet established: 5 of 9 problems need a reviewer's decision.".to_string();
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "methodology.next_steps"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_an_override_with_a_number_that_is_no_count() {
    let (entries, mut report) = consistent();
    report.executive_summary.is_override = true;
    report.executive_summary.narrative =
        "Our review found 1 problem across 10 files and we expect 77 to follow.".to_string();
    let problems = counts_problems(&entries, &report);
    let stray: Vec<_> = problems
        .iter()
        .filter(|p| p.location == "executive_summary.narrative")
        .collect();
    assert_eq!(stray.len(), 1, "{}", messages(&problems));
    assert!(stray[0].message.contains("77"));
}

#[test]
fn an_override_that_states_only_counts_of_the_package_passes() {
    let (entries, mut report) = consistent();
    report.executive_summary.is_override = true;
    report.executive_summary.narrative = "We found 1 problem across 10 files.".to_string();
    // The reviewer's own summary says how serious it is; the limit of the inspection stays.
    report.executive_summary.opening =
        crate::report_export::opening::last_sentence(&report.counts).to_string();
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_gate_refuses_counts_in_findings_json_that_the_files_do_not_give() {
    let (mut entries, report) = consistent();
    edit_json(&mut entries, "json/inspection.json", |v| {
        v["counts"]["problems"]["total"] = json!(2);
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "counts.problems.total" && p.file == "json/inspection.json"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_row_dropped_from_the_dataset_the_counts_were_taken_from() {
    let (mut entries, report) = consistent();
    entries.insert("json/all-findings.json".to_string(), b"[]".to_vec());
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.location == "counts.rows.problem"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_pdf_data_object_that_is_not_findings_jsons() {
    let (entries, mut report) = consistent();
    report.counts.problems.later += 1;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "PDF data" && p.location == "counts.problems.later"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_cover_or_methodology_figure_that_is_not_a_count() {
    let (entries, mut report) = consistent();
    report.cover.stats.medium += 3;
    report
        .methodology
        .reconciliation
        .push_str(" Plus 441 more.");
    report.cover.strip = report.cover.strip.replacen("0 low", "3 low", 1);
    report.priority_grid.left_out = "Not in this grid: 3 high places.".to_string();
    let problems = counts_problems(&entries, &report);
    for location in [
        "cover.stats.medium",
        "cover.strip",
        "methodology.reconciliation",
        "priority_grid.left_out",
    ] {
        assert!(
            problems.iter().any(|p| p.location == location),
            "{location}: {}",
            messages(&problems)
        );
    }
}

#[test]
fn the_gate_refuses_a_ticket_file_with_a_ticket_missing() {
    let (mut entries, report) = consistent();
    let csv = String::from_utf8(entries["csv/tickets.csv"].clone()).unwrap();
    let header = csv.lines().next().unwrap().to_string();
    assert!(
        csv.lines().count() > 1,
        "anti-vacuity: the file has a ticket"
    );
    entries.insert(
        "csv/tickets.csv".to_string(),
        format!("{header}\n").into_bytes(),
    );
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.file == "csv/tickets.csv"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_row_the_identities_cannot_place() {
    let (mut entries, report) = consistent();
    // A row of a kind nobody counts: source rows no longer add up.
    edit_json(&mut entries, "json/all-findings.json", |v| {
        let mut odd = v[0].clone();
        odd["kind"] = json!("mystery");
        v.as_array_mut().unwrap().push(odd);
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.location == "identities"),
        "{}",
        messages(&problems)
    );
}

// ── Checks that belong to work order D (the flag is off today) ─────────────────────────────

/// Two rows at one place, as the dataset holds them.
fn two_rows_at_one_place(carried_by: &str) -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let (mut entries, report) = consistent();
    edit_json(&mut entries, "json/all-findings.json", |v| {
        let mut head = v[0].clone();
        head["facts"] = Value::Null;
        head["site_id"] = json!("head-1");
        head["carried_by"] = json!("");
        let mut second = head.clone();
        second["site_id"] = json!("second-1");
        second["carried_by"] = json!(carried_by);
        *v = json!([head, second]);
    });
    (entries, report)
}

#[test]
fn work_order_d_check_7_is_off_until_d_switches_it_on() {
    let (entries, report) = two_rows_at_one_place("");
    let problems = counts_problems_with(&entries, &report, CountsChecks::default());
    assert!(
        !problems.iter().any(|p| p.location.starts_with("place ")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn work_order_d_check_7_a_folded_row_must_name_its_head() {
    let on = CountsChecks {
        folded_rows_name_their_head: true,
    };
    let (entries, report) = two_rows_at_one_place("");
    let problems = counts_problems_with(&entries, &report, on);
    assert!(
        problems.iter().any(|p| p.location.starts_with("place ")),
        "{}",
        messages(&problems)
    );
    let (entries, report) = two_rows_at_one_place("head-1");
    let problems = counts_problems_with(&entries, &report, on);
    assert!(
        !problems.iter().any(|p| p.location.starts_with("place ")),
        "{}",
        messages(&problems)
    );
}

// ── Today's package ──────────────────────────────────────────────────────────────────────

/// Rows of every unit at once, so the surfaces that count on their own disagree: two rows at one
/// place (one held), a dependency advisory, a convention row and a row for a rule that could not
/// be completed.
fn mixed_report() -> crate::onboard::ScanReport {
    use camerata_api_types::audit::{
        ConventionObservedKind, FindingKind, NotAssessedKind, NotAssessedReason,
    };
    let row = |rule: &str, path: &str, line: usize, severity: &str| Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let x{line} = 1;"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    };
    let mut held = row("SYN-B-1", "src/a.rs", 5, "medium");
    held.needs_review = true;
    let mut convention = row("SYN-C-1", "src/c.rs", 1, "info");
    convention.kind = Some(FindingKind::ConventionObserved(ConventionObservedKind {
        convention_option_id: "x".to_string(),
        convention_label: "A convention".to_string(),
        standard_source: None,
        differs_from_default: None,
        other_places: 0,
        open_places: 0,
        checked_places: None,
    }));
    let mut unchecked = row("SYN-D-1", "src/u.rs", 0, "info");
    unchecked.kind = Some(FindingKind::NotAssessed(NotAssessedKind {
        reason: NotAssessedReason::NoFilesMatched,
        reason_detail: "none".to_string(),
    }));
    let mut report = scan_report();
    report.findings = vec![
        row("SYN-A-1", "src/a.rs", 5, "medium"),
        held,
        row("SYN-A-1", "src/b.rs", 9, "high"),
        row(crate::dep_audit::DEP_AUDIT_RULE_ID, "Cargo.lock", 0, "high"),
        convention,
        unchecked,
    ];
    report
}

#[test]
fn a_package_built_by_todays_code_passes_the_counts_check() {
    // Work order B recorded the to-do list of the surfaces that counted on their own; work order C
    // made them read the object, so the list is empty.
    let sealed = mixed_report().seal();
    let options = client_options();
    let json = build_report_json(
        &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &options,
    );
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new()),
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    let entries = read_zip_entries(&bytes).unwrap();

    // Anti-vacuity: the object itself is right (two places, three problem rows, one held).
    let c = &report_json.counts;
    assert_eq!(
        (c.problems.total, c.rows.problem, c.problems.needs_decision),
        (2, 3, 1)
    );
    assert_eq!(c.identity_failures(), Vec::<&str>::new());

    let problems = counts_problems(&entries, &report_json);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

// ── Round 1 fixes ─────────────────────────────────────────────────────────────────────────

pub(super) fn xlsx_name() -> String {
    format!("{STEM}-findings.xlsx")
}

/// The (file, location) of every problem.
fn located(problems: &[super::report::Problem]) -> std::collections::BTreeSet<(String, String)> {
    problems
        .iter()
        .map(|p| (p.file.clone(), p.location.clone()))
        .collect()
}

/// The mixed report's package as the zip holds it (the counts check is not on the release path,
/// so this is not run through `release`), with the PDF data it was built from.
fn mixed_entries() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let sealed = mixed_report().seal();
    let options = client_options();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (read_zip_entries(&bytes).unwrap(), report_json)
}

/// The problems a tampered package has that the untouched one does not.
fn new_problems(
    entries: &BTreeMap<String, Vec<u8>>,
    report: &AuditReportJson,
    baseline: &std::collections::BTreeSet<(String, String)>,
) -> std::collections::BTreeSet<(String, String)> {
    located(&counts_problems(entries, report))
        .difference(baseline)
        .cloned()
        .collect()
}

fn has(set: &std::collections::BTreeSet<(String, String)>, file: &str, location: &str) -> bool {
    set.iter().any(|(f, l)| f == file && l == location)
}

// Defect 1: an open place carried by a ruled-out row.

fn ruled_out_host_carrying_another_rules_place() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let mut report = scan_report();
    report.findings[0].also_matches = vec!["SYN-B-1".to_string()];
    let sealed = report.clone().seal();
    let mut dispositions = HashMap::new();
    dispositions.insert(
        crate::report_export::finding_key(&sealed.findings[0]),
        crate::report_export::DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "the value is a constant".to_string(),
            ..Default::default()
        },
    );
    let package = package_with_dispositions_via(report, &dispositions, false);
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (read_zip_entries(&bytes).unwrap(), report_json)
}

#[test]
fn the_gate_recount_counts_a_place_a_ruled_out_row_carries_as_a_problem_to_decide() {
    let (entries, report) = ruled_out_host_carrying_another_rules_place();
    // Anti-vacuity: the object counts the place, and json/inspection.json lists it.
    assert_eq!(report.counts.problems.total, 1);
    assert_eq!(report.counts.problems.needs_decision, 1);
    let findings: Value = serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    assert_eq!(findings["findings"].as_array().unwrap().len(), 0);
    assert_eq!(
        findings["open_beside_ruled_out"].as_array().unwrap().len(),
        1
    );
    let at_counts = |problems: &[super::report::Problem]| {
        problems
            .iter()
            .filter(|p| p.location.starts_with("counts."))
            .map(|p| format!("{} {}", p.file, p.location))
            .collect::<Vec<_>>()
    };
    // The recount agrees with the object (the surfaces that do not show the place yet are the
    // other locations, work order C's).
    let honest = counts_problems(&entries, &report);
    assert!(at_counts(&honest).is_empty(), "{}", messages(&honest));
    // Remove the key: the recount sees no problem and the object says one.
    let mut tampered = entries;
    edit_json(&mut tampered, "json/inspection.json", |v| {
        v.as_object_mut().unwrap().remove("open_beside_ruled_out");
    });
    let problems = counts_problems(&tampered, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "json/inspection.json" && p.location == "counts.problems.total"),
        "{}",
        messages(&problems)
    );
}

// Defect 2: the gate cannot recount.

#[test]
fn the_gate_refuses_a_findings_json_with_no_fixes_array() {
    let (mut entries, report) = consistent();
    edit_json(&mut entries, "json/inspection.json", |v| {
        v.as_object_mut().unwrap().remove("fixes");
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "json/inspection.json" && p.message.contains("fixes array")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_dataset_that_is_not_a_json_array() {
    let (mut entries, report) = consistent();
    entries.insert("json/dependencies.json".to_string(), b"{}".to_vec());
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "json/dependencies.json" && p.message.contains("not a JSON array")),
        "{}",
        messages(&problems)
    );
}

/// The files mark a row unsure that nobody decided: the claim that every unsure row is decided does
/// not stand, whatever else the row says of itself. This is the recount's answer alone: the check
/// compares numbers and no yes or no, and such a row is refused by [`super::needs_decision`].
#[test]
fn the_recount_holds_the_claim_that_every_unsure_row_is_decided_against_the_rows() {
    let (mut entries, report) =
        package_of_rows(vec![plain_row("SYN-A-1", "src/a.rs", 5, "medium")], &[]);
    let claim = |entries: &BTreeMap<String, Vec<u8>>| {
        let counted = super::counts_check::recount(entries, &report);
        counted
            .expect("it counts")
            .review
            .every_major_and_unsure_decided
    };
    assert!(report.counts.review.every_major_and_unsure_decided);
    assert!(claim(&entries), "no row is unsure");
    edit_json(&mut entries, "json/all-findings.json", |rows| {
        assert_eq!(rows[0]["needs_review"], json!(false), "{rows}");
        rows[0]["needs_review"] = json!(true);
    });
    assert!(!claim(&entries));
}

/// `json/inspection.json` holds only `null`, or another value that is no document: the whole gate
/// answers, and says so in plain words.
#[test]
fn the_gate_refuses_an_inspection_file_that_holds_nothing() {
    for (held, said) in [
        ("null", "it holds nothing (`null`)"),
        ("[]", "it has no fixes array"),
        ("7", "it has no fixes array"),
    ] {
        let mut package = package_for(scan_report());
        package.findings_json = held.as_bytes().to_vec();
        let Err(ReleaseError::Blocked(refused)) = release(package) else {
            panic!("{held}: the package must be refused");
        };
        let counts = refused
            .report
            .checks
            .iter()
            .find(|o| o.check == CheckId::Counts);
        let problems = &counts.expect("the check ran").problems;
        let is_said = |p: &&Problem| p.file == INSPECTION_JSON && p.message.contains(said);
        assert_eq!(
            problems.iter().filter(is_said).count(),
            1,
            "{held}: {problems:?}"
        );
    }
}

#[test]
fn the_gate_refuses_a_missing_dataset() {
    let (mut entries, report) = consistent();
    entries.remove("json/false-positives.json");
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "json/false-positives.json" && p.message.contains("missing")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_workbook_with_a_sheet_renamed() {
    let (mut entries, report) = consistent();
    let name = xlsx_name();
    entries.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/workbook.xml", |xml| {
            assert!(xml.contains("name=\"Fix plan\""), "anti-vacuity");
            xml.replace("name=\"Fix plan\"", "name=\"Fix planned\"")
        }),
    );
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == name && p.location == "sheet \"Fix plan\" rows"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_start_here_sheet_with_a_sheet_row_removed() {
    let (mut entries, report) = consistent();
    let name = xlsx_name();
    entries.insert(
        name.clone(),
        drop_sheet_rows_with_text(&entries[&name], "Fix plan"),
    );
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.file == name
            && p.location == "sheet \"Start here\" row count, sheet Fix plan"
            && p.message.contains("no row count")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_package_with_no_workbook_or_no_ticket_file() {
    let (mut entries, report) = consistent();
    entries.remove(&xlsx_name());
    entries.remove("csv/tickets.csv");
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.file == xlsx_name()),
        "{}",
        messages(&problems)
    );
    assert!(
        problems.iter().any(|p| p.file == "csv/tickets.csv"),
        "{}",
        messages(&problems)
    );
}

// Defect 3: one tamper test for each surface check 3 compares.

/// Set the number in the third column of the Start here row for `sheet`.
fn set_start_here_count(xlsx: &[u8], sheet: &str, to: usize) -> Vec<u8> {
    let grid = super::archive::xlsx_sheet_grid(xlsx, "Start here").unwrap();
    let row = grid
        .iter()
        .position(|r| r.first().is_some_and(|c| c == sheet))
        .unwrap_or_else(|| panic!("Start here has no row for {sheet}"))
        + 1;
    let cell = format!("r=\"C{row}\"");
    rewrite_xlsx_part(xlsx, "xl/worksheets/sheet1.xml", |xml| {
        let at = xml.find(&cell).expect("the count cell");
        let v0 = xml[at..].find("<v>").expect("a value") + at + 3;
        let v1 = xml[v0..].find("</v>").expect("a closed value") + v0;
        format!("{}{to}{}", &xml[..v0], &xml[v1..])
    })
}

#[test]
fn the_gate_refuses_a_row_removed_from_all_problems() {
    let (entries, report) = mixed_entries();
    let baseline = located(&counts_problems(&entries, &report));
    let mut tampered = entries;
    let name = xlsx_name();
    tampered.insert(
        name.clone(),
        drop_sheet_rows_with_text(&tampered[&name], "src/b.rs"),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(has(&new, &name, "sheet \"All problems\" rows"), "{new:?}");
}

#[test]
fn the_gate_refuses_a_row_removed_from_needs_a_decision() {
    let (entries, report) = mixed_entries();
    let baseline = located(&counts_problems(&entries, &report));
    let mut tampered = entries;
    let name = xlsx_name();
    tampered.insert(
        name.clone(),
        drop_sheet_rows_with_text(&tampered[&name], "src/a.rs"),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(
        has(&new, &name, "sheet \"Needs a decision\" rows"),
        "{new:?}"
    );
}

#[test]
fn the_gate_refuses_a_start_here_count_that_was_changed() {
    let (entries, report) = mixed_entries();
    let baseline = located(&counts_problems(&entries, &report));
    let mut tampered = entries;
    let name = xlsx_name();
    tampered.insert(
        name.clone(),
        set_start_here_count(&tampered[&name], "Needs a decision", 99),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(
        has(
            &new,
            &name,
            "sheet \"Start here\" row count, sheet Needs a decision"
        ),
        "{new:?}"
    );
}

#[test]
fn the_gate_refuses_a_grid_cell_that_was_emptied() {
    let (entries, mut report) = mixed_entries();
    let baseline = located(&counts_problems(&entries, &report));
    let cell = report
        .priority_grid
        .rows
        .iter_mut()
        .flat_map(|r| r.cells.iter_mut())
        .find(|c| !c.findings.is_empty())
        .expect("anti-vacuity: the grid holds a problem");
    cell.findings.clear();
    let new = new_problems(&entries, &report, &baseline);
    assert!(has(&new, "PDF data", "priority_grid"), "{new:?}");
}

#[test]
fn the_sheet_row_count_finds_its_header_by_name_on_every_sheet() {
    let (entries, report) = mixed_entries();
    let xlsx = &entries[&xlsx_name()];
    let want = &report.counts;
    for (sheet, rows) in [
        ("All problems", want.problems.total),
        ("Needs a decision", want.problems.needs_decision),
        ("Fix plan", want.fixes.to_do),
        ("Dependencies", want.rows.dependency),
        ("Your conventions", want.rows.convention),
    ] {
        assert_eq!(
            super::counts_check::sheet_rows(xlsx, sheet),
            Ok(rows),
            "{sheet}"
        );
    }
    assert!(
        want.problems.needs_decision > 0 && want.fixes.to_do > 0,
        "anti-vacuity"
    );
}

// The identities are the gate's own arithmetic, on the object too.

#[test]
fn the_gate_refuses_an_object_that_breaks_an_identity() {
    let (mut entries, report) = consistent();
    edit_json(&mut entries, "json/inspection.json", |v| {
        v["counts"]["problems"]["accepted"] = json!(1);
    });
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.file == "json/inspection.json" && p.location == "identities"),
        "{}",
        messages(&problems)
    );
}

// The next steps must state the sentence.

#[test]
fn the_gate_refuses_next_steps_that_do_not_state_the_decision_sentence() {
    let (entries, mut report) = consistent();
    report.methodology.next_steps = "Fix the first group, then the next.".to_string();
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "methodology.next_steps"),
        "{}",
        messages(&problems)
    );
}

// Whole-file places per rule.

#[test]
fn the_gate_recount_counts_whole_file_problems_of_three_rules_as_three_places() {
    let mut report = scan_report();
    let mut rows = Vec::new();
    for rule in ["SYN-A-1", "SYN-B-1", "SYN-C-1"] {
        let mut f = report.findings[0].clone();
        f.path = "src/whole.rs".to_string();
        f.line = 0;
        f.rule_id = rule.to_string();
        rows.push(f);
    }
    report.findings = rows;
    let (entries, report_json) = entries_of(package_for(report));
    assert_eq!(report_json.counts.problems.total, 3, "the object");
    let honest = counts_problems(&entries, &report_json);
    assert!(
        !honest.iter().any(|p| p.location.starts_with("counts.")),
        "the recount agrees: {}",
        messages(&honest)
    );
}

// ── Needs a decision is one number on every surface ──────────────────────────────────────

/// Three places: one with a row to act on and a held row of lower severity (the head row is the
/// one to act on), one to act on, one held.
fn decision_report() -> crate::onboard::ScanReport {
    let row = |rule: &str, path: &str, line: usize, severity: &str| Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let x{line} = 1;"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    };
    let mut held_beside = row("SYN-B-1", "src/a.rs", 5, "medium");
    held_beside.needs_review = true;
    let mut held_alone = row("SYN-A-1", "src/c.rs", 3, "medium");
    held_alone.needs_review = true;
    let mut report = scan_report();
    report.findings = vec![
        row("SYN-A-1", "src/a.rs", 5, "high"),
        held_beside,
        row("SYN-A-1", "src/b.rs", 9, "high"),
        held_alone,
    ];
    report
}

/// The integer written just before `marker` in `text`.
fn integer_before(text: &str, marker: &str) -> Option<usize> {
    let at = text.find(marker)?;
    text[..at]
        .trim_end()
        .rsplit(' ')
        .next()?
        .replace(',', "")
        .parse()
        .ok()
}

#[test]
fn needs_a_decision_is_one_number_on_every_surface() {
    let sealed = decision_report().seal();
    let options = client_options();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let report = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    let entries = read_zip_entries(&bytes).unwrap();

    // The object: any held row makes the place need a decision.
    let n = report.counts.problems.needs_decision;
    assert_eq!((n, report.counts.problems.total), (2, 3), "anti-vacuity");

    // The narrative.
    let narrative = &report.executive_summary.narrative;
    assert_eq!(
        integer_before(narrative, " need a"),
        Some(n),
        "narrative: {narrative:?}"
    );
    // The next steps sentence.
    let sentence = format!("{n} of 3 problems need a reviewer's decision");
    assert!(
        report.methodology.next_steps.contains(&sentence),
        "next steps: {:?}",
        report.methodology.next_steps
    );
    // The grid's count of problems it leaves out for a decision.
    assert_eq!(report.priority_grid.held_count, n, "the grid");
    // The sheet, the Start here count and json/inspection.json.
    let xlsx = &entries[&xlsx_name()];
    assert_eq!(
        super::counts_check::sheet_rows(xlsx, "Needs a decision"),
        Ok(n),
        "the Needs a decision sheet"
    );
    let start = super::archive::xlsx_sheet_grid(xlsx, "Start here").unwrap();
    let said = start
        .iter()
        .find(|r| r.first().is_some_and(|c| c == "Needs a decision"))
        .and_then(|r| r.get(2))
        .and_then(|c| c.parse::<f64>().ok())
        .map(|x| x as usize);
    assert_eq!(said, Some(n), "Start here");
    let findings: Value = serde_json::from_slice(&entries["json/inspection.json"]).unwrap();
    assert_eq!(
        findings["counts"]["problems"]["needs_decision"],
        json!(n),
        "json/inspection.json counts"
    );
    // The summary's sentence states the same number.
    let summary = findings["summary"]["narrative"]
        .as_str()
        .unwrap_or_default();
    assert_eq!(
        integer_before(summary, " need a"),
        Some(n),
        "json/inspection.json summary: {summary:?}"
    );
    // And the gate agrees with all of them.
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

// ── Work order C: the gate is on the release path, and it holds the rest of the surfaces ──

#[test]
fn a_package_whose_printed_numbers_differ_from_its_files_is_refused_on_the_release_path() {
    let mut package = package_for(scan_report());
    // One digit of the narrative changed after the package was built.
    package.report_json.executive_summary.narrative = package
        .report_json
        .executive_summary
        .narrative
        .replacen("10 files", "11 files", 1);
    match release(package) {
        Err(ReleaseError::Blocked(failure)) => {
            let counts = failure
                .report
                .checks
                .iter()
                .find(|c| c.check == CheckId::Counts)
                .expect("the counts check ran");
            assert!(
                counts
                    .problems
                    .iter()
                    .any(|p| p.location == "executive_summary.narrative"),
                "{:?}",
                counts.problems
            );
        }
        other => panic!("a package whose numbers differ must be refused: {other:?}"),
    }
}

/// Set the number in `column` of the Start here row whose first cell is `label`.
fn set_start_here_cell(xlsx: &[u8], label: &str, column: char, to: usize) -> Vec<u8> {
    let grid = super::archive::xlsx_sheet_grid(xlsx, "Start here").unwrap();
    let row = grid
        .iter()
        .position(|r| r.first().is_some_and(|c| c == label))
        .unwrap_or_else(|| panic!("Start here has no row for {label}"))
        + 1;
    let cell = format!("r=\"{column}{row}\"");
    rewrite_xlsx_part(xlsx, "xl/worksheets/sheet1.xml", |xml| {
        let at = xml.find(&cell).expect("the cell");
        let v0 = xml[at..].find("<v>").expect("a value") + at + 3;
        let v1 = xml[v0..].find("</v>").expect("a closed value") + v0;
        format!("{}{to}{}", &xml[..v0], &xml[v1..])
    })
}

#[test]
fn the_gate_refuses_a_scorecard_total_that_was_changed() {
    let (entries, report) = mixed_entries();
    let baseline = located(&counts_problems(&entries, &report));
    let mut tampered = entries;
    let name = xlsx_name();
    tampered.insert(
        name.clone(),
        set_start_here_cell(&tampered[&name], "Total", 'F', 99),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(
        has(&new, &name, "sheet \"Start here\" scorecard Total"),
        "{new:?}"
    );
}

#[test]
fn the_gate_refuses_a_not_checked_sheet_that_lost_the_row_of_a_rule_that_could_not_be_completed() {
    let (entries, report) = mixed_entries();
    assert_eq!(report.counts.rows.not_checked, 1, "anti-vacuity");
    let baseline = located(&counts_problems(&entries, &report));
    let mut tampered = entries;
    let name = xlsx_name();
    tampered.insert(
        name.clone(),
        drop_sheet_rows_with_text(&tampered[&name], "SYN-D-1"),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(has(&new, &name, "sheet \"Not checked\" rows"), "{new:?}");
}

#[test]
fn the_gate_refuses_a_grid_note_that_states_other_counts() {
    let (entries, mut report) = mixed_entries();
    let baseline = located(&counts_problems(&entries, &report));
    report.priority_grid.accepted_line = "5 problems are accepted risk.".to_string();
    report.priority_grid.held_count += 4;
    let new = new_problems(&entries, &report, &baseline);
    assert!(
        has(&new, "PDF data", "priority_grid.accepted_line"),
        "{new:?}"
    );
    assert!(has(&new, "PDF data", "priority_grid.held_count"), "{new:?}");
}

/// Test 9 (single counts): a row a baseline record closed, with no reviewer's decision.
fn with_a_baseline_row(disposition_kind: &str) -> Vec<super::report::Problem> {
    let (mut entries, report) = consistent();
    edit_json(&mut entries, "json/all-findings.json", |v| {
        v[0]["status"] = json!("carried-baseline");
        v[0]["disposition_kind"] = json!(disposition_kind);
    });
    counts_problems(&entries, &report)
}

#[test]
fn an_accepted_baseline_row_without_a_decision_blocks_release() {
    let problems = with_a_baseline_row("BaselineAccepted");
    assert!(
        problems.iter().any(|p| p
            .message
            .contains("no reviewer has decided it this session")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn a_baseline_row_a_reviewer_decided_does_not_block_release() {
    let problems = with_a_baseline_row("Confirmed");
    assert!(
        !problems.iter().any(|p| p
            .message
            .contains("no reviewer has decided it this session")),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_findings_json_summary_that_contradicts_the_counts() {
    let (mut entries, report) = consistent();
    edit_json(&mut entries, "json/inspection.json", |v| {
        v["summary"]["held_for_review"] = json!(99);
        v["summary"]["curated_total"] = json!(1);
    });
    let problems = counts_problems(&entries, &report);
    let text = messages(&problems);
    assert!(text.contains("summary.held_for_review"), "{text}");
    assert!(text.contains("summary.curated_total"), "{text}");
}

// ── Follow ups to work order C ────────────────────────────────────────────────────────────

fn row_of(
    rule: &str,
    path: &str,
    line: usize,
    kind: camerata_api_types::audit::FindingKind,
) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "medium".to_string(),
        snippet: format!("snippet {line}"),
        detail: format!("detail {line}"),
        kind: Some(kind),
        ..Finding::default()
    }
}

fn departure() -> camerata_api_types::audit::FindingKind {
    camerata_api_types::audit::FindingKind::Deviation(camerata_api_types::audit::DeviationKind {
        deviating_sites: 1,
        assessed_sites: Some(4),
        convention_option_id: None,
        convention_label: "the usual way".to_string(),
        standard_source: None,
        differs_from_default: None,
        following_sites: None,
    })
}

fn convention() -> camerata_api_types::audit::FindingKind {
    camerata_api_types::audit::FindingKind::ConventionObserved(
        camerata_api_types::audit::ConventionObservedKind {
            convention_option_id: "x".to_string(),
            convention_label: "the usual way".to_string(),
            standard_source: None,
            differs_from_default: None,
            other_places: 0,
            open_places: 0,
            checked_places: None,
        },
    )
}

fn fix_plan_rows(bytes: &[u8]) -> usize {
    let entries = read_zip_entries(bytes).expect("zip");
    let xlsx = entries
        .iter()
        .find(|(n, _)| n.ends_with("-findings.xlsx"))
        .expect("workbook")
        .1;
    let grid = super::archive::xlsx_sheet_grid(xlsx, crate::xlsx_export::vocabulary::FIX_PLAN)
        .expect("fix plan sheet");
    let col = grid[0]
        .iter()
        .position(|h| h == "Fix id")
        .expect("a Fix id column");
    // A row that stands for a Fix names it; the empty sheet holds one line saying so.
    grid.iter()
        .skip(1)
        .filter(|r| r.get(col).is_some_and(|c| !c.is_empty()))
        .count()
}

#[test]
fn an_accepted_departure_beside_a_convention_row_releases_and_the_fix_plan_has_no_row_for_it() {
    let mut report = scan_report();
    report.findings = vec![
        row_of("SEC-NO-RAW-SQL-CONCAT-1", "src/db.rs", 12, departure()),
        row_of("SEC-NO-RAW-SQL-CONCAT-1", "src/db.rs", 40, convention()),
    ];
    let sealed = report.clone().seal();
    let mut dispositions = HashMap::new();
    dispositions.insert(
        crate::report_export::finding_key(&sealed.findings[0]),
        crate::report_export::DispositionWire {
            state: "Ignored".to_string(),
            confirmed_by_client: true,
            reason: "we accept this one".to_string(),
            ..Default::default()
        },
    );
    let package = package_with_dispositions(report, &dispositions);
    assert_eq!(
        package.report_json.counts.problems.accepted, 1,
        "anti-vacuity"
    );
    let released = release(package).expect("the package releases");
    assert_eq!(fix_plan_rows(&released.bytes), 0);
}

#[test]
fn a_reviewed_package_with_accepted_ruled_out_and_confirmed_rows_clears_the_counts_check() {
    let mut report = scan_report();
    report.findings = vec![
        row_of(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "src/a.rs",
            1,
            camerata_api_types::audit::FindingKind::Defect,
        ),
        row_of(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "src/b.rs",
            2,
            camerata_api_types::audit::FindingKind::Defect,
        ),
        row_of(
            "SEC-NO-RAW-SQL-CONCAT-1",
            "src/c.rs",
            3,
            camerata_api_types::audit::FindingKind::Defect,
        ),
    ];
    let sealed = report.clone().seal();
    let mut dispositions = HashMap::new();
    for (i, (state, reason)) in [
        ("Ignored", "accepted"),
        ("FalsePositive", "a constant"),
        ("Confirmed", ""),
    ]
    .into_iter()
    .enumerate()
    {
        dispositions.insert(
            crate::report_export::finding_key(&sealed.findings[i]),
            crate::report_export::DispositionWire {
                state: state.to_string(),
                confirmed_by_client: state == "Ignored",
                reason: reason.to_string(),
                ..Default::default()
            },
        );
    }
    let package = package_with_dispositions(report, &dispositions);
    let report_json = package.report_json.clone();
    assert_eq!(report_json.counts.rows.ruled_out, 1, "anti-vacuity");
    assert_eq!(report_json.counts.problems.accepted, 1, "anti-vacuity");
    release(package).expect("a reviewed package clears the gate with the counts check on");
}

#[test]
fn the_gate_refuses_an_and_n_more_line_that_disagrees_with_the_counts() {
    let (entries, report) = consistent();
    assert!(
        report.dependency_snapshot.more_line.is_empty(),
        "anti-vacuity"
    );
    let sheet = crate::xlsx_export::vocabulary::DEPENDENCIES;
    let mut wrong = report.clone();
    wrong.dependency_snapshot.more_line = crate::xlsx_export::vocabulary::more_in_sheet(7, sheet);
    let text = messages(&counts_problems(&entries, &wrong));
    assert!(text.contains("dependency_snapshot.more_line"), "{text}");

    let mut wrong = report.clone();
    wrong.escalations.more_line =
        crate::xlsx_export::vocabulary::more_in_sheet(3, crate::xlsx_export::vocabulary::FIX_PLAN);
    let text = messages(&counts_problems(&entries, &wrong));
    assert!(text.contains("escalations.more_line"), "{text}");

    let mut wrong = report;
    wrong.conventions.more_line = crate::xlsx_export::vocabulary::more_in_sheet(
        2,
        crate::xlsx_export::vocabulary::DEPARTURES,
    );
    let text = messages(&counts_problems(&entries, &wrong));
    assert!(text.contains("conventions.more_line"), "{text}");
}

// Single counts D, round 1: one order rule on every surface.

/// One fix with a high place that has no effort estimate and a medium place, a low place held for
/// a decision (a fix of its own), one accepted place and one ruled out place.
fn order_rule_package() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let row = |rule: &str, path: &str, line: usize, severity: &str| Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let x{line} = 1;"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    };
    let mut held = row("SYN-H-1", "src/h.rs", 3, "low");
    held.needs_review = true;
    let mut report = scan_report();
    report.findings = vec![
        row("SYN-A-1", "src/a.rs", 5, "high"),
        row("SYN-A-1", "src/b.rs", 9, "medium"),
        held,
        row("SYN-I-1", "src/i.rs", 2, "medium"),
        row("SYN-F-1", "src/f.rs", 4, "medium"),
    ];
    let sealed = report.clone().seal();
    let key_of = |rule: &str| {
        crate::report_export::finding_key(
            sealed.findings.iter().find(|f| f.rule_id == rule).unwrap(),
        )
    };
    let mut dispositions = HashMap::new();
    dispositions.insert(
        key_of("SYN-I-1"),
        crate::report_export::DispositionWire {
            state: "Ignored".to_string(),
            confirmed_by_client: true,
            reason: "we accept this one".to_string(),
            ..Default::default()
        },
    );
    dispositions.insert(
        key_of("SYN-F-1"),
        crate::report_export::DispositionWire {
            state: "FalsePositive".to_string(),
            reason: "a constant".to_string(),
            ..Default::default()
        },
    );
    let package = package_with_dispositions(report, &dispositions);
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (read_zip_entries(&bytes).unwrap(), report_json)
}

#[test]
fn every_surface_gives_a_fix_the_one_order_and_the_gate_passes() {
    let (entries, report) = order_rule_package();
    let p = &report.counts.problems;
    // Anti-vacuity: the high place with no estimate is First, the medium one Later, the held one
    // needs a decision, one is accepted.
    assert_eq!(
        (p.first, p.next, p.later, p.needs_decision, p.accepted),
        (1, 0, 1, 1, 1),
        "{p:?}"
    );
    // The summary, the box of three things and the fix lines say First for the one fix to act on
    // and Needs a decision for the held one.
    assert!(
        report
            .executive_summary
            .narrative
            .contains("1 First, 0 Next, 1 Later"),
        "{}",
        report.executive_summary.narrative
    );
    assert_eq!(report.three_things.items.len(), 1);
    // The PDF's Tasks section (#690, in place of the fix lines): the high Task has a line of its
    // own and says First; the held Fix is a low Task, counted in the roll-up. Both are plan rows.
    let lines: Vec<_> = report.tasks.groups.iter().flat_map(|g| &g.lines).collect();
    assert_eq!(lines.len(), 1, "the high Task is listed: {lines:?}");
    assert_eq!(lines[0].fix_order, "First");
    assert!(!lines[0].task_id.is_empty());
    assert_eq!(report.tasks.rolled_up, 1, "the held Task is rolled up");
    // The workbook: two Fix plan rows, First and Needs a decision; All problems says each place's
    // own word.
    let xlsx = &entries[&xlsx_name()];
    let plan = super::archive::xlsx_sheet_grid(xlsx, "Fix plan").unwrap();
    let order = plan[0].iter().position(|h| h == "Fix order").unwrap();
    assert_eq!(plan.len(), 3, "{plan:?}");
    assert_eq!(plan[1][order], "First");
    assert_eq!(plan[2][order], "Needs a decision");
    let all = super::archive::xlsx_sheet_grid(xlsx, "All problems").unwrap();
    let order = all[0].iter().position(|h| h == "Fix order").unwrap();
    let mut words: Vec<&str> = all.iter().skip(1).map(|r| r[order].as_str()).collect();
    words.sort_unstable();
    assert_eq!(
        words,
        ["Accepted risk", "First", "Later", "Needs a decision"]
    );
    // The tickets file lists the two Fixes of the plan.
    let tickets = csv::Reader::from_reader(entries["csv/tickets.csv"].as_slice())
        .records()
        .count();
    assert_eq!(tickets, 2);
    assert_eq!(report.counts.fixes.to_do, 2);
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_gate_refuses_a_forged_fix_plan_order_and_a_forged_fix_line() {
    let (entries, report) = order_rule_package();
    let baseline = located(&counts_problems(&entries, &report));
    let name = xlsx_name();
    let mut tampered = entries.clone();
    tampered.insert(
        name.clone(),
        rewrite_xlsx_part(&tampered[&name], "xl/sharedStrings.xml", |xml| {
            assert!(xml.contains("<t>First</t>"), "anti-vacuity");
            xml.replace("<t>First</t>", "<t>Later</t>")
        }),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(
        new.iter()
            .any(|(f, l)| f == &name && l.starts_with("sheet \"Fix plan\", fix ")),
        "{new:?}"
    );
    assert!(
        new.iter()
            .any(|(f, l)| f == &name && l.starts_with("sheet \"All problems\" Fix order")),
        "{new:?}"
    );
    // A Task line in the PDF data that says another order than the places of its Fixes give.
    let mut forged = report.clone();
    forged.tasks.groups[0].lines[0].fix_order = "Next".to_string();
    let new = new_problems(&entries, &forged, &baseline);
    assert!(
        new.iter()
            .any(|(f, l)| f == "PDF data" && l.starts_with("tasks, ")),
        "{new:?}"
    );
    // A box of three things that is empty while a problem is First.
    let mut empty_box = report;
    empty_box.three_things.items.clear();
    let new = new_problems(&entries, &empty_box, &baseline);
    assert!(has(&new, "PDF data", "three_things"), "{new:?}");
}

// Single counts D, round 2.

/// One synthetic package from `rows`, with the given reviewer states by rule id.
fn package_of_rows(
    rows: Vec<Finding>,
    states: &[(&str, &str)],
) -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    // `states` pairs a path with the reviewer's state for the row there.
    let mut report = scan_report();
    report.findings = rows;
    let sealed = report.clone().seal();
    let mut dispositions = HashMap::new();
    for (rule, state) in states {
        let f = sealed.findings.iter().find(|f| f.path == *rule).unwrap();
        dispositions.insert(
            crate::report_export::finding_key(f),
            crate::report_export::DispositionWire {
                state: (*state).to_string(),
                confirmed_by_client: *state == "Ignored",
                reason: "decided".to_string(),
                ..Default::default()
            },
        );
    }
    let package = package_with_dispositions(report, &dispositions);
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (read_zip_entries(&bytes).unwrap(), report_json)
}

fn plain_row(rule: &str, path: &str, line: usize, severity: &str) -> Finding {
    Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let x{line} = 1;"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    }
}

#[test]
fn a_fix_with_one_accepted_place_and_one_held_place_is_a_fix_waiting_for_a_decision() {
    let mut held = plain_row("SYN-A-1", "src/b.rs", 9, "medium");
    held.needs_review = true;
    let (entries, report) = package_of_rows(
        vec![plain_row("SYN-A-1", "src/a.rs", 5, "medium"), held],
        &[("src/a.rs", "Ignored")],
    );
    let p = &report.counts.problems;
    assert_eq!(
        (p.accepted, p.needs_decision),
        (1, 1),
        "anti-vacuity: {p:?}"
    );
    // The Fix waits for a decision: it is on the plan, marked so, and has its ticket (#626).
    assert_eq!(report.counts.fixes.to_do, 1, "{:?}", report.counts.fixes);
    let plan = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Fix plan").unwrap();
    let id = plan[0].iter().position(|h| h == "Fix id").unwrap();
    let rows = plan.iter().skip(1).filter(|r| !r[id].is_empty()).count();
    assert_eq!(rows, 1, "{plan:?}");
    let tickets = csv::Reader::from_reader(entries["csv/tickets.csv"].as_slice())
        .records()
        .count();
    assert_eq!(tickets, 1);
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

const ONE_DEPENDENCY_FIRST: &str =
    "No code problem is due first this run. 1 dependency fix is due first; see Dependencies.";

/// A medium code problem (Later) and a high advisory (First): the box is empty, one dependency fix
/// is due first.
fn dependency_first_package() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    package_of_rows(
        vec![
            plain_row("SYN-A-1", "src/a.rs", 5, "medium"),
            plain_row(crate::dep_audit::DEP_AUDIT_RULE_ID, "Cargo.lock", 0, "high"),
        ],
        &[],
    )
}

#[test]
fn an_empty_box_names_the_dependency_fix_due_first_and_the_gate_checks_the_number() {
    let (entries, report) = dependency_first_package();
    assert!(report.three_things.items.is_empty(), "anti-vacuity");
    assert_eq!(report.three_things.total_hours_label, ONE_DEPENDENCY_FIRST);
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
    // The old sentence, with a dependency fix First, is refused; so is a wrong number.
    for forged in [
        "No fix is due first this run.",
        "No code problem is due first this run. 2 dependency fixes are due first; see Dependencies.",
    ] {
        let mut tampered = report.clone();
        tampered.three_things.total_hours_label = forged.to_string();
        let problems = counts_problems(&entries, &tampered);
        assert!(
            problems
                .iter()
                .any(|p| p.file == "PDF data" && p.location == "three_things.total_hours_label"),
            "{forged}: {}",
            messages(&problems)
        );
    }
}

#[test]
fn an_empty_box_with_no_dependency_fix_first_keeps_the_old_sentence() {
    let (entries, report) =
        package_of_rows(vec![plain_row("SYN-A-1", "src/a.rs", 5, "medium")], &[]);
    assert_eq!(
        report.three_things.total_hours_label,
        "No fix is due first this run."
    );
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

// Single counts D, round 2, item 3: the order check fails closed.

fn fix_order_problems(
    entries: &BTreeMap<String, Vec<u8>>,
    report: &AuditReportJson,
) -> Vec<super::report::Problem> {
    counts_problems(entries, report)
        .into_iter()
        .filter(|p| p.location.contains("fix order"))
        .collect()
}

#[test]
fn the_order_check_pushes_a_problem_for_a_missing_workbook() {
    let (mut entries, report) = consistent();
    assert!(
        fix_order_problems(&entries, &report).is_empty(),
        "anti-vacuity"
    );
    entries.remove(&xlsx_name());
    let found = fix_order_problems(&entries, &report);
    assert!(
        found.iter().any(|p| p.file == xlsx_name()),
        "{}",
        messages(&found)
    );
}

#[test]
fn the_order_check_pushes_a_problem_for_an_unreadable_sheet() {
    for sheet in ["Fix plan", "All problems"] {
        let (mut entries, report) = consistent();
        let name = xlsx_name();
        entries.insert(
            name.clone(),
            rewrite_xlsx_part(&entries[&name], "xl/workbook.xml", |xml| {
                assert!(xml.contains(&format!("name=\"{sheet}\"")), "anti-vacuity");
                xml.replace(&format!("name=\"{sheet}\""), &format!("name=\"{sheet} x\""))
            }),
        );
        let found = fix_order_problems(&entries, &report);
        assert!(
            found
                .iter()
                .any(|p| p.location == format!("sheet \"{sheet}\" fix order")),
            "{sheet}: {}",
            messages(&found)
        );
    }
}

#[test]
fn the_order_check_pushes_a_problem_for_a_missing_column() {
    // (the header renamed, the sheet whose check must notice)
    for (header, sheet) in [
        ("Fix order", "All problems"),
        ("Fix order", "Fix plan"),
        ("Severity", "All problems"),
        ("Fix id", "Fix plan"),
    ] {
        let (mut entries, report) = consistent();
        let name = xlsx_name();
        entries.insert(
            name.clone(),
            rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
                let cell = format!(">{header}<");
                assert!(xml.contains(&cell), "anti-vacuity: {header}");
                xml.replace(&cell, &format!(">{header} renamed<"))
            }),
        );
        let found = fix_order_problems(&entries, &report);
        assert!(
            found
                .iter()
                .any(|p| p.location == format!("sheet \"{sheet}\" fix order")
                    && p.message.contains(header)),
            "{header} on {sheet}: {}",
            messages(&found)
        );
    }
}

// ── the convention model's status texts (design 2026-11-20, test 19) ──────────────────────

fn convention_model_package() -> (ProductPackage, Vec<u8>) {
    use camerata_api_types::audit::{
        ConventionObservedKind, FindingKind, NoConventionKind, StandardSource,
    };
    let row = |rule: &str, path: &str, kind: FindingKind| Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line: 1,
        rule_id: rule.to_string(),
        severity: "info".to_string(),
        snippet: format!("let x = {rule};"),
        detail: format!("detail {rule}"),
        kind: Some(kind),
        ..Finding::default()
    };
    let mut report = scan_report();
    report.findings = vec![
        row(
            "SYN-MOSTLY-1",
            "src/m.rs",
            FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "a".to_string(),
                convention_label: "Option A".to_string(),
                standard_source: None,
                differs_from_default: None,
                other_places: 2,
                open_places: 0,
                checked_places: None,
            }),
        ),
        row(
            "SYN-REV-1",
            "src/r.rs",
            FindingKind::ConventionObserved(ConventionObservedKind {
                convention_option_id: "a".to_string(),
                convention_label: "Option A".to_string(),
                standard_source: Some(StandardSource::Reviewer),
                differs_from_default: None,
                other_places: 0,
                open_places: 0,
                checked_places: None,
            }),
        ),
        row(
            "SYN-OPEN-1",
            "",
            FindingKind::NoConvention(NoConventionKind {
                observed_options: Vec::new(),
                left_to_client: true,
            }),
        ),
    ];
    let package = package_for(report);
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (package, bytes)
}

#[test]
fn the_counts_check_passes_the_reviewer_and_open_question_statuses_and_fails_an_unknown_one() {
    let (_package, bytes) = convention_model_package();
    let entries = read_zip_entries(&bytes).unwrap();
    let problems = super::consistency::count_reconciliation_problems(&entries);
    assert!(problems.is_empty(), "{}", messages(&problems));
    // An edited status cell is not one of the known wordings: it shows up as a disagreement.
    let mut tampered = entries.clone();
    let name = xlsx_name();
    tampered.insert(
        name.clone(),
        rewrite_xlsx_part(&entries[&name], "xl/sharedStrings.xml", |xml| {
            let open = crate::xlsx_export::CONVENTION_STATUS_OPEN_QUESTION;
            assert!(xml.contains(open), "anti-vacuity");
            xml.replace(open, "Something else entirely")
        }),
    );
    let problems = super::consistency::count_reconciliation_problems(&tampered);
    assert!(
        !problems.is_empty(),
        "an unknown status must fail the check"
    );
}

// A released client package: reviewed, not internal.

fn reviewed_client_package() -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let report = scan_report();
    let sealed = report.clone().seal();
    let mut dispositions = HashMap::new();
    dispositions.insert(
        crate::report_export::finding_key(&sealed.findings[0]),
        crate::report_export::DispositionWire {
            state: "Confirmed".to_string(),
            ..Default::default()
        },
    );
    entries_of(package_with_dispositions(report, &dispositions))
}

#[test]
fn a_real_reviewed_client_package_passes_and_states_no_decision_count() {
    let (entries, report) = reviewed_client_package();
    assert_eq!(
        report.review_state,
        crate::report_export::ReviewState::Reviewed
    );
    assert!(!report.internal, "anti-vacuity: a client package");
    assert_eq!(report.counts.problems.total, 1, "anti-vacuity");
    let steps = &report.methodology.next_steps;
    assert!(
        !steps.contains("reviewer's decision") && !steps.contains("so far"),
        "{steps}"
    );
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_gate_refuses_a_so_far_or_a_decision_count_in_a_reviewed_client_package() {
    for planted in [
        " 1 source row is ruled out so far.",
        " 0 of 1 problem needs a reviewer's decision.",
    ] {
        let (entries, mut report) = reviewed_client_package();
        report.methodology.next_steps = report.methodology.next_steps.replacen(
            "reviewing engineer.",
            &format!("reviewing engineer.{planted}"),
            1,
        );
        assert!(
            report.methodology.next_steps.contains(planted),
            "anti-vacuity: planted"
        );
        let problems = counts_problems(&entries, &report);
        assert!(
            problems
                .iter()
                .any(|p| p.location == "methodology.next_steps"),
            "{planted}: {}",
            messages(&problems)
        );
    }
}

#[test]
fn an_internal_reviewed_package_must_state_the_decision_count() {
    let (entries, mut report) = reviewed_client_package();
    report.internal = true;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "methodology.next_steps"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_gate_refuses_a_grid_whose_cells_do_not_add_up_to_the_problems_for_action() {
    let (entries, mut report) = consistent();
    assert_eq!(report.counts.problems.for_action, 1, "anti-vacuity");
    report.priority_grid.rows[0].cells[0].count += 1;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems.iter().any(|p| p.location == "priority_grid.cells"),
        "{}",
        messages(&problems)
    );
}

// ── A lockfile is one place for each package (#610) ────────────────────────────────────────

fn lockfile_report(packages: &[&str]) -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.findings = packages
        .iter()
        .flat_map(|p| {
            (0..2).map(move |n| {
                let mut f = Finding {
                    repo: "acme/portal".to_string(),
                    path: "package-lock.json".to_string(),
                    line: 0,
                    rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
                    severity: "high".to_string(),
                    snippet: format!("{p}@1.0.0"),
                    detail: format!("{p} advisory {n}"),
                    kind: Some(camerata_api_types::audit::FindingKind::Defect),
                    status: "active".to_string(),
                    ..Finding::default()
                };
                f.captures
                    .insert("advisory".to_string(), format!("GHSA-{p}-{n}"));
                f.captures
                    .insert("osv_fixed_version".to_string(), "2.0.0".to_string());
                f
            })
        })
        .collect();
    report.assign_site_keys();
    report
}

fn export_of(report: crate::onboard::ScanReport) -> (BTreeMap<String, Vec<u8>>, AuditReportJson) {
    let sealed = report.seal();
    let options = client_options();
    let reviewed = crate::report_export::ReviewedReport::unreviewed(&sealed, &HashMap::new());
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let report_json = package.report_json.clone();
    let bytes = super::zip_package(&package, b"%PDF-1.7 stand-in for the gate tests").unwrap();
    (read_zip_entries(&bytes).unwrap(), report_json)
}

#[test]
fn the_tree_the_export_and_the_gate_count_one_place_for_each_package_in_a_lockfile() {
    // One ordinary problem beside the lockfile, so the gate has a place to recount.
    let mut report = lockfile_report(&["qs", "lodash", "minimist"]);
    report.findings.push(Finding {
        repo: "acme/portal".to_string(),
        path: "src/a.rs".to_string(),
        line: 5,
        rule_id: "SYN-A-1".to_string(),
        severity: "medium".to_string(),
        snippet: "let x = 1;".to_string(),
        detail: "detail".to_string(),
        ..Finding::default()
    });
    report.assign_site_keys();
    report.attach_tree();
    let tree = report.tree.as_ref().unwrap();
    let advisory_places = tree
        .places
        .iter()
        .filter(|p| {
            p.rules
                .iter()
                .any(|r| r == crate::dep_audit::DEP_AUDIT_RULE_ID)
        })
        .count();
    assert_eq!(advisory_places, 3, "the tree: one place for each package");
    let (entries, report_json) = export_of(report);
    // The export counts advisories as dependency rows, never as problem places (the Dependencies
    // sheet holds them). Its one problem place is the ordinary row, and the gate recounts the
    // same one from the exported rows.
    assert_eq!(report_json.counts.rows.dependency, 6, "the export");
    assert_eq!(report_json.counts.problems.total, 1, "the export's places");
    let problems = counts_problems(&entries, &report_json);
    assert!(problems.is_empty(), "the gate: {}", messages(&problems));
}

/// The gate's own key for a whole-file row: the package is part of it when the row names one.
#[test]
fn the_gates_place_key_tells_two_packages_of_one_lockfile_apart() {
    let row = |subject: Option<&str>| {
        let mut r = json!({
            "repo": "acme/portal", "path": "package-lock.json", "line": 0,
            "rule_id": crate::dep_audit::DEP_AUDIT_RULE_ID,
        });
        if let Some(s) = subject {
            r["place_subject"] = json!(s);
        }
        r
    };
    use super::counts_check::place_key_of;
    assert_ne!(
        place_key_of(&row(Some("qs"))),
        place_key_of(&row(Some("lodash")))
    );
    assert_eq!(
        place_key_of(&row(Some("qs"))),
        place_key_of(&row(Some("qs")))
    );
    // An export that predates the field has no key to read and keeps the old key: one place for
    // the whole lockfile and rule.
    assert_eq!(place_key_of(&row(None)), place_key_of(&row(Some(""))));
    assert_ne!(place_key_of(&row(None)), place_key_of(&row(Some("qs"))));
    // A row on a line never takes the subject.
    let mut on_line = row(Some("qs"));
    on_line["line"] = json!(7);
    let mut on_line_bare = row(None);
    on_line_bare["line"] = json!(7);
    assert_eq!(place_key_of(&on_line), place_key_of(&on_line_bare));
}

/// An export that predates the field has no `place_subject` key at all. Today's export leaves the
/// key out of every row it is empty on, so it has exactly that shape: the test proves it, and that
/// the gate counts it as it always did.
#[test]
fn an_export_that_predates_the_place_subject_field_still_gates() {
    let mut report = lockfile_report(&["qs"]);
    report.findings.push(Finding {
        repo: "acme/portal".to_string(),
        path: "src/a.rs".to_string(),
        line: 0,
        rule_id: "SYN-A-1".to_string(),
        severity: "medium".to_string(),
        snippet: "whole file".to_string(),
        detail: "detail".to_string(),
        ..Finding::default()
    });
    report.assign_site_keys();
    let (entries, report_json) = export_of(report);
    for name in ["json/all-findings.json", "json/inspection.json"] {
        let text = String::from_utf8_lossy(&entries[name]);
        assert!(!text.contains("place_subject"), "{name} carries the field");
    }
    assert!(
        report_json.counts.problems.total >= 1,
        "the gate has a place to recount"
    );
    let problems = counts_problems(&entries, &report_json);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn a_package_whose_only_advisories_are_suppressed_has_no_dependency_fix_to_do() {
    // An old sealed report: both advisories of one upgrade carried by the baseline, beside one
    // ordinary problem. The Fix to do is the ordinary one alone, and the gate agrees.
    let mut report = lockfile_report(&["qs"]);
    for f in &mut report.findings {
        f.status = "suppressed-baseline".to_string();
    }
    report.findings.push(Finding {
        repo: "acme/portal".to_string(),
        path: "src/a.rs".to_string(),
        line: 5,
        rule_id: "SYN-A-1".to_string(),
        severity: "medium".to_string(),
        snippet: "let x = 1;".to_string(),
        detail: "detail".to_string(),
        ..Finding::default()
    });
    report.assign_site_keys();
    let (entries, report_json) = export_of(report);
    assert_eq!(
        report_json.counts.rows.dependency, 2,
        "the advisories are still rows"
    );
    assert_eq!(
        report_json.counts.fixes.to_do, 1,
        "only the ordinary Fix is to do"
    );
    let problems = counts_problems(&entries, &report_json);
    assert!(problems.is_empty(), "the gate: {}", messages(&problems));
}

#[test]
fn a_fix_with_a_carried_high_and_an_active_medium_has_the_order_the_gate_expects() {
    // One upgrade: the baseline carries the High, so the Fix is as urgent as the Medium. The plan
    // and the gate's recount read the same rule, so the gate has nothing to refuse.
    let mut report = lockfile_report(&["qs"]);
    report.findings[0].severity = "high".to_string();
    report.findings[0].status = "suppressed-baseline".to_string();
    report.findings[1].severity = "medium".to_string();
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    let (entries, report_json) = export_of(report);
    assert_eq!(report_json.counts.fixes.to_do, 1);
    let problems = counts_problems(&entries, &report_json);
    assert!(problems.is_empty(), "the gate: {}", messages(&problems));
}

// ── One Fix, one repository (#612) ───────────────────────────────────────────────────────

/// One change found in two repositories, and one found in one: three Fixes after the split.
fn cross_repo_report() -> crate::onboard::ScanReport {
    let row = |repo: &str, rule: &str, path: &str, line: usize| Finding {
        repo: repo.to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: "high".to_string(),
        snippet: format!("let x{line} = {repo};"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    };
    let mut report = scan_report();
    report.repos = vec!["acme/web".to_string(), "acme/api".to_string()];
    report.findings = vec![
        row("acme/web", "SYN-A-1", "src/a.rs", 5),
        row("acme/web", "SYN-A-1", "src/b.rs", 9),
        row("acme/api", "SYN-A-1", "src/a.rs", 5),
        row("acme/api", "SYN-Z-1", "src/z.rs", 1),
    ];
    report
}

#[test]
fn a_cross_repo_change_is_one_fix_per_repo_in_the_plan_the_tickets_and_the_recount() {
    let (entries, report) = entries_of(package_for(cross_repo_report()));
    // The same change in two repositories is two Fixes (plus the one other Fix).
    let json: Value =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::INSPECTION_JSON])
            .unwrap();
    let fixes = json["fixes"].as_array().unwrap().clone();
    assert_eq!(fixes.len(), 3, "{fixes:?}");
    for fx in &fixes {
        let repos: std::collections::BTreeSet<_> = fx["places"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["repo"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(repos.len(), 1, "no Fix lists two repositories: {fx:?}");
    }
    assert!(
        fixes.iter().all(|f| f.get("site_keys").is_none()),
        "site keys never ride in the client package"
    );
    let linked: Vec<_> = fixes
        .iter()
        .filter(|f| f.get("siblings").is_some())
        .collect();
    assert_eq!(
        linked.len(),
        2,
        "the two parts of one change name each other"
    );
    assert_eq!(report.counts.fixes.total, 3);
    assert_eq!(report.counts.fixes.to_do, 3);
    // One plan row for each per-repository Fix. The same rule in two repositories is one Task
    // (#690), so the two parts of the change share a ticket that names both Fixes, and the other
    // Fix has its own: two tickets for three Fixes.
    let tickets = csv::Reader::from_reader(entries["csv/tickets.csv"].as_slice())
        .records()
        .count();
    assert_eq!(tickets, 2, "one ticket for each Task");
    assert_eq!(report.counts.tasks.total, 2);
    assert_eq!(report.counts.tasks.fixes_in_those, 2);
    let name = xlsx_name();
    let plan = super::archive::xlsx_sheet_grid(&entries[&name], "Fix plan").unwrap();
    assert_eq!(plan.len() - 1, 3, "one plan row for each Fix");
    let same = plan[0].iter().position(|h| h == "Same change in").unwrap();
    assert_eq!(
        plan.iter().skip(1).filter(|r| !r[same].is_empty()).count(),
        2,
        "the workbook links the two parts of one change"
    );
    // The bookkeeping check (the gate's recount) agrees with the tree, the plan and the tickets.
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

/// Two critical rows of one rule, one in each repository, with a Fix decision recorded on the
/// Fix as it was before the split and a per-row record for each row.
fn decided_before_the_split() -> (
    crate::onboard::SealedReport,
    Vec<camerata_api_types::decisions::Decision>,
) {
    use camerata_api_types::decisions::{Decision, DecisionState, Scope};
    let mut report = cross_repo_report();
    report.findings.truncate(3);
    report.findings.remove(1);
    for f in &mut report.findings {
        f.severity = "critical".to_string();
    }
    let sealed = report.seal();
    let tree = sealed.tree.clone().unwrap();
    assert_eq!(tree.fixes.len(), 2, "{:?}", tree.fixes);
    let former = format!("fix:{}", tree.fixes[0].split_from);
    let keys: Vec<String> = sealed.findings.iter().map(|f| f.site_key.clone()).collect();
    let record = |id: &str, key: &str, scope: Scope, parent: Option<&str>| Decision {
        ruling_scope: None,
        id: id.to_string(),
        key: key.to_string(),
        state: DecisionState::Confirmed,
        reason: "reviewed as one change".to_string(),
        scope,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: parent.map(str::to_string),
        decided_by: "reviewer".to_string(),
        decided_at: "2026-11-04T09:00:00Z".to_string(),
        run_id: "insp-1".to_string(),
        engine_version: "0.0.0-test".to_string(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    };
    let mut node = record("dec-0", &former, Scope::Node(former.clone()), None);
    node.applies_to = keys.clone();
    let mut records = vec![node];
    for (n, key) in keys.iter().enumerate() {
        records.push(record(
            &format!("dec-0.{n}"),
            key,
            Scope::Site,
            Some("dec-0"),
        ));
    }
    (sealed, records)
}

#[test]
fn a_fix_decision_made_before_the_split_reads_the_same_in_the_export_and_the_gate() {
    let (sealed, records) = decided_before_the_split();
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    // The gate: both critical rows are covered by the Fix decision made before the split.
    assert!(
        crate::release_gate::needs_decision::undecided(&reviewed.report().findings, &reviewed)
            .next()
            .is_none()
    );
    let options = client_options();
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        STEM,
        (json, data, b"%PDF-1.7 stand-in for the gate tests".to_vec()),
    )
    .expect("the package assembles");
    let (entries, report) = entries_of(package);
    let name = xlsx_name();
    let all = super::archive::xlsx_sheet_grid(&entries[&name], "All problems").unwrap();
    let col = all[0].iter().position(|h| h == "Decision so far").unwrap();
    assert!(
        all.iter().skip(1).all(|r| !r[col].is_empty()),
        "every row reads as decided: {:?}",
        all.iter()
            .skip(1)
            .map(|r| r[col].clone())
            .collect::<Vec<_>>()
    );
    let plan = super::archive::xlsx_sheet_grid(&entries[&name], "Fix plan").unwrap();
    let col = plan[0].iter().position(|h| h == "Decision so far").unwrap();
    assert_eq!(plan.len() - 1, 2, "one plan row for each repository's Fix");
    assert!(
        plan.iter()
            .skip(1)
            .all(|r| !r[col].contains("Reported by the inspection")),
        "{:?}",
        plan.iter()
            .skip(1)
            .map(|r| r[col].clone())
            .collect::<Vec<_>>()
    );
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn a_row_decided_with_the_former_fix_is_reviewed_as_a_pattern_of_its_own_repos_fix() {
    let (sealed, records) = decided_before_the_split();
    let reviewed = crate::report_export::apply_overlay(&sealed, &records, &[], &[]);
    let tree = reviewed.report().tree.clone().unwrap();
    for f in &reviewed.report().findings {
        let fix = tree
            .fix_of_row(f.group_path.get(2).unwrap(), &f.repo, &f.site_key)
            .unwrap();
        let wire = reviewed
            .review_level(f)
            .map(camerata_api_types::review::ReviewLevel::as_wire)
            .unwrap();
        assert!(
            wire.ends_with(&fix.node_id()),
            "{wire} should name {}",
            fix.node_id()
        );
    }
}

#[test]
fn a_saved_tree_that_lists_a_fix_in_two_repos_is_split_when_the_review_loads_it() {
    let (sealed, _) = decided_before_the_split();
    let stale = sealed.overlaid(|r| {
        let tree = r.tree.as_mut().unwrap();
        let one = crate::review_tree::FixNode {
            id: tree.fixes[0].split_from.clone(),
            members: tree.fixes[0].members.clone(),
            places: tree.fixes.iter().flat_map(|f| f.places.clone()).collect(),
            ..crate::review_tree::FixNode::default()
        };
        tree.fixes = vec![one];
    });
    assert_eq!(stale.tree.as_ref().unwrap().fixes.len(), 1);
    // What the app reads (the overlay) and what the export reads agree: one Fix per repository.
    let reviewed = crate::report_export::apply_overlay(&stale, &[], &[], &[]);
    let tree = reviewed.report().tree.as_ref().unwrap();
    assert_eq!(tree.fixes.len(), 2, "{:?}", tree.fixes);
    assert!(tree.fixes.iter().all(|f| f.is_split()));
    assert!(reviewed
        .report()
        .ledger
        .fix_merge()
        .is_some_and(|b| b.is_integral()));
}

// ── The report counts Fixes, not rows (#626) ─────────────────────────────────────────────

/// One package upgrade that clears many critical advisories, one ordinary Fix at two places
/// (high) and one ordinary Fix at one place (medium).
fn upgrade_and_ordinary_fixes_report(advisories: usize) -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.findings = (0..advisories)
        .map(|n| {
            let mut f = Finding {
                repo: "acme/portal".to_string(),
                path: "package-lock.json".to_string(),
                line: 0,
                rule_id: crate::dep_audit::DEP_AUDIT_RULE_ID.to_string(),
                severity: "critical".to_string(),
                snippet: "qs@6.0.0".to_string(),
                detail: format!("qs advisory {n}"),
                kind: Some(camerata_api_types::audit::FindingKind::Defect),
                status: "active".to_string(),
                ..Finding::default()
            };
            f.captures
                .insert("advisory".to_string(), format!("GHSA-qs-{n}"));
            f.captures
                .insert("osv_fixed_version".to_string(), "6.9.9".to_string());
            f
        })
        .collect();
    let ordinary = |rule: &str, path: &str, line: usize, severity: &str| Finding {
        repo: "acme/portal".to_string(),
        path: path.to_string(),
        line,
        rule_id: rule.to_string(),
        severity: severity.to_string(),
        snippet: format!("let x{line} = 1;"),
        detail: format!("detail {rule}"),
        ..Finding::default()
    };
    report.findings.extend([
        ordinary("SYN-A-1", "src/a.rs", 5, "high"),
        ordinary("SYN-A-1", "src/c.rs", 7, "high"),
        ordinary("SYN-B-1", "src/b.rs", 9, "medium"),
    ]);
    report.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &[]);
    report
}

fn fix_severity_counts(report: &AuditReportJson) -> [usize; 4] {
    let v = serde_json::to_value(&report.counts).unwrap();
    let by = &v["fixes"]["by_severity"];
    ["critical", "high", "medium", "low"]
        .map(|k| by[k].as_u64().unwrap_or(usize::MAX as u64) as usize)
}

#[test]
fn one_upgrade_that_clears_many_advisories_is_one_critical_fix_in_every_headline() {
    let (entries, report) = export_of(upgrade_and_ordinary_fixes_report(6));
    // Anti-vacuity: six advisories are rows, and the three Fixes are the work.
    assert_eq!(report.counts.rows.dependency, 6);
    assert_eq!(report.counts.fixes.total, 3, "{:?}", report.counts.fixes);
    // The counts object: Fixes by severity.
    assert_eq!(fix_severity_counts(&report), [1, 1, 1, 0]);
    // The PDF cover states the Task counts (#690; the Fix counts before), not the row counts.
    // Each of the three Fixes is its own Task here.
    let s = &report.cover.stats;
    assert_eq!((s.critical, s.high, s.medium, s.low), (1, 1, 1, 0));
    assert!(
        report
            .cover
            .strip
            .starts_with("3 Tasks: 1 critical · 1 high · 1 medium · 0 low"),
        "{}",
        report.cover.strip
    );
    // The workbook's Start here states the same Fix counts.
    let start = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Start here").unwrap();
    let row = start
        .iter()
        .find(|r| r.first().is_some_and(|c| c == "Fixes"))
        .unwrap_or_else(|| panic!("Start here has no Fixes row: {start:?}"));
    let printed: Vec<&str> = row[1..=5].iter().map(String::as_str).collect();
    assert_eq!(printed, ["1", "1", "1", "0", "3"]);
    // Every row stays accounted for and the bookkeeping check passes.
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_fix_headline_does_not_grow_with_the_number_of_advisories_one_upgrade_clears() {
    let few = export_of(upgrade_and_ordinary_fixes_report(2)).1;
    let many = export_of(upgrade_and_ordinary_fixes_report(40)).1;
    assert_eq!(fix_severity_counts(&few), [1, 1, 1, 0]);
    assert_eq!(fix_severity_counts(&many), [1, 1, 1, 0]);
    assert_eq!(many.counts.rows.dependency, 40, "the rows still count");
    assert_eq!(
        few.cover.strip.split(" · ").take(4).collect::<Vec<_>>(),
        many.cover.strip.split(" · ").take(4).collect::<Vec<_>>()
    );
}

#[test]
fn every_advisory_row_is_listed_under_exactly_one_fix() {
    let (entries, report) = export_of(upgrade_and_ordinary_fixes_report(6));
    let deps: Vec<Value> =
        serde_json::from_slice(&entries[camerata_api_types::package_paths::DEPENDENCIES_JSON])
            .unwrap();
    assert_eq!(deps.len(), 6);
    let ids: std::collections::BTreeSet<&str> =
        deps.iter().map(|d| d["fix_id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 1, "one upgrade, one Fix: {ids:?}");
    assert!(!ids.contains(""), "every advisory names its Fix");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn the_gate_refuses_a_cover_that_counts_rows_where_the_counts_give_fixes() {
    let (entries, mut report) = export_of(upgrade_and_ordinary_fixes_report(6));
    report.cover.stats.critical = 6;
    let problems = counts_problems(&entries, &report);
    assert!(
        problems
            .iter()
            .any(|p| p.location == "cover.stats.critical"),
        "{}",
        messages(&problems)
    );
}

#[test]
fn the_workbook_fix_plan_says_what_each_fix_covers() {
    let (entries, _) = export_of(upgrade_and_ordinary_fixes_report(6));
    let plan = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Fix plan").unwrap();
    let covers = plan[0]
        .iter()
        .position(|h| h == "Covers")
        .unwrap_or_else(|| panic!("no Covers column: {:?}", plan[0]));
    let mut cells: Vec<&str> = plan.iter().skip(1).map(|r| r[covers].as_str()).collect();
    cells.sort_unstable();
    assert_eq!(
        cells,
        [
            "One change, covers 1 place",
            "One change, covers 2 places",
            "One package upgrade, covers 6 advisories in 1 place",
        ]
    );
}

#[test]
fn a_saved_run_regrouped_reports_the_same_fix_counts_as_a_fresh_run() {
    let fresh = upgrade_and_ordinary_fixes_report(6);
    // A saved run: written out, read back, and regrouped by the recheck's deterministic stage.
    let saved: crate::onboard::ScanReport =
        serde_json::from_slice(&serde_json::to_vec(&fresh).unwrap()).unwrap();
    let mut regrouped = saved;
    regrouped.assign_site_keys();
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut regrouped, &[]);
    let (a, a_report) = export_of(fresh);
    let (b, b_report) = export_of(regrouped);
    assert_eq!(
        fix_severity_counts(&a_report),
        fix_severity_counts(&b_report)
    );
    assert_eq!(a_report.cover.strip, b_report.cover.strip);
    assert_eq!(
        a_report.executive_summary.narrative,
        b_report.executive_summary.narrative
    );
    for name in ["json/inspection.json", "csv/tickets.csv"] {
        assert_eq!(a[name], b[name], "{name}");
    }
}

// ── Round 2 (#626): one severity function, one Fix set, one Covers count ──────────────────

fn plan_severities(entries: &BTreeMap<String, Vec<u8>>) -> Vec<String> {
    let plan = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Fix plan").unwrap();
    let sev = plan[0].iter().position(|h| h == "Severity").unwrap();
    let id = plan[0].iter().position(|h| h == "Fix id").unwrap();
    let mut out: Vec<String> = plan
        .iter()
        .skip(1)
        .filter(|r| !r[id].is_empty())
        .map(|r| r[sev].to_ascii_lowercase())
        .collect();
    out.sort();
    out
}

fn fix_field(report: &AuditReportJson, key: &str) -> usize {
    serde_json::to_value(&report.counts).unwrap()["fixes"][key]
        .as_u64()
        .unwrap_or(usize::MAX as u64) as usize
}

#[test]
fn an_accepted_critical_row_beside_an_open_medium_one_is_a_medium_fix_on_the_cover_and_the_plan() {
    // One rule, three places: a critical accepted by the reviewer, a medium still to fix and a
    // low. The Fix is Medium on the plan, so it is one medium Fix on the cover.
    let (entries, report) = package_of_rows(
        vec![
            plain_row("SYN-A-1", "src/a.rs", 5, "critical"),
            plain_row("SYN-A-1", "src/c.rs", 7, "medium"),
            plain_row("SYN-A-1", "src/d.rs", 9, "low"),
        ],
        &[("src/a.rs", "Ignored")],
    );
    assert_eq!(
        plan_severities(&entries),
        ["medium"],
        "anti-vacuity: the plan"
    );
    assert_eq!(fix_severity_counts(&report), [0, 0, 1, 0]);
    let s = &report.cover.stats;
    assert_eq!((s.critical, s.high, s.medium, s.low), (0, 0, 1, 0));
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn a_fix_takes_its_worst_open_row_not_its_first() {
    // The low row comes first in the report; the high one is later. Worst, not first.
    let (entries, report) = package_of_rows(
        vec![
            plain_row("SYN-B-1", "src/b.rs", 3, "low"),
            plain_row("SYN-B-1", "src/e.rs", 4, "high"),
            plain_row("SYN-A-1", "src/a.rs", 5, "medium"),
        ],
        &[],
    );
    assert_eq!(plan_severities(&entries), ["high", "medium"]);
    assert_eq!(fix_severity_counts(&report), [0, 1, 1, 0]);
}

#[test]
fn a_waived_critical_advisory_beside_an_open_high_one_is_a_high_fix() {
    let mut report = upgrade_and_ordinary_fixes_report(2);
    report.findings[0].status = "suppressed-baseline".to_string();
    report.findings[1].severity = "high".to_string();
    let (entries, json) = export_of(report);
    assert_eq!(plan_severities(&entries), ["high", "high", "medium"]);
    assert_eq!(fix_severity_counts(&json), [0, 2, 1, 0]);
    let problems = counts_problems(&entries, &json);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

const ACCEPTED_WORDS: &str =
    "1 Fix whose problems are all accepted as risk or covered by a waiver or a baseline record";

#[test]
fn the_headline_counts_the_fixes_the_plan_lists_and_states_the_accepted_ones_in_words() {
    let mut held = plain_row("SYN-B-1", "src/b.rs", 9, "high");
    held.needs_review = true;
    let (entries, report) = package_of_rows(
        vec![
            plain_row("SYN-A-1", "src/a.rs", 5, "medium"),
            held,
            plain_row("SYN-C-1", "src/c.rs", 7, "high"),
        ],
        &[("src/a.rs", "Ignored")],
    );
    // The plan lists two Fixes (the open high one and the held high one, marked as needing a
    // decision); the wholly accepted Fix is stated apart.
    assert_eq!(report.counts.fixes.to_do, 2, "{:?}", report.counts.fixes);
    assert_eq!(fix_severity_counts(&report), [0, 2, 0, 0]);
    assert_eq!(fix_field(&report, "accepted"), 1);
    let narrative = &report.executive_summary.narrative;
    assert!(
        narrative.contains(&format!("Not counted above: {ACCEPTED_WORDS}.")),
        "{narrative}"
    );
    assert!(
        report.cover.strip.contains("1 Fix with nothing left to do"),
        "{}",
        report.cover.strip
    );
    let start = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Start here").unwrap();
    let row = start
        .iter()
        .find(|r| r.first().is_some_and(|c| c == "Fixes"))
        .unwrap();
    assert_eq!(
        row[1..=5].iter().map(String::as_str).collect::<Vec<_>>(),
        ["0", "2", "0", "0", "2"]
    );
    assert!(
        start.iter().any(|r| r
            .first()
            .is_some_and(|c| c == "Fixes with nothing left to do")
            && r[1] == ACCEPTED_WORDS),
        "{start:?}"
    );
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn a_held_high_fix_is_on_the_cover_the_plan_and_the_tickets_and_the_gate_agrees() {
    let mut held = plain_row("SYN-B-1", "src/b.rs", 9, "high");
    held.needs_review = true;
    let (entries, report) = package_of_rows(vec![held], &[]);
    assert_eq!(report.counts.problems.needs_decision, 1, "anti-vacuity");
    assert_eq!(fix_severity_counts(&report), [0, 1, 0, 0]);
    assert_eq!(report.counts.fixes.to_do, 1);
    let s = &report.cover.stats;
    assert_eq!((s.critical, s.high, s.medium, s.low), (0, 1, 0, 0));
    assert!(
        // The cover states Tasks since #690; the held Fix is its own Task.
        report
            .cover
            .strip
            .starts_with("1 Task: 0 critical · 1 high"),
        "{}",
        report.cover.strip
    );
    assert_eq!(plan_severities(&entries), ["high"]);
    let plan = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Fix plan").unwrap();
    let order = plan[0].iter().position(|h| h == "Fix order").unwrap();
    assert_eq!(plan[1][order], "Needs a decision", "{plan:?}");
    let tickets = csv::Reader::from_reader(entries["csv/tickets.csv"].as_slice())
        .records()
        .count();
    assert_eq!(tickets, 1, "one ticket for the one plan row");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn with_no_fix_to_do_the_accepted_sentence_reads_right_on_its_own() {
    let (entries, report) = package_of_rows(
        vec![plain_row("SYN-A-1", "src/a.rs", 5, "medium")],
        &[("src/a.rs", "Ignored")],
    );
    assert_eq!(report.counts.fixes.to_do, 0, "{:?}", report.counts.fixes);
    let narrative = &report.executive_summary.narrative;
    assert!(
        narrative.contains(&format!(" No Fix is left to do: {ACCEPTED_WORDS}.")),
        "{narrative}"
    );
    assert!(!narrative.contains("Not counted above"), "{narrative}");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn a_fix_of_only_baseline_carried_advisories_says_so_in_the_baseline_words() {
    let mut report = upgrade_and_ordinary_fixes_report(2);
    for f in report.findings.iter_mut().take(2) {
        f.status = "suppressed-baseline".to_string();
    }
    let (entries, json) = export_of(report);
    assert_eq!(json.counts.fixes.accepted, 1, "{:?}", json.counts.fixes);
    assert!(
        json.executive_summary
            .narrative
            .contains("covered by a waiver or a baseline record"),
        "{}",
        json.executive_summary.narrative
    );
    let problems = counts_problems(&entries, &json);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn an_information_only_fix_is_a_plan_row_and_counted_with_the_fixes_to_do() {
    // The Fix plan lists a Fix whose places are information only, with its class in the Fix order
    // column (docs/CLIENT_PACKAGE.md, the Fix order terms), so the headline counts it.
    let (entries, report) = package_of_rows(vec![plain_row("SYN-D-1", "src/d.rs", 3, "info")], &[]);
    assert_eq!(report.counts.problems.information_only, 1, "anti-vacuity");
    assert_eq!(report.counts.fixes.to_do, 1, "{:?}", report.counts.fixes);
    assert_eq!(fix_severity_counts(&report), [0, 0, 0, 1]);
    let plan = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Fix plan").unwrap();
    let order = plan[0].iter().position(|h| h == "Fix order").unwrap();
    assert_eq!(plan[1][order], "Information only", "{plan:?}");
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn each_per_repository_fix_is_counted_once() {
    let (entries, report) = export_of(cross_repo_report());
    assert_eq!(fix_severity_counts(&report), [0, 3, 0, 0]);
    assert_eq!(report.counts.fixes.to_do, 3);
    let problems = counts_problems(&entries, &report);
    assert!(problems.is_empty(), "{}", messages(&problems));
}

#[test]
fn covers_and_places_state_the_same_open_set_in_the_plan_and_the_ticket() {
    // One upgrade with three advisories, one carried by the baseline; and an ordinary Fix at two
    // places.
    let mut report = upgrade_and_ordinary_fixes_report(3);
    report.findings[0].status = "suppressed-baseline".to_string();
    let (entries, _) = export_of(report);
    let plan = super::archive::xlsx_sheet_grid(&entries[&xlsx_name()], "Fix plan").unwrap();
    let covers = plan[0].iter().position(|h| h == "Covers").unwrap();
    let places = plan[0].iter().position(|h| h == "Places").unwrap();
    let mut cells: Vec<(String, String)> = plan
        .iter()
        .skip(1)
        .map(|r| (r[covers].clone(), r[places].clone()))
        .collect();
    cells.sort();
    assert_eq!(
        cells,
        [
            ("One change, covers 1 place".to_string(), "1".to_string()),
            ("One change, covers 2 places".to_string(), "2".to_string()),
            (
                "One package upgrade, covers 2 advisories in 1 place".to_string(),
                "1".to_string()
            ),
        ]
    );
    let descriptions: Vec<String> = csv::Reader::from_reader(entries["csv/tickets.csv"].as_slice())
        .records()
        .map(|r| r.unwrap()[1].to_string())
        .collect();
    for want in [
        "Covers: 2 advisories in 1 place (one package upgrade).",
        "Covers: 2 places in one change.",
        "Covers: 1 place in one change.",
    ] {
        assert!(
            descriptions.iter().any(|d| d.contains(want)),
            "{want}: {descriptions:?}"
        );
    }
    assert!(
        !descriptions.iter().any(|d| d.contains("covers")),
        "the ticket line does not say covers twice: {descriptions:?}"
    );
}

#[test]
fn the_gate_refuses_fix_counts_that_were_changed_in_the_object_or_on_start_here() {
    let (entries, report) = export_of(upgrade_and_ordinary_fixes_report(6));
    let baseline = located(&counts_problems(&entries, &report));
    let mut tampered = entries.clone();
    edit_json(&mut tampered, "json/inspection.json", |v| {
        v["counts"]["fixes"]["by_severity"]["critical"] = json!(6);
    });
    let new = new_problems(&tampered, &report, &baseline);
    assert!(
        has(
            &new,
            "json/inspection.json",
            "counts.fixes.by_severity.critical"
        ),
        "{new:?}"
    );
    let mut tampered = entries;
    let name = xlsx_name();
    let grid = super::archive::xlsx_sheet_grid(&tampered[&name], "Start here").unwrap();
    let row = grid
        .iter()
        .position(|r| r.first().is_some_and(|c| c == "Fixes"))
        .unwrap()
        + 1;
    let cell = format!("r=\"B{row}\"");
    tampered.insert(
        name.clone(),
        rewrite_xlsx_part(&tampered[&name], "xl/worksheets/sheet1.xml", |xml| {
            let at = xml.find(&cell).expect("the cell");
            let v0 = xml[at..].find("<v>").unwrap() + at + 3;
            let v1 = xml[v0..].find("</v>").unwrap() + v0;
            format!("{}6{}", &xml[..v0], &xml[v1..])
        }),
    );
    let new = new_problems(&tampered, &report, &baseline);
    assert!(
        has(&new, &name, "sheet \"Start here\" Fixes by severity"),
        "{new:?}"
    );
}

#[test]
fn the_fix_sentences_use_one_verb_and_name_advisories() {
    let (_, report) = export_of(upgrade_and_ordinary_fixes_report(6));
    let narrative = &report.executive_summary.narrative;
    // The headline states Tasks since #690, and says what a Task is in the vocabulary's words.
    assert!(
        narrative
            .contains("The work is 3 Tasks (1 critical, 1 high and 1 medium), covering 3 Fixes."),
        "{narrative}"
    );
    assert!(narrative.contains(&crate::xlsx_export::vocabulary::task_definition()));
    for text in [narrative.as_str(), report.cover.strip.as_str()] {
        assert!(
            !text.contains("clears") && !text.contains("closes"),
            "{text}"
        );
    }
    assert_eq!(
        report.scorecard.footnote,
        "Each count is the number of problems in that area. A problem with rules from several areas is counted in each. Security also counts every known vulnerability in a package you use. The cover counts Tasks: one thing to do, however many places it covers."
    );
}

#[test]
fn a_held_fixs_ticket_opens_with_the_decision_line_and_an_ordinary_one_does_not() {
    let mut held = plain_row("SYN-B-1", "src/b.rs", 9, "high");
    held.needs_review = true;
    let (entries, _) =
        package_of_rows(vec![held, plain_row("SYN-C-1", "src/c.rs", 7, "high")], &[]);
    let tickets: Vec<csv::StringRecord> =
        csv::Reader::from_reader(entries["csv/tickets.csv"].as_slice())
            .records()
            .map(|r| r.unwrap())
            .collect();
    assert_eq!(tickets.len(), 2);
    let marked: Vec<&csv::StringRecord> = tickets
        .iter()
        .filter(|t| t[1].starts_with("Needs a decision before work starts: "))
        .collect();
    assert_eq!(
        marked.len(),
        1,
        "exactly the held Fix's ticket: {tickets:?}"
    );
    let first_line = marked[0][1].lines().next().unwrap();
    assert!(
        first_line.len() > "Needs a decision before work starts: ".len(),
        "the line says why: {first_line}"
    );
    assert!(
        tickets
            .iter()
            .filter(|t| !t[1].starts_with("Needs a decision"))
            .all(|t| !t[1].contains("Needs a decision before work starts")),
        "an ordinary ticket carries no such line"
    );
}

// ── Development-only advisories (#692) ───────────────────────────────────────────────────

#[test]
fn a_lowered_development_advisory_keeps_the_counts_balanced_and_is_stated_in_the_package() {
    // Two packages, two advisories each, all high. `qs` ships; `glob` is development-only.
    let mut report = lockfile_report(&["qs", "glob"]);
    for f in &mut report.findings {
        f.repo = "acme/portal".to_string();
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("package-lock.json"),
        r#"{ "lockfileVersion": 3, "packages": {
            "": { "name": "acme-portal" },
            "node_modules/qs": { "version": "1.0.0" },
            "node_modules/glob": { "version": "1.0.0", "dev": true } } }"#,
    )
    .unwrap();
    let sources = vec![("acme/portal".to_string(), dir.path().to_path_buf())];
    assert!(crate::dep_scope::settle_dependency_scopes(
        &mut report,
        &sources
    ));
    crate::dep_upgrade_groups::settle_dependency_upgrades(&mut report, &sources);
    let lowered = report
        .findings
        .iter()
        .filter(|f| f.severity == "medium")
        .count();
    assert_eq!(lowered, 2, "the two development-only advisories are medium");
    let (entries, report_json) = export_of(report);
    assert_eq!(report_json.counts.rows.dependency, 4);
    // The gate recounts every surface from the same rows and finds the counts balanced.
    let problems = counts_problems(&entries, &report_json);
    assert!(problems.is_empty(), "the gate: {}", messages(&problems));
    // The JSON states what the severity was and why it changed.
    let where_found: Vec<&String> = entries
        .iter()
        .filter(|(_, v)| {
            String::from_utf8_lossy(v)
                .to_ascii_lowercase()
                .contains("severity lowered from high to medium: development-only package")
        })
        .map(|(n, _)| n)
        .collect();
    assert!(
        !where_found.is_empty(),
        "the original severity is stated beside the new one: {:?}",
        entries.keys().collect::<Vec<_>>()
    );
}
