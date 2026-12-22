//! Every printed fix belongs to the finding its heading names (#1772).
//!
//! Read from the package's own files, not from the code that chose the texts: the PDF's list of
//! the most serious problems and the All problems sheet are held against the rows of
//! `json/all_findings.json`. Under a heading stands the text of a row with that heading at that
//! place, or a text that says whose it is ("Written for ...", "Also flagged as ..."), or, when
//! the place has no text at all, the sentence that says so. A critical or high problem never
//! stands there with nothing.
//!
//! The tickets are not held here: a ticket is written for a Fix and its heading is the Fix's.

use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::archive::xlsx_sheet_grid;
use super::counts_check::{array_of, column_of, problem, text};
use super::Problem;
use crate::report_export::AuditReportJson;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::ALL_FINDINGS_JSON;

type Entries = BTreeMap<String, Vec<u8>>;

const WRITTEN_FOR: &str = "Written for ";
const ALSO_FLAGGED: &str = "Also flagged as ";
const PDF: &str = "PDF data";

/// A text without its code marks and line breaks, so a cut, plain copy compares with the full one.
fn flat(text: &str) -> String {
    text.replace('`', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The text a surface printed, without the mark of a cut.
fn printed(text: &str) -> String {
    flat(text).trim_end_matches("...").trim_end().to_string()
}

/// The fix a row carries: the one written for its place, else its rule's.
fn fix_of(row: &Value) -> String {
    let own = flat(&text(row, "fix_specific"));
    if own.is_empty() {
        flat(&text(row, "fix"))
    } else {
        own
    }
}

type Place = (String, String, String);

fn place_of(row: &Value) -> Place {
    let line = row.get("line").and_then(Value::as_u64).unwrap_or(0);
    (text(row, "repo"), text(row, "path"), line.to_string())
}

/// Why `said` may not stand under a heading whose rows are `own`; `None` when it may. `all` are
/// the rows a text that names its owner is looked up in.
fn wrong(said: &str, own: &[&Value], all: &[Value], must_say: bool) -> Option<&'static str> {
    let said = printed(said);
    let has_text = own.iter().any(|r| !fix_of(r).is_empty());
    if said.is_empty() {
        return (must_say || has_text).then_some("has nothing under \"What to do\"");
    }
    if own.iter().any(|r| fix_of(r).starts_with(&said)) {
        return None;
    }
    if has_text {
        return Some("stands over the fix of another problem");
    }
    if printed(v::NO_FIX_WRITTEN) == said {
        return None;
    }
    // A borrowed text says whose it is, and that row has it.
    let borrowed = |prefix: &str| {
        let rest = said.strip_prefix(prefix)?;
        Some(all.iter().any(|r| {
            let fix = fix_of(r);
            // The owner's name can hold ": " itself, so every one is tried as the end of it.
            !fix.is_empty()
                && rest
                    .match_indices(": ")
                    .any(|(i, _)| starts_alike(&fix, &rest[i + 2..]))
        }))
    };
    match borrowed(WRITTEN_FOR).or_else(|| borrowed(ALSO_FLAGGED)) {
        Some(true) => None,
        _ => Some("stands over the fix of another problem, or of none, and does not say so"),
    }
}

/// Whether one text opens with the other: the printed one can be cut or go on with the text of a
/// further rule.
fn starts_alike(fix: &str, said: &str) -> bool {
    !said.is_empty() && (fix.starts_with(said) || said.starts_with(fix))
}

fn pdf_problems(report: &AuditReportJson, rows: &[Value]) -> Vec<Problem> {
    let mut at: HashMap<(Place, String), Vec<&Value>> = HashMap::new();
    for r in rows {
        at.entry((place_of(r), text(r, "headline")))
            .or_default()
            .push(r);
    }
    let mut out = Vec::new();
    for item in &report.escalations.items {
        let place = (item.repo.clone(), item.path.clone(), item.line.to_string());
        let why = match at.get(&(place, item.headline.clone())) {
            None => Some("is the heading of no problem at that place"),
            Some(own) => wrong(&item.what_to_do, own, rows, true),
        };
        if let Some(why) = why {
            out.push(problem(
                PDF,
                &format!("the most serious problems, {}", item.place),
                format!("the heading {:?} {why}", item.headline),
            ));
        }
    }
    out
}

fn sheet_problems(xlsx_name: &str, xlsx: &[u8], rows: &[Value]) -> Vec<Problem> {
    // A sheet that cannot be read is refused by the recount.
    let Ok(grid) = xlsx_sheet_grid(xlsx, v::ALL_PROBLEMS) else {
        return Vec::new();
    };
    let (Some(id), Some(what)) = (
        column_of(&grid, v::H_ROW_ID),
        column_of(&grid, v::H_WHAT_TO_DO_HERE),
    ) else {
        return Vec::new();
    };
    let by_id: HashMap<String, &Value> = rows.iter().map(|r| (text(r, "site_id"), r)).collect();
    let mut out = Vec::new();
    for cells in grid.iter().skip(1) {
        let cell = |at: usize| cells.get(at).map_or("", String::as_str);
        let Some(row) = by_id.get(cell(id)) else {
            continue;
        };
        let said = flat(cell(what));
        let fix = fix_of(row);
        // The cell goes on with what the other rules at the place ask for.
        let why = if !fix.is_empty() {
            (!starts_alike(&fix, &said)).then_some("does not open with its own fix")
        } else {
            let serious = matches!(text(row, "severity").as_str(), "critical" | "high");
            wrong(&said, &[row], rows, serious)
        };
        if let Some(why) = why {
            out.push(problem(
                xlsx_name,
                &format!("sheet {:?}, row {}", v::ALL_PROBLEMS, cell(id)),
                format!("the problem {:?} {why}", text(row, "headline")),
            ));
        }
    }
    out
}

pub(super) fn problems(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    // A package whose rows cannot be read is refused by the recount.
    let Ok(rows) = array_of(entries, ALL_FINDINGS_JSON) else {
        return Vec::new();
    };
    let mut out = pdf_problems(report, &rows);
    if let Some(stem) = super::consistency::package_stem(entries) {
        let name = camerata_api_types::package_paths::workbook_name(&stem);
        if let Some(xlsx) = entries.get(&name) {
            out.extend(sheet_problems(&name, xlsx, &rows));
        }
    }
    out
}
