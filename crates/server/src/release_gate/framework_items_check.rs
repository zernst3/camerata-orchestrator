//! The framework items agreement (#490), part of the framework reference parity check: the
//! package's framework items agree across the workbook's Framework items sheet,
//! `json/inspection.json`'s `framework_items`, the PDF's paragraph and its data, and each item's
//! problems are exactly the problems whose references (#488) name it.
//!
//! The gate does not trust any of the four: it recomputes the items from the package's own files
//! with the one producer ([`crate::framework_items::items_of_places`]), the places being All
//! problems' rows in its order and each place's references those of the rows of
//! `json/inspection.json` at it. A changed count, a removed or added Row id, a row or sentence for
//! an item no problem relates to, a "none found" row: any difference refuses the package, naming
//! the file and the item.

use std::collections::BTreeMap;

use camerata_api_types::package_paths::INSPECTION_JSON;
use camerata_rules::{FRAMEWORK_LIMITS_NOTE, FRAMEWORK_REFERENCES_DISCLAIMER};
use serde_json::Value;

use super::framework_refs_check::{json_rows, row_refs, text};
use super::report::Problem;
use super::text_style::PdfText;
use crate::framework_items::{self as items, FrameworkItem, FIELD};
use crate::framework_refs::FrameworkReference;
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;

/// The start of a long value, so a refusal names the difference without printing a whole list.
fn short(value: &str) -> String {
    const MAX: usize = 120;
    match value.char_indices().nth(MAX) {
        Some((end, _)) => format!("{}...", &value[..end]),
        None => value.to_string(),
    }
}

/// The opening every sentence of the PDF's paragraph shares.
const SENTENCE_START: &str = "Findings in this inspection relate to ";

fn problem(file: &str, location: &str, message: impl AsRef<str>) -> Problem {
    Problem::new(file, location, message, None)
}

/// "EU AI Act, Article 50": how a problem names an item.
fn item_name(item: &FrameworkItem) -> String {
    format!(
        "{}, {}",
        items::framework_name(&item.framework),
        item.reference
    )
}

/// The items the package's own files say it has: All problems' Row ids in order, each place's
/// references from `json/inspection.json`. `None` when either file cannot be read (other checks
/// report that).
fn expected_items(entries: &Entries) -> Option<Vec<FrameworkItem>> {
    let rows = json_rows(entries.get(INSPECTION_JSON)?, true)?;
    let stem = super::consistency::package_stem(entries)?;
    let xlsx = entries.get(&camerata_api_types::package_paths::workbook_name(&stem))?;
    let grid = super::archive::xlsx_sheet_grid(xlsx, v::ALL_PROBLEMS).ok()?;
    let id_at = grid.first()?.iter().position(|h| h == v::H_ROW_ID)?;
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
    let refs_by_id: BTreeMap<String, Vec<FrameworkReference>> = listed
        .iter()
        .filter_map(|r| Some((text(r, "site_id"), row_refs(r)?.ok()?)))
        .collect();
    let ids: Vec<String> = grid
        .iter()
        .skip(1)
        .filter_map(|row| row.get(id_at).filter(|id| !id.is_empty()).cloned())
        .collect();
    let place_refs: Vec<(&str, Vec<&FrameworkReference>)> = ids
        .iter()
        .map(|id| {
            let members = row_by_id
                .get(id)
                .and_then(|rep| places.get(&super::counts_check::place_key_of(rep)))
                .map_or(&[][..], Vec::as_slice);
            let refs = members
                .iter()
                .flat_map(|m| refs_by_id.get(&text(m, "site_id")).into_iter().flatten())
                .collect();
            (id.as_str(), refs)
        })
        .collect();
    Some(items::items_of_places(place_refs))
}

/// How `found` differs from `want`, item by item: the first difference of each item.
fn item_differences(want: &[FrameworkItem], found: &[FrameworkItem]) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in want {
        let name = item_name(item);
        match found
            .iter()
            .find(|f| f.framework == item.framework && f.reference == item.reference)
        {
            None => out.push((name, "the item is missing".to_string())),
            Some(f) if f.finding_ids.len() != item.finding_ids.len() => out.push((
                name,
                format!(
                    "it lists {} problems and {} relate to it",
                    f.finding_ids.len(),
                    item.finding_ids.len()
                ),
            )),
            Some(f) if f.finding_ids != item.finding_ids => out.push((
                name,
                format!(
                    "its Row ids are {:?} and the problems that relate to it are {:?}",
                    short(&f.finding_ids.join(", ")),
                    short(&item.finding_ids.join(", "))
                ),
            )),
            Some(f) if f.relation != item.relation => out.push((
                name,
                format!("its relation is {:?}, not {:?}", f.relation, item.relation),
            )),
            Some(f) if f.title != item.title => out.push((
                name,
                format!("its title is {:?}, not {:?}", f.title, item.title),
            )),
            Some(_) => {}
        }
    }
    for f in found {
        if !want
            .iter()
            .any(|w| w.framework == f.framework && w.reference == f.reference)
        {
            out.push((
                item_name(f),
                "no problem of the package relates to this item".to_string(),
            ));
        }
    }
    if out.is_empty() && want != found {
        out.push((
            "the list".to_string(),
            "the items are not in the registry's order, then natural order".to_string(),
        ));
    }
    out
}

/// The check over a zip: `json/inspection.json`'s `framework_items`, the Framework items sheet
/// and, when the PDF's text can be read, its paragraph.
pub fn archive_problems(
    entries: &Entries,
    pdf_text: Option<&str>,
    pdf_pages: &BTreeMap<String, PdfText>,
) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(want) = expected_items(entries) else {
        return problems;
    };
    problems.extend(json_problems(entries, &want));
    problems.extend(sheet_problems(entries, &want));
    match pdf_text {
        Some(text) => problems.extend(pdf_text_problems("the PDF", text, &want)),
        None => {
            for (name, pages) in pdf_pages {
                if let PdfText::Pages(pages) = pages {
                    problems.extend(pdf_text_problems(name, &pages.join("\n"), &want));
                }
            }
        }
    }
    problems
}

/// `json/inspection.json`'s `framework_items`: absent with no item, else exactly the items.
fn json_problems(entries: &Entries, want: &[FrameworkItem]) -> Vec<Problem> {
    let Some(doc) = entries
        .get(INSPECTION_JSON)
        .and_then(|b| serde_json::from_slice::<Value>(b).ok())
    else {
        return Vec::new();
    };
    match (doc.get(FIELD), want.is_empty()) {
        (None, true) => Vec::new(),
        (Some(_), true) => vec![problem(
            INSPECTION_JSON,
            FIELD,
            "the package lists framework items and no problem relates to a framework item",
        )],
        (None, false) => vec![problem(
            INSPECTION_JSON,
            FIELD,
            format!(
                "the field is missing and {} framework items relate to the package's problems",
                want.len()
            ),
        )],
        (Some(value), false) => match serde_json::from_value::<Vec<FrameworkItem>>(value.clone()) {
            Err(e) => vec![problem(
                INSPECTION_JSON,
                FIELD,
                format!("the field is not a list of framework items: {e}"),
            )],
            Ok(found) => item_differences(want, &found)
                .into_iter()
                .map(|(item, why)| problem(INSPECTION_JSON, &format!("{FIELD}: {item}"), why))
                .collect(),
        },
    }
}

/// The workbook's Framework items sheet: there exactly when there is an item, the two fixed
/// sentences above it, and one row per item.
fn sheet_problems(entries: &Entries, want: &[FrameworkItem]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let Some(stem) = super::consistency::package_stem(entries) else {
        return problems;
    };
    let workbook = camerata_api_types::package_paths::workbook_name(&stem);
    let Some(xlsx) = entries.get(&workbook) else {
        return problems;
    };
    let sheet = format!("{workbook} sheet \"{}\"", v::FRAMEWORK_ITEMS);
    let has_sheet = super::archive::xlsx_sheet_names(xlsx)
        .is_ok_and(|names| names.iter().any(|n| n == v::FRAMEWORK_ITEMS));
    match (has_sheet, want.is_empty()) {
        (false, true) => return problems,
        (true, true) => {
            problems.push(problem(
                &sheet,
                "the sheet",
                "the workbook has a Framework items sheet and no problem relates to a framework item",
            ));
            return problems;
        }
        (false, false) => {
            problems.push(problem(
                &sheet,
                "the sheet",
                format!(
                    "the sheet is missing and {} framework items relate to the package's problems",
                    want.len()
                ),
            ));
            return problems;
        }
        (true, false) => {}
    }
    let Ok(raw) = super::archive::xlsx_sheet_grid_with_notes(xlsx, v::FRAMEWORK_ITEMS) else {
        return problems;
    };
    let notes: Vec<&str> = raw
        .iter()
        .take_while(|row| super::archive::is_note_row(row))
        .filter_map(|row| row.first().map(String::as_str))
        .collect();
    if notes != [FRAMEWORK_REFERENCES_DISCLAIMER, FRAMEWORK_LIMITS_NOTE] {
        problems.push(problem(
            &sheet,
            "above the header",
            "the disclaimer and the limits note are not above the table, in that order",
        ));
    }
    let grid = &raw[notes.len()..];
    let Some(header) = grid.first() else {
        return problems;
    };
    let want_header = [
        v::H_FRAMEWORK,
        v::H_REFERENCE,
        v::H_TITLE,
        v::H_RELATION,
        v::H_PROBLEMS,
        v::H_ROW_IDS,
    ];
    // The columns, then the link back to Start here every sheet carries.
    if header.len() < want_header.len()
        || header[..want_header.len()]
            .iter()
            .map(String::as_str)
            .ne(want_header)
    {
        problems.push(problem(
            &sheet,
            "header",
            format!("the columns are {header:?}, not {want_header:?}"),
        ));
        return problems;
    }
    let body: Vec<&Vec<String>> = grid
        .iter()
        .skip(1)
        .filter(|r| r.iter().any(|c| !c.is_empty()))
        .collect();
    for (i, row) in body.iter().enumerate() {
        let at = format!("row {}", notes.len() + i + 2);
        let cell = |c: usize| row.get(c).map(String::as_str).unwrap_or("");
        let Some(item) = want.get(i) else {
            problems.push(problem(
                &sheet,
                &at,
                format!(
                    "{}, {}: no problem of the package relates to this item",
                    cell(0),
                    cell(1)
                ),
            ));
            continue;
        };
        let name = item_name(item);
        let count_ok = cell(4)
            .parse::<f64>()
            .is_ok_and(|n| n == item.finding_ids.len() as f64);
        let expected = [
            (0, items::framework_name(&item.framework)),
            (1, item.reference.clone()),
            (2, item.title.clone()),
            (3, item.relation.clone()),
            (5, items::ids_cell(item)),
        ];
        if !count_ok {
            problems.push(problem(
                &sheet,
                &at,
                format!(
                    "{name}: the sheet counts {:?} problems and {} relate to it",
                    cell(4),
                    item.finding_ids.len()
                ),
            ));
        }
        for (c, value) in expected {
            if cell(c) != value {
                problems.push(problem(
                    &sheet,
                    &at,
                    format!(
                        "{name}: the {} cell is {:?}, not {:?}",
                        want_header[c],
                        short(cell(c)),
                        short(&value)
                    ),
                ));
            }
        }
    }
    if body.len() < want.len() {
        for item in &want[body.len()..] {
            problems.push(problem(
                &sheet,
                "after the last row",
                format!("{}: the item is missing", item_name(item)),
            ));
        }
    }
    problems
}

/// The PDF's paragraph in its text: each sentence once, no other sentence of its form, and the
/// disclaimer, exactly when there is an item.
fn pdf_text_problems(file: &str, pdf_text: &str, want: &[FrameworkItem]) -> Vec<Problem> {
    let mut problems = Vec::new();
    let text = pdf_text.split_whitespace().collect::<Vec<_>>().join(" ");
    let sentences = items::pdf_sentences(want);
    for sentence in &sentences {
        let n = text.matches(sentence.as_str()).count();
        if n != 1 {
            problems.push(problem(
                file,
                "framework items paragraph",
                format!("the PDF says {sentence:?} {n} times, not once"),
            ));
        }
    }
    let all = text.matches(SENTENCE_START).count();
    if all != sentences.len() {
        problems.push(problem(
            file,
            "framework items paragraph",
            format!(
                "the PDF has {all} sentences that say how many framework items findings relate \
                 to, and the package has {} frameworks with an item",
                sentences.len()
            ),
        ));
    }
    if !want.is_empty() {
        let disclaimer = FRAMEWORK_REFERENCES_DISCLAIMER
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if !text.contains(&disclaimer) {
            problems.push(problem(
                file,
                "framework items paragraph",
                "the PDF lists framework items and does not carry the disclaimer",
            ));
        }
    }
    problems
}

/// The PDF's data (before the PDF is compiled): its `framework_items` paragraph is the one the
/// package's files make, and absent when they make none.
pub fn pdf_data_problems(entries: &Entries, data_json: &str) -> Vec<Problem> {
    const DATA: &str = "PDF data (data.json)";
    let Some(want) = expected_items(entries) else {
        return Vec::new();
    };
    let Ok(data) = serde_json::from_str::<Value>(data_json) else {
        return Vec::new();
    };
    let want_paragraph = crate::report_export::FrameworkItemsPdfJson::of(&want)
        .map(|p| serde_json::to_value(p).expect("the paragraph serializes"));
    match (data.get(FIELD), want_paragraph) {
        (None, None) => Vec::new(),
        (Some(_), None) => vec![problem(
            DATA,
            FIELD,
            "the PDF has a framework items paragraph and no problem relates to a framework item",
        )],
        (None, Some(_)) => vec![problem(
            DATA,
            FIELD,
            format!(
                "the PDF has no framework items paragraph and {} framework items relate to the \
                 package's problems",
                want.len()
            ),
        )],
        (Some(found), Some(want_paragraph)) if *found != want_paragraph => vec![problem(
            DATA,
            FIELD,
            format!("the paragraph is {found} and the package's files make {want_paragraph}"),
        )],
        (Some(_), Some(_)) => Vec::new(),
    }
}

#[cfg(test)]
#[path = "framework_items_check_tests.rs"]
mod tests;
