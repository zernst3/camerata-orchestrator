//! The gate's consistency checks (docs/design/2026-10-20_machine-readable-exports.md gates 1, 2,
//! 4, 6 and 7, and the PDF/`json/inspection.json` row identity): the comparison logic lives HERE, in
//! production, and the export tests call these same functions and assert on what they return.
//! A test that re-implemented a comparison would be testing its own copy.

use camerata_api_types::package_paths::{
    csv_path, json_path, ALL_FINDINGS_CSV, ALL_FINDINGS_JSON, DECISIONS_JSON, DEVIATIONS_JSON,
    FALSE_POSITIVES_JSON, INSPECTION_JSON, MANIFEST_JSON, README_TXT,
};
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::report::Problem;
use crate::report_export::AuditReportJson;
use crate::xlsx_export::{FindingsExport, DATASETS};

const DATASET_SET: &str = "dataset set";
const DATASET_PARITY: &str = "dataset parity";

type Entries = BTreeMap<String, Vec<u8>>;

fn problem(file: &str, location: &str, message: impl AsRef<str>) -> Problem {
    Problem::new(file, location, message, None)
}

/// The filename stem of a package: the one top-level `*.pdf` member's name.
pub fn package_stem(entries: &Entries) -> Option<String> {
    let mut pdfs = entries
        .keys()
        .filter(|n| !n.contains('/') && n.ends_with(".pdf"));
    let first = pdfs.next()?;
    if pdfs.next().is_some() {
        return None;
    }
    first.strip_suffix(".pdf").map(str::to_string)
}

// ---- dataset set (gate 4) -----------------------------------------------------------------

/// Exactly the promised files and datasets: the PDF (starts `%PDF-`), the workbook (a zip with a
/// shared-strings table), `json/inspection.json`, `README.txt`, `manifest.json`, and exactly the eight
/// `csv/*.csv` and `json/*.json` datasets. Nothing missing, nothing extra.
pub fn dataset_set_problems(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(stem) = package_stem(entries) else {
        problems.push(problem(
            "(package)",
            DATASET_SET,
            "the package must contain exactly one top-level PDF",
        ));
        return problems;
    };
    let mut expected: BTreeSet<String> = BTreeSet::new();
    let pdf = camerata_api_types::package_paths::pdf_name(&stem);
    let xlsx = camerata_api_types::package_paths::workbook_name(&stem);
    expected.insert(pdf.clone());
    expected.insert(xlsx.clone());
    for fixed in [INSPECTION_JSON, DECISIONS_JSON, README_TXT, MANIFEST_JSON] {
        expected.insert(fixed.to_string());
    }
    for dataset in DATASETS {
        expected.insert(csv_path(dataset));
        expected.insert(json_path(dataset));
    }
    // The ticket file is a CSV with no JSON sibling (one ticket per sub-group, for an importer).
    expected.insert(crate::xlsx_export::tickets::TICKETS_CSV.to_string());
    // The triage log is the operator's file and is never in a client package, so it is not
    // allowed here: `csv/triage-log.csv` is an unexpected file like any other.
    let allowed = expected.clone();
    for name in &expected {
        if !entries.contains_key(name) {
            problems.push(problem(name, DATASET_SET, "a promised file is missing"));
        }
    }
    for name in entries.keys() {
        if !allowed.contains(name) {
            problems.push(problem(
                name,
                DATASET_SET,
                "an unexpected file is in the package",
            ));
        }
    }
    if let Some(bytes) = entries.get(&pdf) {
        if !bytes.starts_with(b"%PDF-") {
            problems.push(problem(
                &pdf,
                DATASET_SET,
                "the PDF does not start with %PDF-",
            ));
        }
    }
    if let Some(bytes) = entries.get(&xlsx) {
        if super::archive::xlsx_strings(bytes).is_err() {
            problems.push(problem(
                &xlsx,
                DATASET_SET,
                "the workbook is not a zip with a shared-strings table",
            ));
        }
        if super::archive::xlsx_sheet_names(bytes).is_ok_and(|names| {
            names
                .iter()
                .any(|n| n == crate::xlsx_export::triage_log::TRIAGE_LOG_SHEET)
        }) {
            problems.push(problem(
                &xlsx,
                DATASET_SET,
                "the workbook has a Triage Log sheet; the triage log is the operator's file and is never in the client package",
            ));
        }
    }
    for fixed in [INSPECTION_JSON, DECISIONS_JSON, README_TXT, MANIFEST_JSON] {
        if entries.get(fixed).is_some_and(Vec::is_empty) {
            problems.push(problem(fixed, DATASET_SET, "the file is empty"));
        }
    }
    for dataset in DATASETS {
        let json = json_path(dataset);
        if entries.get(&json).is_some_and(Vec::is_empty) {
            problems.push(problem(&json, DATASET_SET, "the file is empty"));
        }
    }
    problems
}

// ---- dataset parity (gates 1 and 2) ---------------------------------------------------------

fn rows_of(bytes: &[u8]) -> Result<Vec<Value>, String> {
    match serde_json::from_slice::<Value>(bytes) {
        Ok(Value::Array(rows)) => Ok(rows),
        Ok(_) => Err("the dataset JSON is not an array of rows".to_string()),
        Err(e) => Err(format!("the dataset JSON does not parse: {e}")),
    }
}

/// A JSON value as one CSV cell: string as is, number/bool as text, `null` or absent as empty,
/// `framework_references` as its labels joined with "; " (#488), any other nested array/object
/// as compact JSON.
fn cell_text(row: &Value, key: &str) -> String {
    match row.get(key) {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        // #488: a finding's framework references are their labels, joined, as the writer puts them.
        Some(other) if key == crate::framework_refs::FIELD => {
            crate::framework_refs::csv_cell(other)
                .unwrap_or_else(|| serde_json::to_string(other).unwrap_or_default())
        }
        Some(other) => serde_json::to_string(other).unwrap_or_default(),
    }
}

fn union_of_keys(rows: &[Value]) -> BTreeSet<String> {
    rows.iter()
        .filter_map(Value::as_object)
        .flat_map(|object| object.keys().cloned())
        .collect()
}

/// One dataset's CSV against its JSON rows: the same row count, a header that is exactly the
/// union of the JSON rows' keys, and every cell equal to its JSON value under the documented
/// flattening. Parsed with the `csv` crate, so a quoting bug shows up as a different row or
/// column count.
pub fn compare_csv_to_json(dataset: &str, csv_bytes: &[u8], json_bytes: &[u8]) -> Vec<Problem> {
    let file = csv_path(dataset);
    let mut problems = Vec::new();
    let rows = match rows_of(json_bytes) {
        Ok(rows) => rows,
        Err(e) => {
            problems.push(problem(&json_path(dataset), DATASET_PARITY, e));
            return problems;
        }
    };
    let mut reader = csv::ReaderBuilder::new()
        .flexible(false)
        .from_reader(csv_bytes);
    let headers: Vec<String> = match reader.headers() {
        Ok(h) => h.iter().map(String::from).collect(),
        Err(e) => {
            problems.push(problem(
                &file,
                DATASET_PARITY,
                format!("the CSV header is unreadable: {e}"),
            ));
            return problems;
        }
    };
    let mut records: Vec<csv::StringRecord> = Vec::new();
    for (i, record) in reader.records().enumerate() {
        match record {
            Ok(r) => records.push(r),
            Err(e) => {
                problems.push(problem(
                    &file,
                    &format!("row {}", i + 1),
                    format!("the CSV row is unreadable: {e}"),
                ));
                return problems;
            }
        }
    }
    if records.len() != rows.len() {
        problems.push(problem(
            &file,
            DATASET_PARITY,
            format!(
                "the CSV has {} rows and the JSON has {}",
                records.len(),
                rows.len()
            ),
        ));
        return problems;
    }
    if rows.is_empty() {
        return problems;
    }
    let json_keys = union_of_keys(&rows);
    let csv_keys: BTreeSet<String> = headers.iter().cloned().collect();
    if csv_keys != json_keys || headers.len() != csv_keys.len() {
        problems.push(problem(
            &file,
            "header",
            "the CSV columns are not exactly the union of the JSON row keys",
        ));
        return problems;
    }
    for (i, (record, row)) in records.iter().zip(&rows).enumerate() {
        for (c, header) in headers.iter().enumerate() {
            // The CSV is the JSON's cells with a formula leader neutralized (`csv_cell`).
            if record.get(c).unwrap_or("") != crate::csv_cell::neutralize(&cell_text(row, header)) {
                problems.push(problem(
                    &file,
                    &format!("row {}, column {header:?}", i + 1),
                    "the cell differs between the CSV and the JSON",
                ));
            }
        }
    }
    problems
}

/// Every CSV member of the package: no cell opens with a character a spreadsheet runs as a
/// formula (`=`, `+`, `-`, `@`, a tab or a carriage return) unless the writer put the apostrophe
/// in front ([`crate::csv_cell`]). Header cells are read too. Names the file and the row (the
/// header is row 0) and column, never the cell's text.
pub fn csv_formula_problems(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (name, bytes) in entries.iter().filter(|(n, _)| n.ends_with(".csv")) {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .has_headers(false)
            .from_reader(bytes.as_slice());
        for (i, record) in reader.records().enumerate() {
            // An unreadable row is the parity check's to report.
            let Ok(record) = record else { break };
            for (c, cell) in record.iter().enumerate() {
                if crate::csv_cell::starts_a_formula(cell) {
                    problems.push(problem(
                        name,
                        &format!("row {i}, column {}", c + 1),
                        "a cell opens with a character a spreadsheet runs as a formula, with no \
                         apostrophe in front of it",
                    ));
                }
            }
        }
    }
    problems
}

/// Every dataset's CSV against its JSON, and `json/inspection.json`'s `findings` array against
/// `json/all-findings.json` (gate 1). Files missing from `entries` are the dataset-set check's
/// to report, not this one's.
pub fn dataset_parity_problems(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    for dataset in DATASETS {
        let (Some(csv), Some(json)) = (
            entries.get(&csv_path(dataset)),
            entries.get(&json_path(dataset)),
        ) else {
            continue;
        };
        problems.extend(compare_csv_to_json(dataset, csv, json));
    }
    if let (Some(findings), Some(all)) =
        (entries.get(INSPECTION_JSON), entries.get(ALL_FINDINGS_JSON))
    {
        match (serde_json::from_slice::<Value>(findings), rows_of(all)) {
            (Ok(doc), Ok(all_rows)) => {
                let findings_rows = doc
                    .get("findings")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if findings_rows != all_rows {
                    let at = findings_rows
                        .iter()
                        .zip(&all_rows)
                        .position(|(a, b)| a != b)
                        .unwrap_or_else(|| findings_rows.len().min(all_rows.len()));
                    problems.push(problem(
                        INSPECTION_JSON,
                        &format!("findings[{at}]"),
                        concat!(
                            camerata_api_types::pkg_inspection_json!(),
                            " disagrees with ",
                            camerata_api_types::pkg_all_findings_json!()
                        ),
                    ));
                }
            }
            _ => problems.push(problem(
                INSPECTION_JSON,
                DATASET_PARITY,
                concat!(
                    camerata_api_types::pkg_inspection_json!(),
                    " or ",
                    camerata_api_types::pkg_all_findings_json!(),
                    " does not parse"
                ),
            )),
        }
    }
    problems.extend(fix_label_problems(entries));
    problems
}

/// The only labels a fix carries in a client file (D8): empty (the row has no fix text), or one of
/// the two the exporters write. Anything else, or a row with fix text and no label, is a defect
/// of the exporter, so the gate refuses the package.
fn fix_label_is_valid(row: &Value) -> bool {
    let label = cell_text(row, "fix_type");
    let has_fix = !cell_text(row, "fix").is_empty() || !cell_text(row, "fix_specific").is_empty();
    match label.as_str() {
        crate::report_export::TAILORED_FIX_LABEL => !cell_text(row, "fix_specific").is_empty(),
        crate::report_export::STANDARD_FIX_LABEL => has_fix,
        "" => !has_fix,
        _ => false,
    }
}

/// Every fix in `json/inspection.json`, `json/all-findings.json` and `json/deviations.json` is labelled,
/// and labelled with one of the two client labels. The CSVs are the same rows by the parity check
/// above, so a label missing from a CSV already shows there as a column or cell difference.
fn fix_label_problems(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut check = |file: &str, rows: Vec<Value>, location: &dyn Fn(usize) -> String| {
        for (i, row) in rows.iter().enumerate() {
            if row.get("fix_type").is_none() {
                problems.push(problem(
                    file,
                    &location(i),
                    "a row has no fix_type field, so its fix is not labelled",
                ));
            } else if !fix_label_is_valid(row) {
                problems.push(problem(
                    file,
                    &location(i),
                    "the fix_type of a row is not Tailored fix or Standard fix, or does not match the fix the row carries",
                ));
            }
        }
    };
    if let Some(Ok(doc)) = entries
        .get(INSPECTION_JSON)
        .map(|b| serde_json::from_slice::<Value>(b))
    {
        let rows = doc
            .get("findings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        check(INSPECTION_JSON, rows, &|i| format!("findings[{i}]"));
    }
    for file in [ALL_FINDINGS_JSON, DEVIATIONS_JSON] {
        if let Some(Ok(rows)) = entries.get(file).map(|b| rows_of(b)) {
            // A deviations row carries its fix as `recommended_fix`; read it under the same name.
            // A deviations row without that key is not a group row, so it has no fix to label.
            let rows: Vec<Value> = rows
                .into_iter()
                .filter_map(|mut row| {
                    if file == DEVIATIONS_JSON {
                        let fix = row.get("recommended_fix").cloned()?;
                        row["fix"] = fix;
                    }
                    Some(row)
                })
                .collect();
            check(file, rows, &|i| format!("row {}", i + 1));
        }
    }
    problems
}

// ---- row parity (req_d1) ----------------------------------------------------------------------

type RowId = (String, String, String, usize);

/// The identity set `(rule_id, repo, path, line)` of every row the PDF renders (all six matrix
/// buckets) must equal `json/inspection.json`'s. A row in one and not the other is named by its rule
/// and location (never its text).
pub fn row_parity(report: &AuditReportJson, findings: &FindingsExport) -> Vec<Problem> {
    let mut pdf: BTreeSet<RowId> = BTreeSet::new();
    for bucket in [
        &report.matrix.do_now,
        &report.matrix.do_next,
        &report.matrix.plan,
        &report.matrix.accepted,
        &report.matrix.informational,
        &report.matrix.held,
    ] {
        for f in bucket {
            pdf.insert((f.rule_id.clone(), f.repo.clone(), f.path.clone(), f.line));
        }
    }
    let value = serde_json::to_value(findings).unwrap_or(Value::Null);
    let mut json: BTreeSet<RowId> = BTreeSet::new();
    for row in value
        .get("findings")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        json.insert((
            row["rule_id"].as_str().unwrap_or_default().to_string(),
            row["repo"].as_str().unwrap_or_default().to_string(),
            row["path"].as_str().unwrap_or_default().to_string(),
            usize::try_from(row["line"].as_u64().unwrap_or_default()).unwrap_or_default(),
        ));
    }
    let describe = |(rule, _repo, path, line): &RowId| format!("{rule} at {path}:{line}");
    let mut problems = Vec::new();
    for row in pdf.difference(&json) {
        problems.push(problem(
            INSPECTION_JSON,
            &describe(row),
            concat!(
                "a row the PDF renders is missing from ",
                camerata_api_types::pkg_inspection_json!()
            ),
        ));
    }
    for row in json.difference(&pdf) {
        problems.push(problem(
            "PDF data",
            &describe(row),
            concat!(
                "a row in ",
                camerata_api_types::pkg_inspection_json!(),
                " is missing from the PDF"
            ),
        ));
    }
    problems
}

// ---- severity and kind counts (22d) ------------------------------------------------------------

const COUNTS: &str = "severity and kind counts";

/// Rows counted by `(severity, kind tag)`.
type Tally = BTreeMap<(String, String), usize>;

/// The four severity columns the summaries print (PDF cover, workbook Index): anything that is
/// not critical, high or medium is counted as low, exactly as both summaries count it.
fn severity_bucket(severity: &str) -> &'static str {
    match severity {
        "critical" => "critical",
        "high" => "high",
        "medium" => "medium",
        _ => "low",
    }
}

fn by_severity_bucket(tally: &Tally) -> BTreeMap<&'static str, usize> {
    let mut out: BTreeMap<&'static str, usize> = ["critical", "high", "medium", "low"]
        .iter()
        .map(|s| (*s, 0))
        .collect();
    for ((severity, _), n) in tally {
        *out.entry(severity_bucket(severity)).or_insert(0) += n;
    }
    out
}

fn by_kind(tally: &Tally) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for ((_, kind), n) in tally {
        *out.entry(kind.clone()).or_insert(0) += n;
    }
    out
}

/// Every `(severity, kind)` cell where `got` differs from `want`, one problem each, named by the
/// cell and both counts (never row text).
fn tally_differences(file: &str, what: &str, want: &Tally, got: &Tally) -> Vec<Problem> {
    tally_differences_against(file, what, ALL_FINDINGS_JSON, want, got)
}

/// [`tally_differences`] against a reference other than `json/all-findings.json`, named in the
/// message.
fn tally_differences_against(
    file: &str,
    what: &str,
    reference: &str,
    want: &Tally,
    got: &Tally,
) -> Vec<Problem> {
    let keys: BTreeSet<&(String, String)> = want.keys().chain(got.keys()).collect();
    keys.into_iter()
        .filter_map(|key| {
            let (w, g) = (
                want.get(key).copied().unwrap_or(0),
                got.get(key).copied().unwrap_or(0),
            );
            (w != g).then(|| {
                problem(
                    file,
                    &format!("severity {}, kind {}", key.0, key.1),
                    format!("{what} has {g} rows here and {reference} has {w}"),
                )
            })
        })
        .collect()
}

/// `json/all-findings.json` by `(severity, kind)`: the reference every other artifact is held to.
fn json_tally(entries: &Entries) -> Option<Result<Tally, Problem>> {
    let bytes = entries.get(ALL_FINDINGS_JSON)?;
    Some(
        rows_of(bytes)
            .map(|rows| {
                let mut tally = Tally::new();
                for row in rows {
                    *tally
                        .entry((cell_text(&row, "severity"), cell_text(&row, "kind")))
                        .or_insert(0) += 1;
                }
                tally
            })
            .map_err(|e| problem(ALL_FINDINGS_JSON, COUNTS, e)),
    )
}

/// `json/all-findings.json` by `(severity, kind)` for the rows of `kinds`, one row for each place:
/// the first row at a (repo, file, line) heads it, as it does on the All problems sheet, so the
/// sheet is held to the places and not to the rows behind them.
fn places_tally(entries: &Entries, kinds: &[&str]) -> Tally {
    let mut tally = Tally::new();
    let Some(rows) = entries
        .get(ALL_FINDINGS_JSON)
        .and_then(|bytes| rows_of(bytes).ok())
    else {
        return tally;
    };
    // Each place: the row that carries the others heads it (the first row there when none does),
    // at the worst severity of any row at the place, as the All problems sheet prints it.
    let mut places: BTreeMap<(String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for row in &rows {
        if !kinds.contains(&cell_text(row, "kind").as_str()) {
            continue;
        }
        places
            .entry(super::counts_check::place_key_of(row))
            .or_default()
            .push(row);
    }
    let severity_slot = |s: &str| match s {
        "critical" => 0,
        "high" => 1,
        "medium" => 2,
        _ => 3,
    };
    for members in places.values() {
        let ids: BTreeSet<String> = members
            .iter()
            .map(|m| cell_text(m, "carried_by"))
            .filter(|id| !id.is_empty())
            .collect();
        let head = members
            .iter()
            .find(|m| ids.contains(&cell_text(m, "site_id")))
            .unwrap_or(&members[0]);
        // The head first, then the rest in file order: on a tie (`low` and `info` share a rank)
        // the head's own word stands, as on the sheet.
        let worst = std::iter::once(head)
            .chain(members.iter().filter(|m| !std::ptr::eq(*m, head)))
            .map(|m| cell_text(m, "severity"))
            .min_by_key(|s| severity_slot(s))
            .unwrap_or_default();
        // The place is as actionable as its worst kind: a defect over a departure.
        let kind = if members.iter().any(|m| cell_text(m, "kind") == "defect") {
            "defect".to_string()
        } else {
            cell_text(head, "kind")
        };
        *tally.entry((worst, kind)).or_insert(0) += 1;
    }
    tally
}

/// `csv/all-findings.csv` by `(severity, kind)`, located by header name.
fn csv_tally(bytes: &[u8]) -> Result<Tally, String> {
    let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    // A table with no rows is written with no columns either (the header is the union of the
    // rows' keys), so there is nothing to locate: it tallies as empty, and the JSON's rows are
    // then held against that.
    if headers.iter().all(str::is_empty) && reader.records().next().is_none() {
        return Ok(Tally::new());
    }
    let col = |name: &str| {
        headers
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("the CSV has no {name:?} column"))
    };
    let (sev, kind) = (col("severity")?, col("kind")?);
    let mut tally = Tally::new();
    for record in reader.records() {
        let record = record.map_err(|e| e.to_string())?;
        let key = (
            record.get(sev).unwrap_or("").to_string(),
            record.get(kind).unwrap_or("").to_string(),
        );
        *tally.entry(key).or_insert(0) += 1;
    }
    Ok(tally)
}

/// The workbook's All problems sheet by `(severity, kind)` (its Severity cells are title-cased
/// for the reader; compared lower-cased).
fn workbook_rows_tally(xlsx: &[u8]) -> Result<Tally, String> {
    use crate::xlsx_export::vocabulary as v;
    let grid = super::archive::xlsx_sheet_grid(xlsx, v::ALL_PROBLEMS)?;
    let header = grid
        .first()
        .ok_or_else(|| format!("the {} sheet is empty", v::ALL_PROBLEMS))?;
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("the {} sheet has no {name:?} column", v::ALL_PROBLEMS))
    };
    let (sev, kind) = (col(v::H_SEVERITY)?, col(v::H_KIND)?);
    let mut tally = Tally::new();
    for row in grid.iter().skip(1) {
        let cell = |c: usize| row.get(c).map(String::as_str).unwrap_or("");
        // The note on an empty sheet sits in the first column with no Severity beside it.
        if cell(sev).is_empty() && cell(kind).is_empty() {
            continue;
        }
        *tally
            .entry((cell(sev).to_lowercase(), cell(kind).to_string()))
            .or_insert(0) += 1;
    }
    Ok(tally)
}

/// The Your conventions sheet's rows by kind, read from the How consistently cell (the sheet
/// prints no kind tag in its plain columns). A cell with neither known wording counts under
/// `"unrecognised status"`, so an edited cell shows up as a disagreement instead of vanishing.
fn conventions_sheet_tally(xlsx: &[u8]) -> Result<BTreeMap<String, usize>, String> {
    use crate::xlsx_export::vocabulary as v;
    let grid = super::archive::xlsx_sheet_grid(xlsx, v::YOUR_CONVENTIONS)?;
    let header = grid
        .first()
        .ok_or_else(|| format!("the {} sheet is empty", v::YOUR_CONVENTIONS))?;
    let status = header
        .iter()
        .position(|h| h == v::H_HOW_CONSISTENTLY)
        .ok_or_else(|| {
            format!(
                "the {} sheet has no {:?} column",
                v::YOUR_CONVENTIONS,
                v::H_HOW_CONSISTENTLY
            )
        })?;
    let mut tally = BTreeMap::new();
    for row in grid.iter().skip(1) {
        // The note on an empty sheet sits in the first column with no status beside it.
        let cell = row.get(status).map(String::as_str).unwrap_or("");
        if cell.is_empty() {
            continue;
        }
        let kind = if cell == crate::xlsx_export::CONVENTION_STATUS_FOLLOWED
            || cell == crate::xlsx_export::CONVENTION_STATUS_FOLLOWED_MOSTLY
            || cell == crate::xlsx_export::CONVENTION_STATUS_SET_BY_REVIEWER
        {
            "convention_observed"
        } else if cell == crate::xlsx_export::CONVENTION_STATUS_NONE_ADOPTED
            || cell == crate::xlsx_export::CONVENTION_STATUS_OPEN_QUESTION
        {
            "no_convention"
        } else {
            "unrecognised status"
        };
        *tally.entry(kind.to_string()).or_insert(0) += 1;
    }
    Ok(tally)
}

/// How many rows the Not checked sheet lists as "Rule could not be completed": its
/// `not_assessed` rows.
fn not_checked_sheet_not_assessed(xlsx: &[u8]) -> Result<usize, String> {
    use crate::xlsx_export::vocabulary as v;
    let grid = super::archive::xlsx_sheet_grid(xlsx, v::NOT_CHECKED)?;
    let Some(gap) = grid
        .first()
        .and_then(|header| header.iter().position(|h| h == v::H_GAP))
    else {
        return Ok(0);
    };
    Ok(grid
        .iter()
        .skip(1)
        .filter(|row| {
            row.get(gap)
                .is_some_and(|c| c == v::GAP_RULE_COULD_NOT_COMPLETE)
        })
        .count())
}

/// Start here's summaries: the row count it states for each sheet, and the scorecard's Total row
/// per severity column.
type StartSummary = (BTreeMap<String, usize>, BTreeMap<&'static str, usize>);

fn workbook_start_summary(xlsx: &[u8]) -> Result<StartSummary, String> {
    use crate::xlsx_export::vocabulary as v;
    let grid = super::archive::xlsx_sheet_grid(xlsx, v::START_HERE)?;
    let number = |row: &Vec<String>, c: usize| -> usize {
        row.get(c)
            .and_then(|t| t.parse::<f64>().ok())
            .map_or(0, |n| n as usize)
    };
    let mut sheet_counts = BTreeMap::new();
    for sheet in [v::ALL_PROBLEMS, v::YOUR_CONVENTIONS] {
        let count = grid
            .iter()
            .find(|row| row.first().is_some_and(|c| c == sheet))
            .map_or(0, |row| number(row, 2));
        sheet_counts.insert(sheet.to_string(), count);
    }
    let header_at = grid
        .iter()
        .position(|row| {
            row.first().is_some_and(|c| c == v::H_AREA) && row.get(5).is_some_and(|c| c == "Total")
        })
        .ok_or("Start here has no scorecard")?;
    let total_row = grid
        .iter()
        .skip(header_at + 1)
        .find(|row| row.first().is_some_and(|c| c == "Total"))
        .ok_or("the Start here scorecard has no Total row")?;
    let severities = ["critical", "high", "medium", "low"]
        .into_iter()
        .enumerate()
        .map(|(i, s)| (s, number(total_row, i + 1)))
        .collect();
    Ok((sheet_counts, severities))
}

/// 22d, over the archive: the CSV, the workbook's All problems rows, the Your conventions and
/// Not checked sheets' rows (by kind) and Start here's summaries agree with
/// `json/all-findings.json` by severity AND kind, not only in total.
/// Missing files are the dataset-set check's to report.
pub fn count_reconciliation_problems(entries: &Entries) -> Vec<Problem> {
    use crate::xlsx_export::vocabulary as v;
    let json = match json_tally(entries) {
        None => return Vec::new(),
        Some(Err(p)) => return vec![p],
        Some(Ok(tally)) => tally,
    };
    let mut problems = Vec::new();
    if let Some(csv) = entries.get(ALL_FINDINGS_CSV) {
        match csv_tally(csv) {
            Ok(tally) => problems.extend(tally_differences(
                ALL_FINDINGS_CSV,
                "the CSV",
                &json,
                &tally,
            )),
            Err(e) => problems.push(problem(ALL_FINDINGS_CSV, COUNTS, e)),
        }
    }
    let Some(stem) = package_stem(entries) else {
        return problems;
    };
    let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&xlsx_name) else {
        return problems;
    };
    let sheet_kinds = crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS;
    // All problems lists one row for each place (the row that heads the rows at that place), so the
    // reference is the JSON rows of those kinds collapsed to their places the same way.
    let json_for_sheet: Tally = places_tally(entries, &sheet_kinds);
    match workbook_rows_tally(xlsx) {
        Ok(tally) => problems.extend(tally_differences(
            &xlsx_name,
            "the All problems sheet",
            &json_for_sheet,
            &tally,
        )),
        Err(e) => problems.push(problem(&xlsx_name, COUNTS, e)),
    }
    // Your conventions and Not checked hold the other three kinds, grouped by sheet rather than
    // by severity, so their rows are tallied by kind against the same JSON rows. (Start here's
    // summaries below count from the report, so they cannot see a row dropped from a sheet.)
    let json_kinds = by_kind(&json);
    let mut listed_rows: Vec<(&str, String, usize)> = Vec::new();
    match conventions_sheet_tally(xlsx) {
        Ok(listed) => {
            for kind in ["convention_observed", "no_convention"] {
                let n = listed.get(kind).copied().unwrap_or(0);
                listed_rows.push((v::YOUR_CONVENTIONS, kind.to_string(), n));
            }
            if let Some(n) = listed.get("unrecognised status") {
                listed_rows.push((v::YOUR_CONVENTIONS, "unrecognised status".to_string(), *n));
            }
        }
        Err(e) => problems.push(problem(&xlsx_name, COUNTS, e)),
    }
    match not_checked_sheet_not_assessed(xlsx) {
        Ok(n) => listed_rows.push((v::NOT_CHECKED, "not_assessed".to_string(), n)),
        Err(e) => problems.push(problem(&xlsx_name, COUNTS, e)),
    }
    for (sheet, kind, listed) in listed_rows {
        let want = json_kinds.get(&kind).copied().unwrap_or(0);
        if listed != want {
            problems.push(problem(
                &xlsx_name,
                &format!("sheet \"{sheet}\" rows, kind {kind}"),
                format!("the sheet lists {listed} rows and {ALL_FINDINGS_JSON} has {want}"),
            ));
        }
    }
    match workbook_start_summary(xlsx) {
        Ok((sheet_counts, severities)) => {
            let want_problems: usize = json_for_sheet.values().sum();
            let want_conventions = ["convention_observed", "no_convention"]
                .iter()
                .map(|k| json_kinds.get(*k).copied().unwrap_or(0))
                .sum::<usize>();
            for (sheet, w) in [
                (v::ALL_PROBLEMS, want_problems),
                (v::YOUR_CONVENTIONS, want_conventions),
            ] {
                let g = sheet_counts.get(sheet).copied().unwrap_or(0);
                if w != g {
                    problems.push(problem(
                        &xlsx_name,
                        &format!("sheet \"Start here\" row count, sheet {sheet}"),
                        format!("Start here counts {g} and {ALL_FINDINGS_JSON} has {w}"),
                    ));
                }
            }
            // The scorecard counts problems, one for each place, as All problems lists them, and
            // the vulnerable packages of the Dependencies sheet.
            let [critical, high, medium, low] =
                super::counts_check::advisories_by_severity(entries);
            let advisories = BTreeMap::from([
                ("critical", critical),
                ("high", high),
                ("medium", medium),
                ("low", low),
            ]);
            for (severity, w) in by_severity_bucket(&json_for_sheet) {
                let w = w + advisories.get(severity).copied().unwrap_or(0);
                let g = severities.get(severity).copied().unwrap_or(0);
                if w != g {
                    problems.push(problem(
                        &xlsx_name,
                        &format!("sheet \"Start here\" scorecard totals, severity {severity}"),
                        format!(
                            "Start here counts {g} and {ALL_FINDINGS_JSON} and the \
                                 dependencies file have {w}"
                        ),
                    ));
                }
            }
        }
        Err(e) => problems.push(problem(&xlsx_name, COUNTS, e)),
    }
    problems
}

/// Every count in the package, held to the files in it (single counts, design 5.7): the object in
/// `json/inspection.json` and the PDF data equals an independent recount, the four identities hold,
/// every surface equals the object, every count sentence equals the one the counts give and an
/// executive summary override states no number that is no count.
///
/// ENFORCED: `gate_report` records it under the counts check, so a package whose printed numbers
/// differ from the files in it is refused. See [`super::counts_check`].
pub fn counts_problems(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    super::counts_check::counts_problems_with(
        entries,
        report,
        super::counts_check::CountsChecks {
            folded_rows_name_their_head: true,
        },
    )
}

const PATTERNS: &str = "patterns across services";

/// The "Patterns across services" section is an observation, never a finding: it must change no
/// severity total and no finding count. Held here as structure, because a total that moved would
/// have to come from the section being counted somewhere:
///
/// * `json/inspection.json` carries the section under its own key when the report has one, and no key
///   when it does not, and the workbook has the matching sheet or none;
/// * the section carries no severity anywhere;
/// * no pattern row sits inside the `findings` array, so every count read off that array (and
///   off `json/all-findings.json`, which the rest of this check holds it to) is findings only;
/// * no cell says clean for a service and rule that has an open problem in the package
///   ([`patterns_clean_cell_problems`]);
/// * `json/inspection.json` lists nothing under `open_beside_ruled_out`: every place of another rule
///   that a ruled-out row carries has a row of its own.
pub fn patterns_section_problems(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    let mut problems = patterns_clean_cell_problems(entries, report);
    let findings_json: Option<Value> = entries
        .get(INSPECTION_JSON)
        .and_then(|bytes| serde_json::from_slice(bytes).ok());
    if let Some(value) = &findings_json {
        // The backstop for the unfold: a place of another rule that a ruled-out row still carries
        // must have a row of its own, so the key lists nothing in a package that may ship.
        for (i, site) in value
            .get("open_beside_ruled_out")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            problems.push(problem(
                INSPECTION_JSON,
                &format!("open_beside_ruled_out[{i}]"),
                format!(
                    "{} line {} in {} is a place of {} that a ruled-out row still carries and \
                     that has no row of its own, so it is counted nowhere. Export again so the \
                     place becomes a row that needs a decision",
                    cell_text(site, "path"),
                    cell_text(site, "line"),
                    cell_text(site, "repo"),
                    cell_text(site, "rule_id"),
                ),
            ));
        }
        let section = value.get("patterns_across_services");
        match (&report.patterns_across_services, section) {
            (Some(_), None) => problems.push(problem(
                INSPECTION_JSON,
                PATTERNS,
                concat!(
                    "the report has a patterns section and ",
                    camerata_api_types::pkg_inspection_json!(),
                    " has no patterns_across_services key"
                ),
            )),
            (None, Some(_)) => problems.push(problem(
                INSPECTION_JSON,
                PATTERNS,
                concat!(
                    camerata_api_types::pkg_inspection_json!(),
                    " has a patterns_across_services key and the report has no such section"
                ),
            )),
            (Some(want), Some(got)) => {
                let rows = got
                    .get("rows")
                    .and_then(Value::as_array)
                    .map_or(0, Vec::len);
                if rows != want.rows.len() {
                    problems.push(problem(
                        INSPECTION_JSON,
                        PATTERNS,
                        format!(
                            "{INSPECTION_JSON} lists {rows} pattern rows and the PDF's data has {}",
                            want.rows.len()
                        ),
                    ));
                }
                if got.to_string().contains("\"severity\"") {
                    problems.push(problem(
                        INSPECTION_JSON,
                        PATTERNS,
                        "the patterns section carries a severity; it is an observation and has none",
                    ));
                }
            }
            (None, None) => {}
        }
        for (i, row) in value
            .get("findings")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if row.get("cells").is_some() || row.get("statement").is_some() {
                problems.push(problem(
                    INSPECTION_JSON,
                    &format!("findings[{i}]"),
                    "a pattern row is inside the findings array; it would be counted as a finding",
                ));
            }
        }
    }
    if let Some(stem) = package_stem(entries) {
        if let Some(xlsx) = entries.get(&camerata_api_types::package_paths::workbook_name(&stem)) {
            if let Ok(names) = super::archive::xlsx_sheet_names(xlsx) {
                let has_sheet = names
                    .iter()
                    .any(|n| n == crate::xlsx_export::vocabulary::PATTERNS_ACROSS_SERVICES);
                if has_sheet != report.patterns_across_services.is_some() {
                    problems.push(problem(
                        &camerata_api_types::package_paths::workbook_name(&stem),
                        PATTERNS,
                        if has_sheet {
                            "the workbook has a Patterns across services sheet and the report has no such section"
                        } else {
                            "the report has a patterns section and the workbook has no Patterns across services sheet"
                        },
                    ));
                }
            }
        }
    }
    problems
}

/// The open problems `json/inspection.json` holds, by service and rule: the count for `(repo, rule)`
/// read the way the patterns section reads a cell. A row counts for its own rule, for the rule
/// its sub-group stands under (`group` is `sub:<rule>/<n>`), for every rule a source collapsed
/// into it was flagged under (`flagged_by`) and for every rule it also matches (`also_matches`,
/// ids and titles), and every absorbed site (`also_locations`) counts in its own repo for its
/// own rule. A convention the service follows and a check that could not be completed are not
/// problems. A ruled-out problem is not in `json/inspection.json`, so it is never counted; a problem
/// that needs a decision is, because it is open.
struct OpenProblems {
    /// `(repo, upper-cased rule id or title)` to the number of open problems.
    by_repo_rule: BTreeMap<(String, String), usize>,
    /// `(repo, upper-cased also_matches text)` of every open row that has one. The text is a list
    /// of rule titles joined by `, `, and a title may itself hold a comma, so it is searched for
    /// an exact title rather than split ([`lists_name`]).
    also_matches: Vec<(String, String)>,
}

/// Whether `list` (names joined by `, `) holds `name` as one whole entry. Matches whole entries
/// only, so a title that holds a comma is found as itself and a shorter name is not found inside a
/// longer one. Both are upper-cased.
fn lists_name(list: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    list.match_indices(name).any(|(at, _)| {
        let before = at == 0 || list[..at].ends_with(", ");
        let rest = &list[at + name.len()..];
        before && (rest.is_empty() || rest.starts_with(", "))
    })
}

impl OpenProblems {
    fn of(rows: &[Value]) -> Self {
        let mut by_repo_rule: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut also_matches: Vec<(String, String)> = Vec::new();
        for row in rows {
            let kind = row.get("kind").and_then(Value::as_str).unwrap_or("");
            if matches!(kind, "convention_observed" | "not_assessed") {
                continue;
            }
            let repo = cell_text(row, "repo");
            let mut names: BTreeSet<String> = BTreeSet::new();
            names.insert(cell_text(row, "rule_id"));
            if let Some(rule) = row
                .get("group")
                .and_then(Value::as_str)
                .and_then(|g| g.strip_prefix("sub:"))
                .and_then(|g| g.rsplit_once('/'))
                .map(|(rule, _)| rule.to_string())
            {
                names.insert(rule);
            }
            for source in row
                .get("flagged_by")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                names.insert(cell_text(source, "rule_id"));
            }
            let also = cell_text(row, "also_matches").trim().to_ascii_uppercase();
            if !also.is_empty() {
                also_matches.push((repo.clone(), also));
            }
            for name in names {
                let name = name.trim().to_ascii_uppercase();
                if !name.is_empty() {
                    *by_repo_rule.entry((repo.clone(), name)).or_insert(0) += 1;
                }
            }
            for site in row
                .get("also_locations")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let rule = cell_text(site, "rule_id").trim().to_ascii_uppercase();
                if !rule.is_empty() {
                    *by_repo_rule
                        .entry((cell_text(site, "repo"), rule))
                        .or_insert(0) += 1;
                }
            }
        }
        Self {
            by_repo_rule,
            also_matches,
        }
    }

    /// Add the places of other rules that ruled-out rows carry (`open_beside_ruled_out`): the
    /// ruled-out row is not among the rows, but these places are still open.
    fn add_sites(&mut self, sites: Option<&Value>) {
        for site in sites.and_then(Value::as_array).into_iter().flatten() {
            let rule = cell_text(site, "rule_id").trim().to_ascii_uppercase();
            if !rule.is_empty() {
                *self
                    .by_repo_rule
                    .entry((cell_text(site, "repo"), rule))
                    .or_insert(0) += 1;
            }
        }
    }

    /// The open problems for the rule (by its id or its title) in `repo`.
    fn count(&self, repo: &str, rule_id: &str, title: &str) -> usize {
        let get = |name: &str| {
            let name = name.trim().to_ascii_uppercase();
            let direct = self
                .by_repo_rule
                .get(&(repo.to_string(), name.clone()))
                .copied()
                .unwrap_or(0);
            let listed = self
                .also_matches
                .iter()
                .filter(|(r, list)| r == repo && lists_name(list, &name))
                .count();
            direct + listed
        };
        let by_id = get(rule_id);
        if title.trim().is_empty() || title.eq_ignore_ascii_case(rule_id) {
            by_id
        } else {
            by_id.max(get(title))
        }
    }
}

/// One problem for each cell of a patterns section that says clean for a service and rule that
/// has an open problem in the package: a false all-clear a reader could trust. `section` is the
/// section as it ships in `file` (`json/inspection.json`'s key, or the PDF's data).
fn clean_beside_open_problem(file: &str, section: &Value, open: &OpenProblems) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (i, row) in section
        .get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let rule_id = cell_text(row, "rule_id");
        let title = cell_text(row, "title");
        for (j, cell) in row
            .get("cells")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if cell.get("state").and_then(Value::as_str) != Some("clean") {
                continue;
            }
            let repo = cell_text(cell, "repo");
            let n = open.count(&repo, &rule_id, &title);
            if n > 0 {
                problems.push(problem(
                    file,
                    &format!("patterns_across_services.rows[{i}].cells[{j}]"),
                    format!(
                        "the patterns section says {rule_id} is clean in {repo}, and the package \
                         holds {} open for that rule in {repo}; a clean cell beside an open \
                         problem is a false all-clear",
                        crate::xlsx_export::vocabulary::places_count(n)
                    ),
                ));
            }
        }
    }
    problems
}

/// The patterns section never says clean beside an open problem: for every cell that reads
/// clean, in `json/inspection.json`'s section and in the PDF's data, `json/inspection.json` holds no open
/// problem for that service and rule ([`OpenProblems`]). A `json/inspection.json` that is absent or
/// does not parse is left to the checks that read it first.
pub fn patterns_clean_cell_problems(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    let Some(findings_json) = entries
        .get(INSPECTION_JSON)
        .and_then(|bytes| serde_json::from_slice::<Value>(bytes).ok())
    else {
        return Vec::new();
    };
    let rows: Vec<Value> = findings_json
        .get("findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut open = OpenProblems::of(&rows);
    open.add_sites(findings_json.get("open_beside_ruled_out"));
    let mut problems = Vec::new();
    if let Some(section) = findings_json.get("patterns_across_services") {
        problems.extend(clean_beside_open_problem(INSPECTION_JSON, section, &open));
    }
    if let Some(section) = report
        .patterns_across_services
        .as_ref()
        .and_then(|s| serde_json::to_value(s).ok())
    {
        problems.extend(clean_beside_open_problem("PDF data", &section, &open));
    }
    problems
}

/// 22d, the PDF side (the in-memory release, which holds the PDF's data): the rows the PDF
/// counts (all six matrix buckets) agree with `json/all-findings.json` by severity and kind, the
/// report data's curated and held groups (kept beside the matrix, never printed) agree with those
/// matrix rows by severity and kind, and the cover's severity summary agrees by severity column.
pub fn pdf_count_reconciliation_problems(
    entries: &Entries,
    report: &AuditReportJson,
) -> Vec<Problem> {
    let mut pdf = Tally::new();
    for bucket in [
        &report.matrix.do_now,
        &report.matrix.do_next,
        &report.matrix.plan,
        &report.matrix.accepted,
        &report.matrix.informational,
        &report.matrix.held,
    ] {
        for f in bucket {
            *pdf.entry((f.severity.clone(), f.kind.tag().to_string()))
                .or_insert(0) += 1;
        }
    }
    // The PDF prints no card and no list of problems, so there is no rendered row to count. The
    // report data still holds the curated and held groups beside the matrix (the template does
    // not read them). Every matrix row must be in them exactly once, so a problem that falls out
    // of the groups (or is in them twice) fails here even though the matrix, the cover and every
    // total still agree. This is a check of two datasets, not of PDF rows.
    let mut rendered = Tally::new();
    for group in report
        .curated_findings
        .iter()
        .chain(report.held_for_review_findings.iter())
    {
        for site in &group.sites {
            *rendered
                .entry((site.severity.clone(), site.kind.tag().to_string()))
                .or_insert(0) += 1;
        }
    }
    let mut problems = tally_differences_against(
        "PDF data",
        "the PDF data's curated and held groups",
        "its own matrix",
        &pdf,
        &rendered,
    );
    problems.extend(patterns_section_problems(entries, report));
    let json = match json_tally(entries) {
        None => return problems,
        Some(Err(p)) => {
            problems.push(p);
            return problems;
        }
        Some(Ok(tally)) => tally,
    };
    problems.extend(tally_differences("PDF data", "the PDF", &json, &pdf));
    // The cover counts Fixes (#626): `counts_check` holds `cover.stats` to the recount, and it
    // refuses a package it cannot recount. Here the matrix is held to the problems.
    let problem_places = places_tally(entries, &crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS);
    let place_counts = by_severity_bucket(&problem_places);
    let cover_places = |severity: &str| place_counts.get(severity).copied().unwrap_or(0);
    // The grid counts the problems (places) of the All problems sheet, minus those whose bucket
    // the grid leaves out (accepted, informational, held): its total by severity equals the
    // problems', less those. The cover counts Fixes, so it is not the reference here.
    // The gate groups the package's rows with its own code (#850), never with the producer's
    // `report_export::problem_places`: a gate that borrows the producer's grouping agrees with a
    // grid built from a grouping bug, so it cannot catch one.
    let rows = entries
        .get(ALL_FINDINGS_JSON)
        .and_then(|bytes| rows_of(bytes).ok())
        .unwrap_or_default();
    let places = super::grid_places::grid_places(&rows);
    for severity in ["critical", "high", "medium", "low"] {
        let printed = cover_places(severity);
        let left_out = places
            .iter()
            .filter(|p| p.severity == severity && !p.for_action)
            .count();
        let tags: Vec<&crate::report_export::GridTagJson> = report
            .priority_grid
            .rows
            .iter()
            .filter(|r| severity_bucket(&r.severity) == severity)
            .flat_map(|r| &r.cells)
            .flat_map(|c| &c.findings)
            .collect();
        let grid = tags.len();
        if grid + left_out != printed {
            problems.push(problem(
                "PDF data",
                &format!("priority_grid.{severity}"),
                format!(
                    "the severity by effort matrix counts {grid} problems here ({left_out} more are left out of it) and the problems count {printed}"
                ),
            ));
            continue;
        }
        // The counts agree; the places must too: the grid holds exactly the places for action
        // the package's rows give at this severity, each once.
        let mut differ: BTreeMap<super::grid_places::TagKey, isize> = BTreeMap::new();
        for p in places
            .iter()
            .filter(|p| p.severity == severity && p.for_action)
        {
            *differ.entry(p.tag_key.clone()).or_insert(0) += 1;
        }
        for tag in &tags {
            *differ.entry(super::grid_places::tag_key(tag)).or_insert(0) -= 1;
        }
        differ.retain(|_, n| *n != 0);
        if let Some((repo, path, line, _)) = differ.keys().next() {
            let at = if line == "0" {
                "whole file".to_string()
            } else {
                format!("line {line}")
            };
            problems.push(problem(
                "PDF data",
                &format!("priority_grid.{severity}"),
                format!(
                    "the severity by effort matrix does not hold the places for action the package's rows give here: {} places differ, the first {repo} / {path}, {at}",
                    differ.len()
                ),
            ));
        }
    }
    problems
}

// ---- confidentiality marking (2026-10-24 decision) -------------------------------------------

const MARKING: &str = "confidentiality marking";

/// The prefix every confidentiality line starts with when it names a client (see
/// `report_export::confidentiality_marking`).
pub const MARKING_PREFIX: &str = "Confidential, prepared for ";

/// The workbook's member name, and each sheet's name with its footer's left section (`None`
/// when the sheet has no footer).
type WorkbookFooters = (String, Vec<(String, Option<String>)>);

/// The workbook's sheets and their decoded footers, or the problem that stops the check. `None`
/// when there is no workbook to check (the dataset-set check reports that).
fn workbook_footers(entries: &Entries) -> Option<Result<WorkbookFooters, Problem>> {
    let stem = package_stem(entries)?;
    let xlsx_name = camerata_api_types::package_paths::workbook_name(&stem);
    let xlsx = entries.get(&xlsx_name)?;
    let (Ok(sheets), Ok(parts)) = (
        super::archive::xlsx_sheet_names(xlsx),
        super::archive::xlsx_header_footers(xlsx),
    ) else {
        return Some(Err(problem(
            &xlsx_name,
            MARKING,
            "the workbook's sheet footers could not be read",
        )));
    };
    let footers = sheets
        .into_iter()
        .map(|sheet| {
            let left = parts
                .iter()
                .find(|p| p.part == "footer" && p.sheet == sheet)
                .map(|p| p.left.clone());
            (sheet, left)
        })
        .collect();
    Some(Ok((xlsx_name, footers)))
}

/// Every worksheet of the package's workbook carries a footer whose left section is a
/// confidentiality line naming the client, and every sheet prints the same line.
pub fn marking_problems(entries: &Entries) -> Vec<Problem> {
    let (xlsx_name, footers) = match workbook_footers(entries) {
        None => return Vec::new(),
        Some(Err(p)) => return vec![p],
        Some(Ok(found)) => found,
    };
    let mut problems = Vec::new();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (sheet, left) in &footers {
        let location = format!("sheet {sheet:?} footer");
        match left {
            None => problems.push(problem(
                &xlsx_name,
                &location,
                "the sheet has no confidentiality footer",
            )),
            Some(line) if !line.starts_with(MARKING_PREFIX) => problems.push(problem(
                &xlsx_name,
                &location,
                "the sheet footer is not a confidentiality line naming the client",
            )),
            Some(line) => {
                seen.insert(line);
            }
        }
    }
    if seen.len() > 1 {
        problems.push(problem(
            &xlsx_name,
            MARKING,
            "the sheets print different confidentiality lines",
        ));
    }
    problems
}

/// The PDF's confidentiality line (from its data) names the client, and is the line the
/// workbook's sheets print. Run by the in-memory release, which holds the PDF's data; the
/// sheets' own problems are [`marking_problems`]'s to report.
pub fn pdf_marking_problems(entries: &Entries, pdf_line: &str) -> Vec<Problem> {
    let mut problems = Vec::new();
    if !pdf_line.starts_with(MARKING_PREFIX) {
        problems.push(problem(
            "PDF data",
            "confidentiality.line",
            "the PDF's confidentiality line does not name a client",
        ));
    }
    if let Some(Ok((xlsx_name, footers))) = workbook_footers(entries) {
        for (sheet, left) in &footers {
            if left.as_deref().is_some_and(|line| line != pdf_line) {
                problems.push(problem(
                    &xlsx_name,
                    &format!("sheet {sheet:?} footer"),
                    "the sheet footer's confidentiality line differs from the PDF's",
                ));
            }
        }
    }
    problems
}

// ---- manifest (gate 6) --------------------------------------------------------------------------

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Every `files[]` entry's claimed sha256 against the archive member's actual hash; a listed
/// file that is absent; a member the manifest does not list. The package verifier a recipient
/// would run.
pub fn verify_manifest(entries: &Entries) -> Vec<Problem> {
    let Some(manifest_bytes) = entries.get(MANIFEST_JSON) else {
        return vec![problem(
            MANIFEST_JSON,
            "manifest",
            concat!(
                "the package has no ",
                camerata_api_types::pkg_manifest_json!()
            ),
        )];
    };
    let Ok(manifest) = serde_json::from_slice::<Value>(manifest_bytes) else {
        return vec![problem(
            MANIFEST_JSON,
            "manifest",
            concat!(camerata_api_types::pkg_manifest_json!(), " does not parse"),
        )];
    };
    let mut problems = Vec::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();
    for file in manifest["files"].as_array().into_iter().flatten() {
        let path = file["path"].as_str().unwrap_or_default().to_string();
        let claimed = file["sha256"].as_str().unwrap_or_default();
        match entries.get(&path) {
            Some(bytes) if sha256_hex(bytes) == claimed => {}
            Some(_) => problems.push(problem(
                &path,
                "sha256",
                "the file's hash does not match the manifest",
            )),
            None => problems.push(problem(
                &path,
                "manifest",
                "the manifest lists a file the package does not contain",
            )),
        }
        listed.insert(path);
    }
    for name in entries.keys() {
        if name != MANIFEST_JSON && !listed.contains(name) {
            problems.push(problem(
                name,
                "manifest",
                "the manifest does not list this file",
            ));
        }
    }
    problems
}

// ---- provenance (gate 7) --------------------------------------------------------------------------

/// What the README prints for each provenance line, parsed back out of the text by label, so a
/// README that omits, renames or mangles a line fails the comparison.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ReadmeProvenance {
    pub repos: Option<String>,
    pub generated: Option<String>,
    /// repo name to (commit, "uncommitted changes" note present), from `Commit (repo): sha`.
    pub commits: BTreeMap<String, (String, bool)>,
    pub engine_version: Option<String>,
    /// The build lines (issue #341), verbatim and in README order: `Scanned with and package
    /// built with: ...`, `Scanned with: ...`, `Package built with: ...`.
    pub build_lines: Vec<String>,
    pub corpus_version: Option<String>,
    pub rules_last_reviewed: Option<String>,
    pub model_backend: Option<String>,
    pub model_provider: Option<String>,
    /// `(role, model)` pairs, in README order, from `Model (role): model`.
    pub models: Vec<(String, String)>,
    /// `Client engagement: yes|no`; `None` when the line is absent.
    pub client_engagement: Option<bool>,
    /// The checks named by the `Release checks:` line, when it says they all passed.
    pub release_checks: Option<Vec<String>>,
    /// The spend-limit line is present (the inspection was stopped by the operator's limit).
    pub cost_cap_reached: bool,
    /// The spend-limit line is the "could not be enforced" variant, not the "reached" one.
    pub cost_cap_unenforced: bool,
    /// Every `Vulnerability data (<feed>) ...` stamp line, verbatim and in README order.
    pub vulnerability_data: Vec<String>,
    /// 22c: `Prepared for: <client>`.
    pub client_name: Option<String>,
    /// 22c: `Corpus rules applied: N`.
    pub corpus_rules_applied: Option<u64>,
    /// 22c: `Counted lines: N`.
    pub counted_lines: Option<u64>,
    /// 22c: `Excluded as noise: F files[, L lines]`, as (files, lines).
    pub excluded_noise: Option<(u64, Option<u64>)>,
    /// #720: the whole `Report version: ...` line, as printed.
    pub report_version: Option<String>,
    /// #720: `Inspection date: <date>`.
    pub inspection_date: Option<String>,
    /// `Package made on: <date>`.
    pub package_made_on: Option<String>,
}

/// `"F files, L lines"` or `"F files"` to (F, L).
fn parse_excluded_noise(v: &str) -> Option<(u64, Option<u64>)> {
    let (files, rest) = v.split_once(" files")?;
    let files = files.parse().ok()?;
    match rest.strip_prefix(", ") {
        None if rest.is_empty() => Some((files, None)),
        Some(lines) => Some((files, Some(lines.strip_suffix(" lines")?.parse().ok()?))),
        None => None,
    }
}

pub fn parse_readme_provenance(readme: &str) -> ReadmeProvenance {
    let mut p = ReadmeProvenance::default();
    for line in readme.lines() {
        if let Some(v) = line.strip_prefix("Prepared for: ") {
            p.client_name = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Corpus rules applied: ") {
            p.corpus_rules_applied = v.parse().ok();
        } else if let Some(v) = line.strip_prefix("Counted lines: ") {
            p.counted_lines = v.parse().ok();
        } else if let Some(v) = line.strip_prefix("Excluded as noise: ") {
            p.excluded_noise = parse_excluded_noise(v);
        } else if let Some(v) = line.strip_prefix("Repos inspected: ") {
            p.repos = Some(v.to_string());
        } else if let Some(v) = line
            .strip_prefix("Inspected on: ")
            // The labels of packages written before.
            .or_else(|| line.strip_prefix("Inspection started: "))
            .or_else(|| line.strip_prefix("Generated: "))
        {
            p.generated = Some(v.to_string());
        } else if line.starts_with("Report version: ") {
            p.report_version = Some(line.to_string());
        } else if let Some(v) = line.strip_prefix("Inspection date: ") {
            p.inspection_date = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Package made on: ") {
            p.package_made_on = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Commit (") {
            if let Some((repo, rest)) = v.split_once("): ") {
                let note = " (the working tree had uncommitted changes)";
                let (sha, dirty) = match rest.strip_suffix(note) {
                    Some(sha) => (sha, true),
                    None => (rest, false),
                };
                p.commits.insert(repo.to_string(), (sha.to_string(), dirty));
            }
        } else if let Some(v) = line.strip_prefix("Engine version: ") {
            p.engine_version = Some(v.to_string());
        } else if [
            crate::BUILD_LINE_SAME,
            crate::BUILD_LINE_SCANNED,
            crate::BUILD_LINE_PACKAGE,
        ]
        .iter()
        .any(|opening| line.starts_with(opening))
        {
            p.build_lines.push(line.to_string());
        } else if let Some(v) = line.strip_prefix("Corpus version: ") {
            p.corpus_version = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Rules last reviewed on ") {
            p.rules_last_reviewed = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Model backend: ") {
            p.model_backend = Some(v.to_string());
        } else if let Some(v) = line.strip_prefix("Model provider: ") {
            p.model_provider = Some(v.to_string());
        } else if line.starts_with(crate::vuln_intel::README_PREFIX) {
            p.vulnerability_data.push(line.to_string());
        } else if let Some(v) = line.strip_prefix("Model (") {
            if let Some((role, model)) = v.split_once("): ") {
                p.models.push((role.to_string(), model.to_string()));
            }
        } else if let Some(v) = line.strip_prefix("Client engagement: ") {
            p.client_engagement = match v {
                "yes" => Some(true),
                "no" => Some(false),
                _ => None,
            };
        } else if line == crate::COST_CAP_README_LINE {
            p.cost_cap_reached = true;
        } else if line == crate::COST_CAP_UNENFORCED_README_LINE {
            p.cost_cap_reached = true;
            p.cost_cap_unenforced = true;
        } else if let Some(v) = line.strip_prefix("Release checks: ") {
            p.release_checks = v
                .strip_suffix(" (all passed)")
                .map(|names| names.split(", ").map(str::to_string).collect());
        }
    }
    p
}

/// The README lines of a provenance block, by their opening words. A client README names none of
/// them: it says what each file is and how to import the tickets, and nothing about how the
/// inspection was run.
const PROVENANCE_LINE_OPENINGS: [&str; 23] = [
    "Prepared for: ",
    "Repos inspected: ",
    "Inspected on: ",
    "Package made on: ",
    // The labels of packages written before (#780): still provenance lines.
    "Inspection started: ",
    "Generated: ",
    "Report version: ",
    "Inspection date: ",
    "Commit (",
    "Engine version: ",
    // Both `Scanned with: ` and `Scanned with and package built with: `.
    "Scanned with",
    "Package built with: ",
    "Corpus version: ",
    "Corpus rules applied: ",
    "Rules last reviewed on ",
    "Counted lines: ",
    "Excluded as noise: ",
    "Model backend: ",
    "Model provider: ",
    "Model (",
    "Client engagement: ",
    "Release checks: ",
    "Spend limit: ",
];

/// A CLIENT package's README carries no provenance line, no vulnerability-data stamp and no
/// engine or corpus identity, whatever it says elsewhere.
pub fn client_readme_problems(readme: &str) -> Vec<Problem> {
    let mut problems = Vec::new();
    for (i, line) in readme.lines().enumerate() {
        let opening = PROVENANCE_LINE_OPENINGS
            .iter()
            .find(|opening| line.starts_with(**opening))
            .copied()
            .or_else(|| {
                line.starts_with(crate::vuln_intel::README_PREFIX)
                    .then_some("Vulnerability data")
            });
        if let Some(opening) = opening {
            problems.push(problem(
                README_TXT,
                &format!("line {}", i + 1),
                format!(
                    "a client README carries no provenance line, and this one opens with \
                     \"{}\": the models, the corpus, the engine commit and the release checks \
                     are in {MANIFEST_JSON}",
                    opening.trim_end()
                ),
            ));
        }
    }
    problems
}

fn manifest_str(manifest: &Value, key: &str) -> Option<String> {
    manifest["inspection"][key].as_str().map(str::to_string)
}

/// The manifest's report version and its dates (#720), `None` when a value is missing.
fn manifest_version(manifest: &Value) -> Option<crate::ManifestVersion> {
    Some(crate::ManifestVersion {
        number: u32::try_from(manifest["inspection"]["report_version"].as_u64()?).ok()?,
        dated: manifest_str(manifest, "report_version_dated")?,
        inspection_date: manifest_str(manifest, "inspection_date")?,
        package_made_on: manifest_str(manifest, "package_made_on")?,
    })
}

/// The README's `Report version: ...` line as the manifest's values render it.
fn manifest_version_line(manifest: &Value) -> Option<String> {
    Some(crate::readme_version_line(
        &manifest_version(manifest)?,
        manifest["inspection"]["replaces_report_seal"].as_str(),
    ))
}

/// The cover against the manifest (#720): the report version, the date it was sealed and the
/// inspection date the PDF's data prints are the manifest's, and the manifest's `generated_at` is
/// the inspection date. All three files read them from one source, so a disagreement is a broken
/// package.
pub fn version_date_problems(data_json: &str, manifest: &Value) -> Vec<Problem> {
    let cover = serde_json::from_str::<Value>(data_json)
        .ok()
        .map(|d| d["cover"].clone())
        .unwrap_or_default();
    let from_cover = (|| {
        Some(crate::ManifestVersion {
            number: u32::try_from(cover["report_version"].as_u64()?).ok()?,
            dated: cover["version_dated"].as_str()?.to_string(),
            inspection_date: cover["generated_at"].as_str()?.to_string(),
            package_made_on: cover["package_made_on"].as_str()?.to_string(),
        })
    })();
    let from_manifest = manifest_version(manifest);
    let mut problems = Vec::new();
    if from_cover.is_none() || from_cover != from_manifest {
        problems.push(problem(
            MANIFEST_JSON,
            "inspection.report_version",
            "the report version or its dates on the cover disagree with the manifest",
        ));
    }
    let inspection_date = from_manifest.map(|v| v.inspection_date);
    if manifest["generated_at"].as_str().map(str::to_string) != inspection_date {
        problems.push(problem(
            MANIFEST_JSON,
            "generated_at",
            "the manifest's generated_at is not its inspection date",
        ));
    }
    problems
}

/// Each README provenance line equals the manifest's `inspection` block field by field, an
/// absent value is `null` in the manifest and omitted from the README, and every non-null value
/// the manifest carries appears in the README (found generically, so a field added to one and
/// not the other fails without this function being edited).
pub fn verify_readme_provenance(readme: &str, manifest: &Value) -> Vec<Problem> {
    let mut problems = Vec::new();
    let mut mismatch = |what: &str| {
        problems.push(problem(
            README_TXT,
            what,
            concat!(
                "the README's provenance line disagrees with ",
                camerata_api_types::pkg_manifest_json!()
            ),
        ));
    };
    let parsed = parse_readme_provenance(readme);

    let repos = manifest["inspection"]["repos"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let names: Vec<String> = repos
        .iter()
        .filter_map(|r| r["name"].as_str().map(str::to_string))
        .collect();
    if parsed.repos != Some(names.join(", ")) {
        mismatch("Repos inspected");
    }
    if parsed.generated != manifest["generated_at"].as_str().map(str::to_string) {
        mismatch("Inspected on");
    }
    // The report version and its dates (#720), rendered from the manifest by the README's own
    // function.
    if parsed.report_version.as_deref().map(|l| format!("{l}\n")) != manifest_version_line(manifest)
    {
        mismatch("Report version");
    }
    if parsed.inspection_date != manifest_str(manifest, "inspection_date") {
        mismatch("Inspection date");
    }
    if parsed.package_made_on != manifest_str(manifest, "package_made_on") {
        mismatch("Package made on");
    }
    let manifest_commits: BTreeMap<String, (String, bool)> = repos
        .iter()
        .filter_map(|r| {
            Some((
                r["name"].as_str()?.to_string(),
                (r["commit"].as_str()?.to_string(), r["dirty"].as_bool()?),
            ))
        })
        .collect();
    if parsed.commits != manifest_commits {
        mismatch("Commit");
    }
    // The builds (issue #341). A package that records `package_built_with` states its builds in
    // the build lines, rendered here from the manifest's two objects, and its `engine_version`
    // (kept for old readers) names that same package build. A package made before then states
    // `Engine version:` alone.
    let package_built_with = manifest["inspection"]
        .get("package_built_with")
        .and_then(|v| serde_json::from_value::<crate::onboard::ScanBuild>(v.clone()).ok());
    match &package_built_with {
        Some(package) => {
            let scanned_value = &manifest["inspection"]["scanned_with"];
            let scanned =
                serde_json::from_value::<crate::onboard::ScanBuild>(scanned_value.clone());
            match (scanned_value.is_null(), &scanned) {
                (false, Err(_)) => mismatch("Scanned with"),
                _ => {
                    let scanned = scanned.ok();
                    let expected: Vec<String> =
                        crate::render_build_lines(scanned.as_ref(), package)
                            .lines()
                            .map(str::to_string)
                            .collect();
                    if parsed.build_lines != expected {
                        mismatch("Scanned with");
                    }
                    // The inspection's rule library is the one it was scanned with, when saved.
                    if let Some(corpus) = scanned.as_ref().and_then(|b| b.corpus_version.as_ref()) {
                        if manifest_str(manifest, "corpus_version").as_ref() != Some(corpus) {
                            mismatch("Corpus version (scanned with)");
                        }
                    }
                }
            }
            let named = match &package.commit {
                Some(commit) => format!("camerata {} (commit {commit})", package.version),
                None => format!("camerata {}", package.version),
            };
            if manifest_str(manifest, "engine_version") != Some(named) {
                mismatch("Engine version");
            }
            if parsed.engine_version.is_some() {
                mismatch("Engine version");
            }
        }
        None => {
            if parsed.engine_version != manifest_str(manifest, "engine_version") {
                mismatch("Engine version");
            }
            if !parsed.build_lines.is_empty() {
                mismatch("Scanned with");
            }
        }
    }
    if parsed.corpus_version != manifest_str(manifest, "corpus_version") {
        mismatch("Corpus version");
    }
    if parsed.rules_last_reviewed != manifest_str(manifest, "rules_last_reviewed") {
        mismatch("Rules last reviewed");
    }
    if parsed.model_backend != manifest_str(manifest, "model_backend") {
        mismatch("Model backend");
    }
    if parsed.model_provider != manifest_str(manifest, "model_provider") {
        mismatch("Model provider");
    }
    if parsed.client_name != manifest_str(manifest, "client_name") {
        mismatch("Prepared for");
    }
    let manifest_u64 = |key: &str| manifest["inspection"][key].as_u64();
    if parsed.corpus_rules_applied != manifest_u64("corpus_rules_applied") {
        mismatch("Corpus rules applied");
    }
    if parsed.counted_lines != manifest_u64("counted_lines") {
        mismatch("Counted lines");
    }
    let manifest_noise = manifest_u64("excluded_noise_files")
        .map(|files| (files, manifest_u64("excluded_noise_lines")));
    if parsed.excluded_noise != manifest_noise {
        mismatch("Excluded as noise");
    }
    let manifest_models: Vec<(String, String)> = manifest["inspection"]["models"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|m| {
                    Some((
                        m["role"].as_str()?.to_string(),
                        m["model"].as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if parsed.models != manifest_models {
        mismatch("Model");
    }
    if parsed.client_engagement != manifest["inspection"]["client_engagement"].as_bool() {
        mismatch("Client engagement");
    }
    let manifest_checks: Option<Vec<String>> = manifest["inspection"]["release_checks"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        });
    if parsed.release_checks != manifest_checks {
        mismatch("Release checks");
    }
    // The flag is always in the manifest (a missing key reads as not capped, never as an error:
    // a package built before the flag existed is complete by definition).
    if parsed.cost_cap_reached
        != manifest["inspection"]["cost_cap_reached"]
            .as_bool()
            .unwrap_or(false)
    {
        mismatch("Spend limit");
    }
    // Which line it is: "reached" or "could not be enforced". A package built before the
    // variant existed has no key, which reads as "reached" (the only line it could print).
    if parsed.cost_cap_unenforced
        != manifest["inspection"]["cost_cap_unenforced"]
            .as_bool()
            .unwrap_or(false)
    {
        mismatch("Spend limit (cause)");
    }

    // The vulnerability-data stamp: the README's stamp lines are exactly the manifest's
    // `inspection.vulnerability_data.<feed>.stamp` values, in order. A package built before the
    // stamp existed has neither, which agrees.
    let manifest_stamps: Vec<String> = manifest["inspection"]["vulnerability_data"]
        .as_object()
        .map(|feeds| {
            feeds
                .values()
                .filter_map(|feed| feed["stamp"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    if parsed.vulnerability_data != manifest_stamps {
        mismatch("Vulnerability data");
    }

    // Generic: every non-null value in the manifest's inspection block is in the README.
    if let Some(inspection) = manifest["inspection"].as_object() {
        for (key, value) in inspection {
            // `engine_version` names the package build with its full commit, which the README
            // states as `Package built with` (twelve characters); it is held to
            // `package_built_with` above instead.
            if key == "engine_version" && package_built_with.is_some() {
                continue;
            }
            let rendered: Vec<String> = match value {
                Value::String(s) => vec![s.clone()],
                Value::Array(items) => items
                    .iter()
                    .flat_map(|item| match item {
                        Value::String(s) => vec![s.clone()],
                        Value::Object(repo) => ["name", "commit"]
                            .into_iter()
                            .filter_map(|k| repo.get(k).and_then(Value::as_str).map(str::to_string))
                            .collect(),
                        _ => Vec::new(),
                    })
                    .collect(),
                _ => Vec::new(),
            };
            for text in rendered {
                if !readme.contains(&text) {
                    problems.push(problem(
                        README_TXT,
                        &format!("inspection.{key}"),
                        concat!(
                            "a value in ",
                            camerata_api_types::pkg_manifest_json!(),
                            " is not in the README"
                        ),
                    ));
                }
            }
        }
    }
    problems
}

// ---- one fix, one row (item #1) -------------------------------------------------------------

const FIX_PARITY: &str = "one fix per row";

/// A Fix is one change, so the package must hold it once everywhere. Over the archive:
///
/// * every row of `json/inspection.json` that says something is wrong has a Fix id, and every Fix id
///   names a Fix of its `fixes` list;
/// * every member of every Fix is a rule group of the package's own tree;
/// * the tickets and the Fix plan sheet list the same Fixes, each once, and each is a Fix of the
///   `fixes` list: every plan row is on exactly one ticket (a ticket is one Task and names the
///   Fixes it covers, #690), and there is one plan row for each Fix with a place to fix.
pub fn fix_archive_problems(entries: &Entries) -> Vec<Problem> {
    use crate::xlsx_export::vocabulary as v;
    let mut problems = Vec::new();
    let Some(findings) = entries
        .get(INSPECTION_JSON)
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
    else {
        return problems;
    };
    let fixes = findings.get("fixes").and_then(Value::as_array);
    // A package written before Fixes existed has none to check.
    let Some(fixes) = fixes else {
        return problems;
    };
    let fix_ids: BTreeSet<String> = fixes
        .iter()
        .filter_map(|f| f.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let groups: BTreeSet<String> = findings
        .get("tree")
        .and_then(|t| t.get("nodes"))
        .and_then(Value::as_array)
        .map(|nodes| {
            nodes
                .iter()
                .filter_map(|n| n.get("id").and_then(Value::as_str).map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    for fix in fixes {
        let id = fix.get("id").and_then(Value::as_str).unwrap_or("");
        let members = fix
            .get("members")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if members.is_empty() {
            problems.push(problem(
                INSPECTION_JSON,
                &format!("fixes, Fix {id}"),
                "a Fix has no rule group",
            ));
        }
        for member in members.iter().filter_map(Value::as_str) {
            if !groups.is_empty() && !groups.contains(member) {
                problems.push(problem(
                    INSPECTION_JSON,
                    &format!("fixes, Fix {id}"),
                    format!("the Fix names the rule group {member}, which is not in the tree"),
                ));
            }
        }
    }
    let rows = findings
        .get("findings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    // A report with no review tree has no Fixes and says so elsewhere; its rows are not held to one.
    for (i, row) in rows.iter().enumerate().filter(|_| !fixes.is_empty()) {
        let kind = cell_text(row, "kind");
        if !crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&kind.as_str()) {
            continue;
        }
        let fix_id = cell_text(row, "fix_id");
        if fix_id.is_empty() && !cell_text(row, "group").is_empty() {
            problems.push(problem(
                INSPECTION_JSON,
                &format!("findings[{i}]"),
                "a row in a rule group has no Fix id",
            ));
        } else if !fix_id.is_empty() && !fix_ids.contains(&fix_id) {
            problems.push(problem(
                INSPECTION_JSON,
                &format!("findings[{i}]"),
                format!("the row names the Fix {fix_id}, which is not in the fixes list"),
            ));
        }
    }

    // Tickets and plan rows.
    let tickets = entries
        .get(crate::xlsx_export::tickets::TICKETS_CSV)
        .map(|b| ticket_fix_ids(b));
    let plan = package_stem(entries).and_then(|stem| {
        let xlsx = entries.get(&camerata_api_types::package_paths::workbook_name(&stem))?;
        Some(plan_fix_ids(xlsx))
    });
    let (tickets, plan) = match (tickets, plan) {
        (Some(t), Some(p)) => (t, p),
        _ => return problems,
    };
    let (tickets, plan) = match (tickets, plan) {
        (Ok(t), Ok(p)) => (t, p),
        (Err(e), _) => {
            problems.push(problem(
                crate::xlsx_export::tickets::TICKETS_CSV,
                FIX_PARITY,
                e,
            ));
            return problems;
        }
        (_, Err(e)) => {
            problems.push(problem(
                "(workbook)",
                &format!("sheet \"{}\"", v::FIX_PLAN),
                e,
            ));
            return problems;
        }
    };
    for (what, ids) in [("a ticket", &tickets), ("a Fix plan row", &plan)] {
        let unique: BTreeSet<&String> = ids.iter().collect();
        if unique.len() != ids.len() {
            problems.push(problem(
                "(package)",
                FIX_PARITY,
                format!("{what} names the same Fix twice"),
            ));
        }
        for id in ids {
            if !id.is_empty() && !fix_ids.contains(id) {
                problems.push(problem(
                    "(package)",
                    FIX_PARITY,
                    format!("{what} names the Fix {id}, which is not in {INSPECTION_JSON}"),
                ));
            }
        }
    }
    let t: BTreeSet<&String> = tickets.iter().collect();
    let p: BTreeSet<&String> = plan.iter().collect();
    if t != p {
        problems.push(problem(
            "(package)",
            FIX_PARITY,
            format!(
                "the tickets list {} Fixes and the {} sheet lists {}; they must be the same Fixes",
                tickets.len(),
                v::FIX_PLAN,
                plan.len()
            ),
        ));
    }
    problems
}

/// The place parity of a package (D2): a row another row at its place carries names that row in
/// `carried_by`, and the carrier lists the carried rule in `also_matches`.
///
/// * every `carried_by` is the `site_id` of a row of `json/inspection.json` at the same repo, file and
///   line, and that row is not itself carried;
/// * the carrier lists the carried row's rule (a rule the carrier shares is not listed twice);
/// * All problems has one row for each place, and the Row id of that row is the carrier's.
///
/// A package written before the field existed has no `carried_by` on any row and passes.
pub fn place_archive_problems(entries: &Entries) -> Vec<Problem> {
    use crate::xlsx_export::vocabulary as v;
    let mut problems = Vec::new();
    let Some(findings) = entries
        .get(INSPECTION_JSON)
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
    else {
        return problems;
    };
    let rows = findings
        .get("findings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    if !rows.iter().any(|r| r.get("carried_by").is_some()) {
        return problems;
    }
    let by_id: std::collections::BTreeMap<String, &Value> = rows
        .iter()
        .map(|r| (cell_text(r, "site_id"), r))
        .filter(|(id, _)| !id.is_empty())
        .collect();
    let place_of = super::counts_check::place_key_of;
    // Rows the reviewer ruled out are no problem: they neither carry nor are carried.
    let ruled_out: BTreeSet<String> = entries
        .get(FALSE_POSITIVES_JSON)
        .and_then(|b| rows_of(b).ok())
        .unwrap_or_default()
        .iter()
        .chain(rows.iter().filter(|r| cell_text(r, "is_fp") == "true"))
        .map(|r| cell_text(r, "site_id"))
        .filter(|id| !id.is_empty())
        .collect();
    for (i, row) in rows.iter().enumerate() {
        let carrier_id = cell_text(row, "carried_by");
        if carrier_id.is_empty() {
            continue;
        }
        let at = format!("findings[{i}]");
        if ruled_out.contains(&carrier_id) {
            problems.push(problem(
                INSPECTION_JSON,
                &at,
                format!("the row is carried by {carrier_id}, a ruled-out row: a false positive carries nothing"),
            ));
            continue;
        }
        if ruled_out.contains(&cell_text(row, "site_id")) {
            problems.push(problem(
                INSPECTION_JSON,
                &at,
                "a false positive is carried by another row",
            ));
        }
        let Some(carrier) = by_id.get(&carrier_id) else {
            problems.push(problem(
                INSPECTION_JSON,
                &at,
                format!(
                    "the row is carried by {carrier_id}, which is not a row of {INSPECTION_JSON}"
                ),
            ));
            continue;
        };
        if place_of(carrier) != place_of(row) {
            problems.push(problem(
                INSPECTION_JSON,
                &at,
                format!("the row is carried by {carrier_id}, a row at another place"),
            ));
        }
        if !cell_text(carrier, "carried_by").is_empty() {
            problems.push(problem(
                INSPECTION_JSON,
                &at,
                format!(
                    "the row is carried by {carrier_id}, which is itself carried by another row"
                ),
            ));
        }
        let rule = cell_text(row, "rule_id");
        let listed = cell_text(carrier, "also_matches");
        let names_it = rule == cell_text(carrier, "rule_id")
            || listed
                .split(", ")
                .any(|listed_rule| listed_rule.trim() == rule);
        if !names_it {
            problems.push(problem(
                INSPECTION_JSON,
                &at,
                format!(
                    "the row's carrier {carrier_id} does not list the rule {rule} in also_matches"
                ),
            ));
        }
    }

    // All problems: one row for each place, headed by the carrier.
    let Some(stem) = package_stem(entries) else {
        return problems;
    };
    let Some(xlsx) = entries.get(&camerata_api_types::package_paths::workbook_name(&stem)) else {
        return problems;
    };
    let Ok(grid) = super::archive::xlsx_sheet_grid(xlsx, v::ALL_PROBLEMS) else {
        return problems;
    };
    let Some(col) = grid
        .first()
        .and_then(|h| h.iter().position(|c| c == v::H_ROW_ID))
    else {
        return problems;
    };
    let shown: Vec<&str> = grid
        .iter()
        .skip(1)
        .filter_map(|r| r.get(col))
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    // The rows All problems lists: problem kinds that are not ruled out.
    let listed: Vec<&Value> = rows
        .iter()
        .filter(|r| {
            crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&cell_text(r, "kind").as_str())
        })
        .filter(|r| cell_text(r, "is_fp") != "true")
        .collect();
    let places: BTreeSet<(String, String, String, String)> =
        listed.iter().map(|r| place_of(r)).collect();
    if shown.len() != places.len() {
        problems.push(problem(
            "(workbook)",
            &format!("sheet \"{}\"", v::ALL_PROBLEMS),
            format!(
                "the sheet has {} rows and {INSPECTION_JSON} has {} places with a problem",
                shown.len(),
                places.len()
            ),
        ));
    }
    for r in &listed {
        let carried_by = cell_text(r, "carried_by");
        let id = cell_text(r, "site_id");
        if !carried_by.is_empty() && shown.contains(&id.as_str()) {
            problems.push(problem(
                "(workbook)",
                &format!("sheet \"{}\"", v::ALL_PROBLEMS),
                format!("the sheet heads a place with {id}, a row {carried_by} carries"),
            ));
        }
    }
    problems
}

/// The Fix id of every Fix the tickets of `tickets.csv` name. A ticket is one Task and lists the
/// Fix ids it covers one to a line (#690), so a Fix on two tickets is here twice.
fn ticket_fix_ids(bytes: &[u8]) -> Result<Vec<String>, String> {
    let mut reader = csv::ReaderBuilder::new().from_reader(bytes);
    let headers = reader.headers().map_err(|e| e.to_string())?.clone();
    let col = headers
        .iter()
        .position(|h| h == crate::xlsx_export::vocabulary::H_FIX_IDS)
        .ok_or_else(|| "the tickets file has no Fix ids column".to_string())?;
    let mut out = Vec::new();
    for record in reader.records() {
        let record = record.map_err(|e| e.to_string())?;
        let ids: Vec<&str> = record
            .get(col)
            .unwrap_or("")
            .lines()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .collect();
        if ids.is_empty() {
            // A ticket that names no Fix is kept as an empty id, so the caller refuses it.
            out.push(String::new());
        }
        out.extend(ids.into_iter().map(str::to_string));
    }
    Ok(out)
}

/// The Fix id of every row of the workbook's Fix plan sheet.
fn plan_fix_ids(xlsx: &[u8]) -> Result<Vec<String>, String> {
    use crate::xlsx_export::vocabulary as v;
    let grid = super::archive::xlsx_sheet_grid(xlsx, v::FIX_PLAN)?;
    let header = grid
        .first()
        .ok_or_else(|| format!("the {} sheet is empty", v::FIX_PLAN))?;
    let col = header
        .iter()
        .position(|h| h == v::H_FIX_ID)
        .ok_or_else(|| format!("the {} sheet has no {:?} column", v::FIX_PLAN, v::H_FIX_ID))?;
    Ok(grid
        .iter()
        .skip(1)
        .filter_map(|row| row.get(col))
        .filter(|id| !id.is_empty())
        .cloned()
        .collect())
}

/// A row the collapse folded into a row of another rule (`flagged_by`, no external tool) must have
/// that rule among `fix_merged_rules`, the structured list of the merged rules whose standard text
/// its fix carries. A merged rule missing from it means the library has no standard remediation
/// text for it: the export is refused and the rule is named (no open violations).
pub fn merged_rule_fix_problems(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(doc) = entries
        .get(INSPECTION_JSON)
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
    else {
        return problems;
    };
    let rows = doc
        .get("findings")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    for (i, row) in rows.iter().enumerate() {
        let own = cell_text(row, "rule_id");
        let covered: BTreeSet<String> = row
            .get("fix_merged_rules")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_ascii_uppercase)
                    .collect()
            })
            .unwrap_or_default();
        let mut named: BTreeSet<String> = BTreeSet::new();
        for b in row
            .get("flagged_by")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let rule = cell_text(b, "rule_id");
            if rule.is_empty()
                || rule.eq_ignore_ascii_case(&own)
                || !cell_text(b, "tool").is_empty()
                || !named.insert(rule.to_ascii_uppercase())
            {
                continue;
            }
            if !covered.contains(&rule.to_ascii_uppercase()) {
                problems.push(problem(
                    INSPECTION_JSON,
                    &format!("findings[{i}].fix"),
                    format!(
                        "the rule {rule} was merged into this row and the rule library has no \
                         standard remediation text for it"
                    ),
                ));
            }
        }
    }
    problems
}

/// Over the rows in memory: the PDF's escalation list has one entry for each place that holds an
/// escalated row (an escalation slot) and none twice, and the top three are three distinct Fixes
/// that are Fixes of `json/inspection.json`.
pub fn fix_report_problems(report: &AuditReportJson, findings: &FindingsExport) -> Vec<Problem> {
    let mut problems = Vec::new();
    let slots: BTreeSet<(String, String, String)> = findings
        .findings
        .iter()
        .filter_map(|r| serde_json::to_value(r).ok())
        .filter(|r| cell_text(r, "escalated") == "true")
        .map(|r| {
            (
                cell_text(&r, "repo"),
                cell_text(&r, "path"),
                cell_text(&r, "line"),
            )
        })
        .collect();
    let entries: Vec<(String, String, String)> = report
        .escalations
        .items
        .iter()
        .map(|i| (i.repo.clone(), i.path.clone(), i.line.to_string()))
        .collect();
    let listed: BTreeSet<&(String, String, String)> = entries.iter().collect();
    if listed.len() != entries.len() {
        problems.push(problem(
            "PDF data",
            "escalations",
            "the escalation list names one place more than once",
        ));
    }
    if entries.len() != slots.len() {
        problems.push(problem(
            "PDF data",
            "escalations",
            format!(
                "the escalation list has {} entries and {INSPECTION_JSON} has {} escalated places",
                entries.len(),
                slots.len()
            ),
        ));
    }
    let fix_ids: BTreeSet<&str> = findings.fixes.iter().map(|f| f.id.as_str()).collect();
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for item in &report.three_things.items {
        if item.fix_id.is_empty() {
            continue;
        }
        if !seen.insert(item.fix_id.as_str()) {
            problems.push(problem(
                "PDF data",
                "three_things",
                format!("the top three names the Fix {} twice", item.fix_id),
            ));
        }
        if !fix_ids.contains(item.fix_id.as_str()) {
            problems.push(problem(
                "PDF data",
                "three_things",
                format!(
                    "the top three names the Fix {}, which is not a Fix",
                    item.fix_id
                ),
            ));
        }
    }
    problems
}
