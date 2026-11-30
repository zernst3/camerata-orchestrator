//! #584 done-when: an export of a saved run made by this build differs from the export the build
//! before the model stages list made of the same run ONLY by the new section.
//!
//! `saved_runs.json` holds two synthetic saved runs (`report.json` as a run folder stores it): an
//! older run with no stage record, and a run whose stages were recorded. `before_export.json` is
//! what the build before #584 (feat/audit-report-export at the merge base of this branch) exported
//! from each, reduced by [`super::export_surfaces::export_surfaces`]. To regenerate it, run that
//! function over the same saved runs on that build.

use serde_json::Value;

use super::export_surfaces::export_surfaces;
use super::{model_stages, ModelStagesJson};
use crate::onboard::ScanReport;
use crate::xlsx_export::vocabulary::{P_MODELS_BY_STAGE, START_HERE};

const SAVED_RUNS: &str =
    include_str!("../../tests/fixtures/model_stages_before_after/saved_runs.json");
const BEFORE_EXPORT: &str =
    include_str!("../../tests/fixtures/model_stages_before_after/before_export.json");

/// The rows the Start here sheet gains: the heading (with the note in column B when there is
/// one), then one row per stage.
fn section_rows(stages: &ModelStagesJson) -> Vec<Value> {
    let mut heading = vec![serde_json::json!(["A", P_MODELS_BY_STAGE])];
    if let Some(note) = &stages.note {
        heading.push(serde_json::json!(["B", note]));
    }
    let mut rows = vec![Value::Array(heading)];
    for stage in &stages.stages {
        rows.push(serde_json::json!([["A", stage.label], ["B", stage.detail]]));
    }
    rows
}

#[test]
fn an_export_before_and_after_the_list_differs_only_by_the_new_section() {
    let saved: Value = serde_json::from_str(SAVED_RUNS).expect("saved runs");
    let before: Value = serde_json::from_str(BEFORE_EXPORT).expect("the before export");
    for name in ["older_run", "recorded_run"] {
        let report: ScanReport =
            serde_json::from_value(saved[name].clone()).expect("the saved run loads");
        let stages = model_stages(&report);
        assert!(!stages.stages.is_empty(), "{name}: the run used models");
        let list = serde_json::to_value(&stages).expect("serializes");
        let mut after = export_surfaces(&report);
        let was = &before[name];

        // The PDF data's cover gains the list; nothing else in the PDF data changes.
        let added = after["pdf"]["cover"]
            .as_object_mut()
            .and_then(|c| c.remove("model_stages"));
        assert_eq!(added.as_ref(), Some(&list), "{name}: the PDF data");
        assert_eq!(after["pdf"], was["pdf"], "{name}: the rest of the PDF data");

        // json/inspection.json's provenance gains the same list; nothing else changes.
        let added = after["inspection"]["provenance"]
            .as_object_mut()
            .and_then(|p| p.remove("model_stages"));
        assert_eq!(added.as_ref(), Some(&list), "{name}: json/inspection.json");
        assert_eq!(
            after["inspection"], was["inspection"],
            "{name}: the rest of json/inspection.json"
        );

        // The workbook's Start here sheet gains the section's rows; every other row and sheet
        // is as it was.
        let sheets = after["workbook"].as_array_mut().expect("sheets");
        let start = sheets
            .iter_mut()
            .find(|s| s["name"] == START_HERE)
            .expect("a Start here sheet");
        let rows = start["rows"].as_array_mut().expect("rows");
        let at = rows
            .iter()
            .position(|r| r[0] == serde_json::json!(["A", P_MODELS_BY_STAGE]))
            .expect("the section heading");
        let want = section_rows(&stages);
        let removed: Vec<Value> = rows.drain(at..at + want.len()).collect();
        assert_eq!(removed, want, "{name}: the section's rows");
        assert_eq!(
            after["workbook"], was["workbook"],
            "{name}: the rest of the workbook"
        );
    }
}
