//! The machine-readable files of a package, finished for the people who script against them.
//!
//! Three jobs, none of which removes a field:
//!
//! * **Numbers and lists beside prose.** A row of `json/inspection.json` and of `json/all-findings.json`
//!   (and the same columns of `csv/all-findings.csv`) carries `citation_urls` as one text with a
//!   line break between the URLs and `est_hours` as a sentence ("1 to 2 days (about 8 to 16
//!   hours)"). Beside them it now carries `citation_url_list`, the URLs as an array, and
//!   `est_hours_min` and `est_hours_max`, the bounds as numbers (null when the effort was never
//!   estimated). The prose fields are unchanged.
//! * **A header row on every CSV.** An empty dataset used to write a header of one empty name
//!   (`""`), which a spreadsheet opens as one blank column. It now writes the dataset's real
//!   column names, so an importer sees the same columns whether or not the inspection found
//!   anything. A dataset with rows keeps the header it has always had.
//!
//! * **No markdown.** The backticks a writer put around code are gone from every text
//!   ([`crate::client_text::without_code_marks`]), as they are from the workbook's cells. The
//!   client's own code keeps its backticks.
//!
//! [`finish`] works on the bytes the workbook builders produced, in the assembly
//! (`release_gate::assemble_package`), so `json/inspection.json`, `json/` and `csv/` are changed the same
//! way and the gate's parity checks still hold them equal.

use std::borrow::Cow;

use anyhow::Context;
use camerata_api_types::package_paths::{
    CSV_DIR, DS_ALL_FINDINGS, DS_CONVENTIONS, DS_COVERAGE, DS_DEPENDENCIES, DS_DEVIATIONS,
    DS_FALSE_POSITIVES, DS_NOT_ASSESSED, DS_RULES_APPLIED, JSON_DIR,
};
use serde_json::{json, Map, Value};

use crate::client_text::without_code_marks;
use crate::release_gate::side_by_side::{side_by_side, Work};
use crate::release_gate::text_style::is_verbatim_code;

/// The rows a FindingRow-shaped dataset holds, and so the datasets that get the added fields.
const FINDING_DATASETS: [&str; 2] = [DS_ALL_FINDINGS, DS_FALSE_POSITIVES];

/// The columns of `all-findings` and `false-positives` (one row shape), in the order the rows
/// write them. A row of a deviation, a convention, a missing convention or a rule that could not be
/// assessed adds its own payload columns at the end.
const FINDING_COLUMNS: [&str; 61] = [
    "severity",
    "headline",
    "repo",
    "path",
    "line",
    "rule_id",
    "category",
    "bucket",
    "disposition_kind",
    "disposition_label",
    "effort",
    "est_hours",
    "est_hours_min",
    "est_hours_max",
    "confidence",
    "needs_review",
    "in_test",
    "provenance",
    "citation_label",
    "citation_urls",
    "citation_url_list",
    "also_matches",
    "status",
    "snippet",
    "detail",
    "fix_specific",
    "fix",
    "fix_type",
    "is_fp",
    "fp_reason",
    "also_locations",
    "flagged_by",
    "site_count",
    "kind",
    "severity_adjustments",
    "carried_from",
    "reviewer_edited",
    "edit_ids",
    "site_id",
    "review_level",
    "group",
    "fix_id",
    "sub_group",
    "sub_group_cause",
    "escalated",
    "merged_into",
    "carried_by",
    "deviating_sites",
    "assessed_sites",
    "convention_option_id",
    "convention_label",
    "standard_source",
    "differs_from_default",
    "following_sites",
    "other_places",
    "open_places",
    "checked_places",
    "observed_options",
    "left_to_client",
    "reason",
    "reason_detail",
];

/// The columns each dataset's CSV carries when it has no rows: the keys its rows write, in the
/// same order. A test holds each list to the rows the builders really write.
pub(crate) fn columns_of(dataset: &str) -> Option<Vec<&'static str>> {
    let columns: &[&str] = match dataset {
        DS_ALL_FINDINGS | DS_FALSE_POSITIVES => return Some(FINDING_COLUMNS.to_vec()),
        DS_DEVIATIONS => &[
            "category",
            "rule_title",
            "rule_id",
            "convention_label",
            "deviating_sites",
            "assessed_sites",
            "worst_severity",
            "locations",
            "recommended_fix",
            "fix_type",
        ],
        DS_CONVENTIONS => &[
            "category",
            "rule_title",
            "rule_id",
            "status",
            "convention_label",
            "patterns_in_use",
            "headline",
            "detail",
            "decision",
            "sites",
            "also_found_at",
        ],
        DS_NOT_ASSESSED => &["rule_title", "rule_id", "why", "headline", "detail"],
        DS_DEPENDENCIES => &[
            "package",
            "path",
            "site_id",
            "review_level",
            "group",
            "fix_id",
            "sub_group",
            "sub_group_cause",
            "escalated",
            "merged_into",
            "carried_by",
            "reviewer_edited",
            "edit_ids",
            "advisory",
            "severity",
            "repo",
            "fixed_version",
            "ownership",
            "action",
            "scope",
            "severity_adjustments",
            "disposition_kind",
            "disposition_label",
        ],
        DS_COVERAGE => &[
            "rule_id",
            "title",
            "category",
            "citation_kind",
            "citation_label",
            "findings_count",
            "result",
            "not_fully_checked",
            "how_checked",
        ],
        DS_RULES_APPLIED => &["rule_id", "chosen", "evidence", "applicable"],
        _ => return None,
    };
    Some(columns.to_vec())
}

/// `citation_urls` (one text, a line break between URLs) as a list.
fn url_list(urls: &str) -> Vec<String> {
    urls.lines()
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(str::to_string)
        .collect()
}

/// The numbers beside a row's prose: `(citation_url_list, est_hours_min, est_hours_max)`.
fn added_values(urls: &str, effort: &str) -> (Value, Value, Value) {
    let bounds =
        crate::report_export::effort_hours_bounds(Some(effort).filter(|e| !e.is_empty())).0;
    (
        json!(url_list(urls)),
        bounds.map_or(Value::Null, |(low, _)| json!(low)),
        bounds.map_or(Value::Null, |(_, high)| json!(high)),
    )
}

/// One row with the added fields put beside the fields they describe. A row that already has
/// them is returned as it is.
fn with_added_fields(row: &Map<String, Value>) -> Map<String, Value> {
    if row.contains_key("citation_url_list") {
        return row.clone();
    }
    let text = |key: &str| row.get(key).and_then(Value::as_str).unwrap_or("");
    let (list, low, high) = added_values(text("citation_urls"), text("effort"));
    let mut out = Map::new();
    for (key, value) in row {
        out.insert(key.clone(), value.clone());
        match key.as_str() {
            "est_hours" => {
                out.insert("est_hours_min".to_string(), low.clone());
                out.insert("est_hours_max".to_string(), high.clone());
            }
            "citation_urls" => {
                out.insert("citation_url_list".to_string(), list.clone());
            }
            _ => {}
        }
    }
    out
}

fn with_added_fields_in_rows(rows: &[Value]) -> Vec<Value> {
    rows.iter()
        .map(|row| match row {
            Value::Object(map) => Value::Object(with_added_fields(map)),
            other => other.clone(),
        })
        .collect()
}

/// `json/inspection.json` with the added fields on every row of its `findings` array.
fn finish_findings_json(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut doc: Value = serde_json::from_slice(bytes).context(concat!(
        camerata_api_types::pkg_inspection_json!(),
        " does not parse"
    ))?;
    if let Some(rows) = doc.get("findings").and_then(Value::as_array) {
        let rows = with_added_fields_in_rows(rows);
        doc["findings"] = Value::Array(rows);
    }
    drop_code_marks(&mut doc);
    Ok(serde_json::to_vec_pretty(&doc)?)
}

/// Take the backticks around code out of every text of `value` but the client's own code
/// ([`crate::release_gate::text_style::is_verbatim_code`]).
fn drop_code_marks(value: &mut Value) {
    match value {
        Value::String(s) => {
            if let Cow::Owned(plain) = without_code_marks(s) {
                *s = plain;
            }
        }
        Value::Array(items) => items.iter_mut().for_each(drop_code_marks),
        Value::Object(map) => map
            .iter_mut()
            .filter(|(key, _)| !is_verbatim_code(key))
            .for_each(|(_, item)| drop_code_marks(item)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

/// [`drop_code_marks`] for a CSV cell: a nested list or object is JSON text.
fn cell_without_code_marks(column: &str, cell: &str) -> String {
    if is_verbatim_code(column) || !cell.contains('`') {
        return cell.to_string();
    }
    if cell.starts_with(['[', '{']) {
        if let Ok(mut nested) = serde_json::from_str::<Value>(cell) {
            drop_code_marks(&mut nested);
            return csv_cell(&nested);
        }
    }
    without_code_marks(cell).into_owned()
}

/// A dataset's JSON without backticks around code.
fn json_without_code_marks(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut value: Value = serde_json::from_slice(bytes).context("a dataset does not parse")?;
    drop_code_marks(&mut value);
    Ok(serde_json::to_vec_pretty(&value)?)
}

/// A dataset's CSV without backticks around code.
fn csv_without_code_marks(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let headers = reader
        .headers()
        .context("a dataset CSV has no header")?
        .clone();
    let mut writer = csv::WriterBuilder::new()
        .flexible(true)
        .from_writer(Vec::new());
    writer.write_record(&headers)?;
    for record in reader.records() {
        let record = record.context("a dataset CSV row is unreadable")?;
        let cells: Vec<String> = record
            .iter()
            .enumerate()
            .map(|(i, cell)| cell_without_code_marks(headers.get(i).unwrap_or(""), cell))
            .collect();
        writer.write_record(crate::csv_cell::safe_record(&cells))?;
    }
    Ok(writer.into_inner()?)
}

/// A dataset's JSON with the added fields on every row.
fn finish_json(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let value: Value = serde_json::from_slice(bytes).context("a dataset does not parse")?;
    let rows = value.as_array().cloned().unwrap_or_default();
    Ok(serde_json::to_vec_pretty(&with_added_fields_in_rows(
        &rows,
    ))?)
}

/// The CSV cell of a JSON value, as the dataset writer renders it: text as it is, null as empty, a
/// nested list or object as compact JSON.
fn csv_cell(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// A dataset's CSV with the added columns beside the ones they describe.
fn finish_csv_rows(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let headers = reader
        .headers()
        .context("a dataset CSV has no header")?
        .clone();
    if headers.iter().any(|h| h == "citation_url_list") {
        return Ok(bytes.to_vec());
    }
    let index_of = |name: &str| headers.iter().position(|h| h == name);
    let (urls_at, effort_at) = (index_of("citation_urls"), index_of("effort"));
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    let mut new_headers: Vec<String> = Vec::new();
    for h in headers.iter() {
        new_headers.push(h.to_string());
        match h {
            "est_hours" => {
                new_headers.push("est_hours_min".to_string());
                new_headers.push("est_hours_max".to_string());
            }
            "citation_urls" => new_headers.push("citation_url_list".to_string()),
            _ => {}
        }
    }
    writer.write_record(&new_headers)?;
    for record in reader.records() {
        let record = record.context("a dataset CSV row is unreadable")?;
        let cell = |at: Option<usize>| at.and_then(|i| record.get(i)).unwrap_or("");
        let (list, low, high) = added_values(cell(urls_at), cell(effort_at));
        let mut out: Vec<String> = Vec::new();
        for (i, value) in record.iter().enumerate() {
            out.push(value.to_string());
            match headers.get(i) {
                Some("est_hours") => {
                    out.push(csv_cell(&low));
                    out.push(csv_cell(&high));
                }
                Some("citation_urls") => out.push(csv_cell(&list)),
                _ => {}
            }
        }
        writer.write_record(crate::csv_cell::safe_record(&out))?;
    }
    Ok(writer.into_inner()?)
}

/// Whether `bytes` is the CSV of a dataset with no rows: no record and a header of one empty name.
fn is_headerless_empty_csv(bytes: &[u8]) -> bool {
    let mut reader = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    let Ok(headers) = reader.headers() else {
        return false;
    };
    headers.len() == 1
        && headers.get(0).is_some_and(str::is_empty)
        && reader.records().next().is_none()
}

/// The CSV of an empty dataset with its columns as the header row.
fn header_only_csv(columns: &[&str]) -> anyhow::Result<Vec<u8>> {
    let mut writer = csv::WriterBuilder::new().from_writer(Vec::new());
    writer.write_record(columns)?;
    Ok(writer.into_inner()?)
}

/// The dataset a `csv/` or `json/` path names (`csv/all-findings.csv` is `all-findings`).
fn dataset_of(path: &str) -> Option<&str> {
    path.strip_prefix(CSV_DIR)
        .and_then(|p| p.strip_suffix(".csv"))
        .or_else(|| {
            path.strip_prefix(JSON_DIR)
                .and_then(|p| p.strip_suffix(".json"))
        })
}

/// Finish the machine-readable files of a package: the added fields on `json/inspection.json` and on the
/// finding datasets (JSON and CSV alike), and a header row on every empty CSV.
pub fn finish(
    findings_json: &mut Vec<u8>,
    datasets: &mut [(String, Vec<u8>)],
) -> anyhow::Result<()> {
    let mut files: Vec<Work<'_, anyhow::Result<()>>> = vec![Box::new(|| {
        *findings_json = finish_findings_json(findings_json)?;
        Ok(())
    })];
    for (path, bytes) in datasets.iter_mut() {
        files.push(Box::new(|| finish_dataset(path, bytes)));
    }
    side_by_side(files).into_iter().collect()
}

/// [`finish`] for the dataset at `path`. Each file is finished from its own bytes alone.
fn finish_dataset(path: &str, bytes: &mut Vec<u8>) -> anyhow::Result<()> {
    let Some(dataset) = dataset_of(path) else {
        return Ok(());
    };
    let is_finding_rows = FINDING_DATASETS.contains(&dataset);
    if path.starts_with(JSON_DIR) && is_finding_rows {
        *bytes = finish_json(bytes)?;
    } else if path.starts_with(CSV_DIR) {
        if is_headerless_empty_csv(bytes) {
            if let Some(columns) = columns_of(dataset) {
                *bytes = header_only_csv(&columns)?;
            }
        } else if is_finding_rows {
            *bytes = finish_csv_rows(bytes)?;
        }
    }
    // A file without a backtick stays byte for byte what its builder wrote.
    if bytes.contains(&b'`') {
        *bytes = if path.starts_with(JSON_DIR) {
            json_without_code_marks(bytes)?
        } else {
            csv_without_code_marks(bytes)?
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests;
