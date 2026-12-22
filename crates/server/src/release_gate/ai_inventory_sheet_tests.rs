//! The AI inventory sheet of the client workbook (#465), read from a released package with the
//! gate's own cell reader ([`super::archive::xlsx_cells`]): one row per call site, the same count
//! as the PDF section and the JSON dataset, listed on Start here, absent for a run with no AI use,
//! the model cell worded exactly as the PDF words it, and a path that opens like a formula
//! escaped as the CSV writer escapes it.

use std::collections::BTreeMap;

use camerata_api_types::package_paths::{json_path, DS_AI_INVENTORY};
use serde_json::Value;

use super::archive::{xlsx_cells, XlsxCell};
use super::needs_decision_tests::all_confirmed;
use super::tests::{client_options, scan_report};
use super::*;
use crate::ai_inventory::client_text::tests::{
    ai_run, client_rule_breaks, client_section, no_call_run, run_of,
};
use crate::ai_inventory::client_text::view;
use crate::onboard::ScanReport;
use crate::report_export::{build_report_json, render_data_json, ReviewedReport};
use crate::xlsx_export::vocabulary as v;

/// The plain headers of the sheet, in order, for a run of one repo.
const HEADERS: [&str; 14] = [
    "File",
    "Line",
    "Provider",
    "Library",
    "Model id",
    "Model id status",
    "Prompt kind",
    "Prompt location",
    "Includes input",
    "Tools",
    "Vector stores",
    "Data inputs",
    "Data hints",
    "Not determined",
];

/// The released package of `report` (a stand-in PDF: these tests read the workbook).
fn entries_of(report: ScanReport) -> BTreeMap<String, Vec<u8>> {
    let decisions = all_confirmed(&report);
    let sealed = report.seal();
    let options = client_options();
    let reviewed = ReviewedReport::unreviewed(&sealed, &decisions);
    let json = build_report_json(&reviewed, None, &options);
    let data = render_data_json(&json).expect("data.json renders");
    let package = assemble_package(
        &reviewed,
        None,
        &options,
        "acme-inspection",
        (json, data, b"%PDF-1.7 stand-in".to_vec()),
    )
    .expect("the package assembles");
    let released = release(package).expect("the package clears the gate");
    read_zip_entries(&released.bytes).expect("zip")
}

fn cells_of(entries: &BTreeMap<String, Vec<u8>>) -> Vec<XlsxCell> {
    let (_, xlsx) = entries
        .iter()
        .find(|(name, _)| name.ends_with(".xlsx"))
        .expect("the package has a workbook");
    xlsx_cells(xlsx).expect("the workbook reads")
}

/// The sheet's cells as rows (zero-based row, then column), sheet rows only.
fn sheet(cells: &[XlsxCell], name: &str) -> BTreeMap<usize, BTreeMap<usize, String>> {
    let mut rows: BTreeMap<usize, BTreeMap<usize, String>> = BTreeMap::new();
    for c in cells.iter().filter(|c| c.sheet == name) {
        rows.entry(c.row).or_default().insert(c.col, c.text.clone());
    }
    rows
}

/// The column of `header` on the sheet's header row.
fn col(rows: &BTreeMap<usize, BTreeMap<usize, String>>, header: &str) -> usize {
    rows[&0]
        .iter()
        .find(|(_, text)| text.as_str() == header)
        .map(|(c, _)| *c)
        .unwrap_or_else(|| panic!("{header} in {:?}", rows[&0]))
}

#[test]
fn an_ai_run_workbook_has_the_ai_inventory_sheet_with_one_row_per_call_site() {
    let entries = entries_of(ai_run());
    let rows = sheet(&cells_of(&entries), v::AI_INVENTORY);
    assert!(
        !rows.is_empty(),
        "the workbook has the {} sheet",
        v::AI_INVENTORY
    );
    let section = client_section(&ai_run());
    let headers: Vec<&str> = rows[&0].values().map(String::as_str).collect();
    assert_eq!(&headers[..HEADERS.len()], HEADERS, "{headers:?}");
    assert!(headers.contains(&"Entry id"), "{headers:?}");
    let data_rows = rows.len() - 1;
    assert_eq!(data_rows, section.call_sites.len());
    // The PDF section's count.
    assert_eq!(data_rows, view(&section).rows.len());
    assert!(data_rows >= 4);
}

#[test]
fn start_here_lists_the_ai_inventory_sheet_with_its_row_count() {
    let cells = cells_of(&entries_of(ai_run()));
    let start = sheet(&cells, v::START_HERE);
    let calls = client_section(&ai_run()).call_sites.len();
    let row = start
        .values()
        .find(|r| r.get(&0).is_some_and(|t| t == v::AI_INVENTORY))
        .unwrap_or_else(|| panic!("Start here lists the sheet: {start:?}"));
    assert_eq!(row.get(&2), Some(&calls.to_string()), "{row:?}");
    // In the "What we checked" group, right after Rules checked.
    let order: Vec<&str> = v::SHEETS.iter().map(|s| s.name).collect();
    let at = order
        .iter()
        .position(|n| *n == v::AI_INVENTORY)
        .expect("listed");
    assert_eq!(order[at - 1], v::RULES_CHECKED);
    assert_eq!(
        v::sheet_info(v::AI_INVENTORY).map(|s| s.group),
        Some(v::SheetGroup::WhatWeChecked)
    );
}

#[test]
fn a_run_with_no_ai_use_has_no_ai_inventory_sheet() {
    let cells = cells_of(&entries_of(scan_report()));
    assert!(sheet(&cells, v::AI_INVENTORY).is_empty());
    // The Glossary defines every term of the package, the same in every workbook; no other
    // sheet names one that is not there (Start here lists only the sheets the workbook holds).
    let named: Vec<&XlsxCell> = cells
        .iter()
        .filter(|c| c.sheet != v::GLOSSARY && c.text.contains(v::AI_INVENTORY))
        .collect();
    assert!(named.is_empty(), "{named:?}");
}

#[test]
fn an_ai_library_with_no_call_has_the_sheet_saying_no_call_was_found() {
    let cells = cells_of(&entries_of(no_call_run()));
    let rows = sheet(&cells, v::AI_INVENTORY);
    assert_eq!(
        rows[&1].get(&0).map(String::as_str),
        Some("No call to a model was found.")
    );
    let start = sheet(&cells, v::START_HERE);
    let row = start
        .values()
        .find(|r| r.get(&0).is_some_and(|t| t == v::AI_INVENTORY))
        .expect("Start here lists the sheet");
    assert_eq!(row.get(&2).map(String::as_str), Some("0"));
}

#[test]
fn a_not_determined_model_reads_exactly_as_in_the_pdf() {
    let rows = sheet(&cells_of(&entries_of(ai_run())), v::AI_INVENTORY);
    let section = client_section(&ai_run());
    let pdf = view(&section);
    let (file, model, reasons) = (
        col(&rows, "File"),
        col(&rows, "Model id"),
        col(&rows, "Not determined"),
    );
    let mut compared = 0;
    for (i, site) in section.call_sites.iter().enumerate() {
        let row = &rows[&(i + 1)];
        assert_eq!(row[&file], site.file);
        assert_eq!(row[&model], pdf.rows[i].model, "{}", site.file);
        assert_eq!(
            row.get(&reasons).cloned().unwrap_or_default(),
            pdf.rows[i].not_determined
        );
        if site.model == "not determined" {
            assert_eq!(row[&model], "not determined");
            compared += 1;
        }
    }
    assert!(
        compared >= 1,
        "anti-vacuity: the sample has a not determined model"
    );
}

#[test]
fn the_sheet_rows_are_the_json_dataset_rows() {
    let entries = entries_of(ai_run());
    let rows = sheet(&cells_of(&entries), v::AI_INVENTORY);
    let json: Vec<Value> =
        serde_json::from_slice(&entries[&json_path(DS_AI_INVENTORY)]).expect("rows");
    assert_eq!(rows.len() - 1, json.len());
    let (id, file, line, provider, library) = (
        col(&rows, "Entry id"),
        col(&rows, "File"),
        col(&rows, "Line"),
        col(&rows, "Provider"),
        col(&rows, "Library"),
    );
    for (i, j) in json.iter().enumerate() {
        let row = &rows[&(i + 1)];
        assert_eq!(row[&id], j["entry_id"].as_str().expect("id"));
        assert_eq!(row[&file], j["file"].as_str().expect("file"));
        assert_eq!(row[&line], j["line"].to_string());
        // Each text cell is the CSV's: a value that opens like a formula (a scoped package such as
        // `@acme/sdk`) carries the CSV writer's apostrophe.
        let csv = |key: &str| crate::csv_cell::neutralize(j[key].as_str().expect(key)).into_owned();
        assert_eq!(row[&library], csv("library"), "row {i}");
        assert_eq!(row[&provider], csv("provider"), "row {i}");
    }
}

#[test]
fn a_path_that_opens_like_a_formula_is_escaped() {
    let report = run_of(&[(
        "=cmd/run.js".to_string(),
        crate::ai_inventory::tests::LITERAL_JS.to_string(),
    )]);
    let rows = sheet(&cells_of(&entries_of(report)), v::AI_INVENTORY);
    let file = col(&rows, "File");
    assert_eq!(rows[&1][&file], "'=cmd/run.js");
    for (r, row) in &rows {
        for (c, text) in row {
            assert!(
                !crate::csv_cell::starts_a_formula(text),
                "row {r}, column {c} opens a formula: {text:?}"
            );
        }
    }
}

#[test]
fn every_sheet_string_follows_the_client_text_rules() {
    let mut checked = 0;
    for report in [ai_run(), no_call_run()] {
        let section = client_section(&report);
        let rows = sheet(&cells_of(&entries_of(report)), v::AI_INVENTORY);
        // The client's own words (paths, model ids, library names, entry ids) are quoted as
        // they are; the rules hold for ours.
        let quoted: Vec<String> = section
            .call_sites
            .iter()
            .flat_map(|c| {
                [
                    c.file.clone(),
                    c.model.clone(),
                    c.library.clone(),
                    c.entry_id.clone(),
                ]
            })
            .collect();
        let mut breaks = Vec::new();
        for row in rows.values() {
            for text in row.values() {
                let mut ours = text.clone();
                for q in &quoted {
                    ours = ours.replace(q.as_str(), " ");
                }
                checked += 1;
                for b in client_rule_breaks(&ours) {
                    breaks.push(format!("{b}: {text:?}"));
                }
            }
        }
        assert!(breaks.is_empty(), "{breaks:#?}");
    }
    assert!(checked > 60, "anti-vacuity: {checked} cells");
}
