//! The framework references parity check (#488): the references of every finding agree across
//! `json/inspection.json`, `json/all-findings.json`, `csv/all-findings.csv` and the workbook's All
//! problems and Fix plan sheets, and the disclaimer sits where the package shows references and
//! nowhere else.
//!
//! The JSON is the reference: each entry's `label` must be the fixed text form of its own fields
//! ([`crate::framework_refs::label`]); the CSV cell must be those labels joined with "; "; an All
//! problems row must list every label of the rows at its place, each once, in the order every
//! surface uses; a Fix plan row every label of the rows of its Fix. A removed, added, reordered or
//! changed label in any one file refuses the package, naming the finding (its Row id) or the Fix
//! and the file.
//!
//! The switch is checked too: either no file carries a reference, the column or the note, or
//! every finding row carries the field, both sheets carry the column, and the disclaimer is
//! `json/inspection.json`'s `framework_references_note` and the row above All problems' header.

use std::collections::BTreeMap;

use camerata_api_types::package_paths::{
    ALL_FINDINGS_CSV, ALL_FINDINGS_JSON, FALSE_POSITIVES_JSON, INSPECTION_JSON,
};
use camerata_rules::FRAMEWORK_REFERENCES_DISCLAIMER;
use serde_json::Value;

use super::report::Problem;
use crate::framework_refs::{self as refs, FrameworkReference, FIELD, NOTE_FIELD};
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;

const CHECK: &str = "framework references";

fn problem(file: &str, location: &str, message: impl AsRef<str>) -> Problem {
    Problem::new(file, location, message, None)
}

pub(super) fn text(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

/// One finding's references as its JSON row holds them: `None` when the row has no field, an
/// error when the field is not a list of well formed references.
pub(super) fn row_refs(row: &Value) -> Option<Result<Vec<FrameworkReference>, String>> {
    let value = row.get(FIELD)?;
    Some(
        serde_json::from_value::<Vec<FrameworkReference>>(value.clone())
            .map_err(|e| format!("the {FIELD} field is not a list of references: {e}")),
    )
}

/// The rows of a JSON array file, or of `json/inspection.json`'s `findings`.
pub(super) fn json_rows(bytes: &[u8], findings_key: bool) -> Option<Vec<Value>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let rows = if findings_key {
        value.get("findings")?.as_array()?.clone()
    } else {
        value.as_array()?.clone()
    };
    Some(rows)
}

/// The labels of `refs`, in their order.
fn labels_of(refs: &[FrameworkReference]) -> Vec<String> {
    refs::labels(refs)
}

/// The labels of a workbook cell (one per line) or a CSV cell (joined with "; ").
fn split_cell(cell: &str, separator: &str) -> Vec<String> {
    if cell.is_empty() {
        return Vec::new();
    }
    cell.split(separator).map(str::to_string).collect()
}

/// The references of `rows`, each label once, in the order every surface lists them.
fn union_sorted(rows: &[&Value], by_id: &BTreeMap<String, Vec<FrameworkReference>>) -> Vec<String> {
    let mut out: Vec<FrameworkReference> = Vec::new();
    for row in rows {
        for r in by_id.get(&text(row, "site_id")).into_iter().flatten() {
            if !out.iter().any(|seen| seen.label == r.label) {
                out.push(r.clone());
            }
        }
    }
    if let Ok(registry) = refs::registry() {
        refs::sort(&mut out, registry);
    }
    labels_of(&out)
}

/// The check over a whole package. Missing or unreadable files are other checks' to report; a
/// package with no reference anywhere passes.
pub fn archive_problems(entries: &Entries) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(inspection) = entries
        .get(INSPECTION_JSON)
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
    else {
        return problems;
    };
    let rows: Vec<Value> = inspection
        .get("findings")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();

    // The JSON rows: each label is its entry's fixed text, and the switch is all or nothing.
    let mut by_id: BTreeMap<String, Vec<FrameworkReference>> = BTreeMap::new();
    let mut with_field = 0usize;
    for (i, row) in rows.iter().enumerate() {
        let id = text(row, "site_id");
        let at = format!("findings[{i}] (Row id {id})");
        match row_refs(row) {
            None => {}
            Some(Err(e)) => problems.push(problem(INSPECTION_JSON, &at, e)),
            Some(Ok(list)) => {
                with_field += 1;
                for entry in &list {
                    let want =
                        refs::label(&entry.framework_name, &entry.reference, &entry.relation);
                    if entry.label != want {
                        problems.push(problem(
                            INSPECTION_JSON,
                            &at,
                            format!(
                                "the framework reference label {:?} is not the fixed form of its \
                                 own fields ({want:?})",
                                entry.label
                            ),
                        ));
                    }
                }
                by_id.insert(id, list);
            }
        }
    }
    let shown = with_field > 0;
    if shown && with_field != rows.len() {
        problems.push(problem(
            INSPECTION_JSON,
            CHECK,
            format!(
                "{with_field} of {} findings carry {FIELD}: a package that shows framework \
                 references carries the field on every finding",
                rows.len()
            ),
        ));
    }
    let any_reference = by_id.values().any(|list| !list.is_empty());
    let note = inspection.get(NOTE_FIELD);
    match (any_reference, note) {
        (true, Some(Value::String(n))) if n == FRAMEWORK_REFERENCES_DISCLAIMER => {}
        (true, _) => problems.push(problem(
            INSPECTION_JSON,
            NOTE_FIELD,
            "findings carry framework references and the disclaimer is not the fixed sentence",
        )),
        (false, Some(_)) => problems.push(problem(
            INSPECTION_JSON,
            NOTE_FIELD,
            "the disclaimer is present and no finding carries a framework reference",
        )),
        (false, None) => {}
    }
    if shown && !any_reference {
        problems.push(problem(
            INSPECTION_JSON,
            CHECK,
            format!("every finding carries an empty {FIELD}: a package with no reference carries no field"),
        ));
    }

    problems.extend(all_findings_json_problems(entries, &by_id));
    problems.extend(csv_problems(entries, &by_id, shown));
    problems.extend(workbook_problems(entries, &rows, &by_id, shown));
    problems
}

/// `json/all-findings.json` (and the ruled out dataset): the same references for each finding.
fn all_findings_json_problems(
    entries: &Entries,
    by_id: &BTreeMap<String, Vec<FrameworkReference>>,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let shown = !by_id.is_empty();
    for file in [ALL_FINDINGS_JSON, FALSE_POSITIVES_JSON] {
        let Some(rows) = entries.get(file).and_then(|b| json_rows(b, false)) else {
            continue;
        };
        for (i, row) in rows.iter().enumerate() {
            let id = text(row, "site_id");
            let at = format!("row {} (Row id {id})", i + 1);
            match (row_refs(row), shown) {
                (None, false) => {}
                (None, true) => problems.push(problem(
                    file,
                    &at,
                    format!("the finding has no {FIELD} field and the package shows them"),
                )),
                (Some(_), false) => problems.push(problem(
                    file,
                    &at,
                    format!("the finding carries {FIELD} and {INSPECTION_JSON} shows none"),
                )),
                (Some(Err(e)), true) => problems.push(problem(file, &at, e)),
                (Some(Ok(list)), true) => {
                    // A ruled out row is in no other file; its own entries are still checked.
                    if let Some(want) = by_id.get(&id) {
                        if labels_of(&list) != labels_of(want) {
                            problems.push(problem(
                                file,
                                &at,
                                format!(
                                    "the finding's framework references differ from \
                                     {INSPECTION_JSON}"
                                ),
                            ));
                        }
                    }
                }
            }
        }
    }
    problems
}

/// `csv/all-findings.csv`: the column is there exactly when the package shows references, and
/// each cell is the finding's labels joined with "; " (a formula leader neutralized).
fn csv_problems(
    entries: &Entries,
    by_id: &BTreeMap<String, Vec<FrameworkReference>>,
    shown: bool,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(bytes) = entries.get(ALL_FINDINGS_CSV) else {
        return problems;
    };
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(bytes.as_slice());
    let Ok(headers) = reader.headers().cloned() else {
        return problems;
    };
    let column = headers.iter().position(|h| h == FIELD);
    let id_column = headers.iter().position(|h| h == "site_id");
    match (column, shown) {
        (None, false) => return problems,
        (None, true) => {
            problems.push(problem(
                ALL_FINDINGS_CSV,
                "header",
                format!("the CSV has no {FIELD} column and the package shows framework references"),
            ));
            return problems;
        }
        (Some(_), false) => {
            problems.push(problem(
                ALL_FINDINGS_CSV,
                "header",
                format!("the CSV has a {FIELD} column and {INSPECTION_JSON} shows none"),
            ));
            return problems;
        }
        (Some(_), true) => {}
    }
    let (Some(column), Some(id_column)) = (column, id_column) else {
        return problems;
    };
    for (i, record) in reader.records().enumerate() {
        let Ok(record) = record else { break };
        let id = record.get(id_column).unwrap_or("").to_string();
        let Some(want) = by_id.get(&id) else {
            continue;
        };
        let cell = record.get(column).unwrap_or("");
        let joined = labels_of(want).join(refs::CSV_SEPARATOR);
        let want_cell = crate::csv_cell::neutralize(&joined);
        if cell != want_cell {
            let got = split_cell(cell, refs::CSV_SEPARATOR);
            problems.push(problem(
                ALL_FINDINGS_CSV,
                &format!("row {} (Row id {id})", i + 1),
                format!(
                    "the finding's framework references differ from {INSPECTION_JSON}: the CSV \
                     lists {} and the JSON {}",
                    got.len(),
                    want.len()
                ),
            ));
        }
    }
    problems
}

/// The workbook's All problems and Fix plan sheets.
fn workbook_problems(
    entries: &Entries,
    rows: &[Value],
    by_id: &BTreeMap<String, Vec<FrameworkReference>>,
    shown: bool,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(stem) = super::consistency::package_stem(entries) else {
        return problems;
    };
    let workbook = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&workbook) else {
        return problems;
    };
    // The rows All problems lists: problem kinds that are not ruled out, grouped by place.
    let listed: Vec<&Value> = rows
        .iter()
        .filter(|r| {
            crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS.contains(&text(r, "kind").as_str())
        })
        .filter(|r| text(r, "is_fp") != "true")
        .collect();
    let mut places: BTreeMap<(String, String, String, String), Vec<&Value>> = BTreeMap::new();
    for r in &listed {
        places
            .entry(super::counts_check::place_key_of(r))
            .or_default()
            .push(r);
    }
    let row_by_id: BTreeMap<String, &Value> =
        listed.iter().map(|r| (text(r, "site_id"), *r)).collect();

    // All problems: the note above the header, the column and each place's cell.
    if let Ok(raw) = super::archive::xlsx_sheet_grid_with_notes(xlsx, v::ALL_PROBLEMS) {
        let notes: Vec<&str> = raw
            .iter()
            .take_while(|row| super::archive::is_note_row(row))
            .filter_map(|row| row.first().map(String::as_str))
            .collect();
        let has_note = notes.contains(&FRAMEWORK_REFERENCES_DISCLAIMER);
        let sheet = format!("{workbook} sheet \"{}\"", v::ALL_PROBLEMS);
        if shown && !has_note {
            problems.push(problem(
                &sheet,
                "above the header",
                "the sheet shows framework references and the disclaimer is not above its header",
            ));
        }
        if !shown && !notes.is_empty() {
            problems.push(problem(
                &sheet,
                "above the header",
                "the sheet carries a note above its header and the package shows no framework reference",
            ));
        }
    }
    let sheet_check = |name: &str,
                       id_header: &str,
                       want_of: &dyn Fn(&str) -> Option<Vec<String>>,
                       problems: &mut Vec<Problem>| {
        let Ok(grid) = super::archive::xlsx_sheet_grid(xlsx, name) else {
            return;
        };
        let sheet = format!("{workbook} sheet \"{name}\"");
        let Some(header) = grid.first() else {
            return;
        };
        let column = header.iter().position(|h| h == v::H_FRAMEWORK_REFERENCES);
        match (column, shown) {
            (None, false) => return,
            (None, true) => {
                problems.push(problem(
                    &sheet,
                    "header",
                    format!(
                        "the sheet has no {:?} column and the package shows framework references",
                        v::H_FRAMEWORK_REFERENCES
                    ),
                ));
                return;
            }
            (Some(_), false) => {
                problems.push(problem(
                    &sheet,
                    "header",
                    format!(
                        "the sheet has a {:?} column and {INSPECTION_JSON} shows none",
                        v::H_FRAMEWORK_REFERENCES
                    ),
                ));
                return;
            }
            (Some(_), true) => {}
        }
        let (Some(column), Some(id_column)) = (column, header.iter().position(|h| h == id_header))
        else {
            return;
        };
        for (i, row) in grid.iter().enumerate().skip(1) {
            let id = row.get(id_column).map(String::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let Some(want) = want_of(id) else {
                continue;
            };
            let cell = row.get(column).map(String::as_str).unwrap_or("");
            let printed =
                crate::xlsx_export::listed_cell(&want, refs::CELL_SEPARATOR, "references");
            if split_cell(cell, refs::CELL_SEPARATOR) != split_cell(&printed, refs::CELL_SEPARATOR)
            {
                problems.push(problem(
                    &sheet,
                    &format!("row {} ({id_header} {id})", i + 1),
                    format!("the framework references differ from {INSPECTION_JSON}"),
                ));
            }
        }
    };
    let place_want = |id: &str| -> Option<Vec<String>> {
        let rep = row_by_id.get(id)?;
        let members = places.get(&super::counts_check::place_key_of(rep))?;
        Some(union_sorted(members, by_id))
    };
    sheet_check(v::ALL_PROBLEMS, v::H_ROW_ID, &place_want, &mut problems);
    let fix_want = |fix_id: &str| -> Option<Vec<String>> {
        let members: Vec<&Value> = listed
            .iter()
            .copied()
            .filter(|r| text(r, "fix_id") == fix_id)
            .collect();
        Some(union_sorted(&members, by_id))
    };
    sheet_check(v::FIX_PLAN, v::H_FIX_ID, &fix_want, &mut problems);
    problems
}

#[cfg(test)]
#[path = "framework_refs_check_tests.rs"]
pub(super) mod tests;
