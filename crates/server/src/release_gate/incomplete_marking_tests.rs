//! PO ruling on #582 (2026-12-01): an internal export of a run that did not complete is still
//! written for the operator, and a client export stays refused. Condition: the internal export
//! says it is incomplete on its first page and on every sheet, and names the failed parts, so it
//! can never be mistaken for a finished run.

use super::run_complete_tests::{failed, internal_options, package_from};
use super::tests::{client_options, scan_report};
use super::*;
use crate::ai_audit::FailureClass;

/// A run with a part that failed after its retries in one repo and a part the spend limit left
/// unrun in another.
fn two_part_report() -> crate::onboard::ScanReport {
    let mut report = scan_report();
    report.repos.push("acme/billing".to_string());
    let mut unrun = failed(FailureClass::SpendLimit);
    unrun.repo = "acme/billing".to_string();
    unrun.pass = "fix stage \u{b7} acme-fixes 2/3".to_string();
    report.failed_passes = vec![failed(FailureClass::Transport), unrun];
    report
}

/// The words every marking must carry: "incomplete" and each part, by repo and by part.
fn assert_marks(text: &str, place: &str) {
    assert!(
        text.to_lowercase().contains("incomplete"),
        "{place} does not say the run is incomplete: {text:?}"
    );
    for part in [
        "acme/portal",
        "audit pass[rust] 1/2 \u{b7} rules 1/1",
        "acme/billing",
        "fix stage \u{b7} acme-fixes 2/3",
    ] {
        assert!(
            text.contains(part),
            "{place} does not name the part {part:?}: {text:?}"
        );
    }
}

#[test]
fn the_cover_of_an_internal_incomplete_export_names_every_part_that_failed_or_did_not_run() {
    let package = package_from(two_part_report(), &internal_options()).expect("internal exports");
    let cover = package
        .report_json
        .cover
        .internal_incomplete
        .clone()
        .expect("the cover is marked");
    assert_marks(&cover, "the cover marking");
}

/// The first page of the compiled PDF itself, not only the data handed to Typst.
#[tokio::test]
async fn the_first_page_of_an_internal_incomplete_pdf_says_incomplete_and_names_the_parts() {
    if !camerata_test_env::typst_on_path_for(
        "the_first_page_of_an_internal_incomplete_pdf_says_incomplete",
    ) {
        return;
    }
    let package = package_from(two_part_report(), &internal_options()).expect("internal exports");
    let pdf = crate::report_export::compile_pdf_from_data(
        &crate::release_gate::ReleaseAssembly::for_tests(),
        &package.data_json,
    )
    .await
    .expect("the PDF compiles");
    let pages = match text_style::pdf_text(&pdf) {
        text_style::PdfText::Pages(pages) => pages,
        text_style::PdfText::NotJudged => panic!("the compiled PDF was not read"),
        text_style::PdfText::Unreadable(why) => panic!("the PDF's text could not be read: {why}"),
    };
    // The text extractor breaks lines where Typst wraps them.
    let first = pages[0].split_whitespace().collect::<Vec<_>>().join(" ");
    assert_marks(&first, "the PDF's first page");
}

#[test]
fn every_sheet_of_an_internal_incomplete_workbook_says_incomplete_and_names_the_parts() {
    let package = package_from(two_part_report(), &internal_options()).expect("internal exports");
    let cells = archive::xlsx_cells(&package.xlsx).expect("the workbook reads");
    let names: Vec<String> = cells
        .iter()
        .map(|c| c.sheet.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    assert!(names.len() > 3, "anti-vacuity: the workbook has its sheets");
    // What feat added after the ruling is marked like the rest:
    // the Tasks sheet, and the Key terms block, which opens the Glossary sheet.
    use crate::xlsx_export::vocabulary as v;
    assert!(
        names.iter().any(|n| n == v::TASKS),
        "the workbook has the {} sheet: {names:?}",
        v::TASKS
    );
    assert!(
        cells
            .iter()
            .any(|c| c.sheet == v::GLOSSARY && c.row > 0 && c.text == v::KEY_TERMS),
        "the Glossary sheet opens with its {} block, below the marking",
        v::KEY_TERMS
    );
    for sheet in &names {
        let top = cells
            .iter()
            .find(|c| &c.sheet == sheet && c.row == 0 && c.col == 0)
            .map(|c| c.text.clone())
            .unwrap_or_default();
        assert_marks(&top, &format!("the first row of the {sheet} sheet"));
    }
}

#[test]
fn a_complete_runs_workbook_carries_no_incomplete_marking() {
    let package = package_from(scan_report(), &client_options()).expect("complete run builds");
    let cells = archive::xlsx_cells(&package.xlsx).expect("the workbook reads");
    assert!(
        !cells.iter().any(|c| c.text.contains("INTERNAL INCOMPLETE")),
        "a complete run's workbook is unchanged"
    );
}

/// The marking row is the operator's warning, not data: every check that reads a sheet's grid
/// reads it as it would without the marking, so the gate's only objection to an internal
/// incomplete package is the incompleteness itself.
#[test]
fn the_gate_reads_a_marked_sheet_as_it_reads_an_unmarked_one() {
    let marked = package_from(two_part_report(), &internal_options()).expect("internal exports");
    let mut complete_internal = scan_report();
    complete_internal.repos.push("acme/billing".to_string());
    let plain = package_from(complete_internal, &internal_options()).expect("complete builds");
    for sheet in [
        crate::xlsx_export::vocabulary::START_HERE,
        crate::xlsx_export::vocabulary::ALL_PROBLEMS,
        crate::xlsx_export::vocabulary::FIX_PLAN,
    ] {
        let grid_marked = archive::xlsx_sheet_grid(&marked.xlsx, sheet).expect("marked sheet");
        let grid_plain = archive::xlsx_sheet_grid(&plain.xlsx, sheet).expect("plain sheet");
        assert_eq!(
            grid_marked.first(),
            grid_plain.first(),
            "the {sheet} sheet's first grid row is its own, not the marking"
        );
    }
}
