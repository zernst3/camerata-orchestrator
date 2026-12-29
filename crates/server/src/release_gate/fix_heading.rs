//! Every printed fix belongs to the finding its heading names (#1772).
//!
//! Two things are held, both read from the package's own files:
//!
//! * the fix written for a row is still the first text of that row, in the rows of the data files
//!   and in the PDF's list of the most serious problems. It is held against the fixes as they were
//!   before the export put anything beside them ([`OwnFix`]): comparing the files with each other
//!   cannot find a text that moved in all of them;
//! * the PDF's list and the All problems sheet say what the rows of `json/all_findings.json` say.
//!   Under a heading stands the text of a row with that heading at that place, or a text that says
//!   whose it is ("Flagged as ...", "Also flagged as ...", "Written for ..."), or, when the place
//!   has no text at all, the sentence that says so. A critical or high problem never stands there
//!   with nothing.
//!
//! The tickets are not held here: a ticket is written for a Fix and its heading is the Fix's.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};

use serde_json::Value;

use super::archive::sheet_grid;
use super::counts_check::{array_of, column_of, problem, text};
use super::reading::{count, json_of, Rows, Work};
use super::Problem;
use crate::onboard::ScanReport;
use crate::report_export::heading_fix::{is_copied_guidance, WRITTEN_FOR_CAPTURE};
use crate::report_export::AuditReportJson;
use crate::xlsx_export::vocabulary as v;
use camerata_api_types::package_paths::{ALL_FINDINGS_JSON, INSPECTION_JSON};

type Entries = BTreeMap<String, Vec<u8>>;

const WRITTEN_FOR: &str = "Written for ";
const FLAGGED: &str = "Flagged as ";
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

/// What a row had as its fix before the export put anything beside it: nothing, for many rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnFix {
    /// The row's id in every file of the package (`report_export::site_id`).
    site_id: String,
    repo: String,
    path: String,
    line: u64,
    rule_id: String,
    /// Empty when no fix was written for the row.
    text: String,
}

/// The rows of `report` (its reviewed rows, so a reviewer's own text is the row's), each with the
/// fix written for it. A text copied from another place's row was not written for this one, and
/// neither was a copy of the rule's guidance: the export prints that guidance as it is now.
pub(super) fn own_fixes(report: &ScanReport) -> Vec<OwnFix> {
    crate::report_export::sanitize_report_findings(report)
        .findings
        .iter()
        .map(|f| {
            let written = f.fix_specific.as_deref().filter(|_| {
                !f.captures.contains_key(WRITTEN_FOR_CAPTURE) && !is_copied_guidance(f)
            });
            OwnFix {
                site_id: crate::report_export::site_id(&f.site_key),
                repo: f.repo.clone(),
                path: f.path.clone(),
                line: f.line as u64,
                rule_id: f.rule_id.clone(),
                text: written.map_or_else(String::new, |text| {
                    flat(&crate::report_export::fix_text::plain(text))
                }),
            }
        })
        .collect()
}

/// `text` behind the name of its rule, tried at every ": ": the name can hold one itself.
fn after_a_name(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices(": ").map(|(i, _)| &text[i + 2..])
}

/// Whether `text` opens with `own`, alone or under the name of the row's own rule.
fn opens_with(text: &str, own: &str) -> bool {
    text.starts_with(own)
        || text
            .strip_prefix(FLAGGED)
            .is_some_and(|t| after_a_name(t).any(|t| t.starts_with(own)))
}

/// The rows and list entries whose first text is not the one written for them. Row by row: a second
/// problem of the same rule on the same line can have no fix of its own, and then nothing of it
/// can have moved.
fn moved(own: &[OwnFix], entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    let mut at: HashMap<(&str, &str, &str, u64, &str), Vec<&str>> = HashMap::new();
    for o in own {
        at.entry((&o.site_id, &o.repo, &o.path, o.line, &o.rule_id))
            .or_default()
            .push(&o.text);
    }
    // An id is one row's. Should two share one, a row without a fix leaves nothing to hold.
    at.retain(|_, own| own.iter().all(|text| !text.is_empty()));
    let mut out = Vec::new();
    let mut say = |file: &str, place: String, headline: &str| {
        out.push(problem(
            file,
            &place,
            format!("the problem {headline:?} no longer opens with the fix written for it"),
        ));
    };
    for file in [ALL_FINDINGS_JSON, INSPECTION_JSON] {
        // A file that cannot be read is refused by the recount.
        let rows = entries
            .get(file)
            .and_then(|b| json_of(b).ok())
            .map(|doc| {
                if doc.is_array() {
                    Rows::of(doc)
                } else {
                    Rows::under(doc, "findings")
                }
            })
            .unwrap_or_default();
        for r in rows.iter() {
            let (repo, path, line) = place_of(r);
            let (id, rule) = (text(r, "site_id"), text(r, "rule_id"));
            let key = (
                id.as_str(),
                repo.as_str(),
                path.as_str(),
                line.parse().unwrap_or(0),
                rule.as_str(),
            );
            let fix = flat(&text(r, "fix_specific"));
            if at
                .get(&key)
                .is_some_and(|own| !own.iter().any(|o| opens_with(&fix, o)))
            {
                say(file, format!("{path} line {line}"), &text(r, "headline"));
            }
        }
    }
    for item in &report.escalations.items {
        let key = (
            item.site_id.as_str(),
            item.repo.as_str(),
            item.path.as_str(),
            item.line as u64,
            item.rule_id.as_str(),
        );
        let said = flat(&item.what_to_do);
        let next = format!(" {ALSO_FLAGGED}");
        let first = said.split(next.as_str()).next().unwrap_or(&said);
        // The list prints the start of the text.
        let first = printed(first);
        let is_start_of = |own: &str| {
            !first.is_empty()
                && (own.starts_with(&first)
                    || first
                        .strip_prefix(FLAGGED)
                        .is_some_and(|t| after_a_name(t).any(|t| own.starts_with(t))))
        };
        if at
            .get(&key)
            .is_some_and(|own| !own.iter().any(|o| is_start_of(o)))
        {
            say(
                PDF,
                format!("the most serious problems, {}", item.place),
                &item.headline,
            );
        }
    }
    out
}

type Place = (String, String, String);

fn place_of(row: &Value) -> Place {
    let line = row.get("line").and_then(Value::as_u64).unwrap_or(0);
    (text(row, "repo"), text(row, "path"), line.to_string())
}

/// The fixes of every row of the package, sorted, so a text that names its owner is looked up
/// among them and not held against each. Worked out for the first text that asks.
struct Fixes<'a> {
    rows: &'a [Value],
    /// The fix of each row.
    whole: OnceCell<Vec<String>>,
    /// The fix of each row, and what follows each ": " in one.
    openings: OnceCell<Vec<String>>,
}

impl<'a> Fixes<'a> {
    fn of(rows: &'a [Value]) -> Self {
        Self {
            rows,
            whole: OnceCell::new(),
            openings: OnceCell::new(),
        }
    }

    fn sorted(texts: impl Iterator<Item = String>) -> Vec<String> {
        let mut texts: Vec<String> = texts.collect();
        count(Work::RowCompared, texts.len());
        texts.sort_unstable();
        texts.dedup();
        texts
    }

    fn whole(&self) -> &[String] {
        self.whole
            .get_or_init(|| Self::sorted(self.rows.iter().map(fix_of)))
    }

    /// Whether a text of the sorted `texts` starts with `start`.
    fn any_starts_with(texts: &[String], start: &str) -> bool {
        let at = texts.partition_point(|t| t.as_str() < start);
        texts.get(at).is_some_and(|t| t.starts_with(start))
    }

    /// Whether the fix of a row [`starts_alike`] with `said`. A row without a fix has none.
    fn any_alike(&self, said: &str) -> bool {
        if said.is_empty() {
            return false;
        }
        let whole = self.whole();
        if Self::any_starts_with(whole, said) {
            return true;
        }
        // A fix `said` starts with sorts at or before `said`, and at or before the greatest of
        // those there is no longer one than what the two have in common.
        let mut start = said;
        loop {
            count(Work::RowCompared, 1);
            let at = whole.partition_point(|t| t.as_str() <= start);
            let Some(fix) = at.checked_sub(1).and_then(|at| whole.get(at)) else {
                return false;
            };
            if fix.is_empty() {
                return false;
            }
            if start.starts_with(fix.as_str()) {
                return true;
            }
            let common = start
                .char_indices()
                .zip(fix.chars())
                .find(|((_, a), b)| a != b)
                .map_or(fix.len().min(start.len()), |((i, _), _)| i);
            start = &start[..common];
        }
    }

    /// Whether the fix of a row, or what follows a ": " in it, starts with `cut`.
    fn any_holds(&self, cut: &str) -> bool {
        let openings = self.openings.get_or_init(|| {
            Self::sorted(self.whole().iter().flat_map(|fix| {
                std::iter::once(fix.clone()).chain(after_a_name(fix).map(str::to_string))
            }))
        });
        Self::any_starts_with(openings, cut)
    }
}

/// Why `said` may not stand under a heading whose rows are `own`; `None` when it may. `all` are
/// the fixes a text that names its owner is looked up in.
fn wrong(said: &str, own: &[&Value], all: &Fixes<'_>, must_say: bool) -> Option<&'static str> {
    let said = printed(said);
    let has_text = own.iter().any(|r| !fix_of(r).is_empty());
    if said.is_empty() {
        return (must_say || has_text).then_some("has nothing under \"What to do\"");
    }
    if own.iter().any(|r| opens_with(&fix_of(r), &said)) {
        return None;
    }
    if let Some(said) = said.strip_prefix(FLAGGED) {
        return each_names_its_own(said, own, all);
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
        // The owner's name can hold ": " itself, so every one is tried as the end of it.
        Some(after_a_name(rest).any(|text| all.any_alike(text)))
    };
    // A reviewer can begin a fix with such words, and then it is a row's own text. The export puts
    // "Also" before the second text at a place.
    let begins_so = || {
        said.strip_prefix(ALSO_FLAGGED)
            .is_some_and(|rest| all.any_alike(&said) || all.any_alike(&format!("{FLAGGED}{rest}")))
    };
    match borrowed(WRITTEN_FOR).or_else(|| borrowed(ALSO_FLAGGED)) {
        Some(true) => None,
        Some(false) if begins_so() => None,
        _ => Some("stands over the fix of another problem, or of none, and does not say so"),
    }
}

/// Why the texts of `said` (several, each cut and under the name of its rule; the first name's
/// opening word is off) may not stand under a heading whose rows are `own`: the first is a text of
/// those rows or of another row of the same rule at their place, and each other one the text of a
/// row of the package or named in one of theirs.
fn each_names_its_own(said: &str, own: &[&Value], all: &Fixes<'_>) -> Option<&'static str> {
    let next = format!(" {ALSO_FLAGGED}");
    let mut parts = said.split(next.as_str()).map(printed);
    let first = parts.next().unwrap_or_default();
    let texts = |part: &str| after_a_name(part).map(str::to_string).collect::<Vec<_>>();
    let first = texts(&first);
    let has_it = |r: &Value| {
        let fix = fix_of(r);
        first.iter().any(|cut| opens_with(&fix, cut))
    };
    let problem_of = |r: &Value| (place_of(r), text(r, "rule_id"));
    // The second look reads every row, so it is taken only when the first finds nothing.
    let beside = |r: &Value| own.iter().any(|o| problem_of(o) == problem_of(r)) && has_it(r);
    if !own.iter().any(|r| has_it(r)) && !all.rows.iter().any(beside) {
        return Some("stands over the fix of another problem");
    }
    parts
        .any(|part| !texts(&part).iter().any(|cut| all.any_holds(cut)))
        .then_some("stands over a second fix that no problem of the package has")
}

/// Whether one text opens with the other: the printed one can be cut or go on with the text of a
/// further rule.
fn starts_alike(fix: &str, said: &str) -> bool {
    !said.is_empty() && (fix.starts_with(said) || said.starts_with(fix))
}

fn pdf_problems(report: &AuditReportJson, rows: &[Value], fixes: &Fixes<'_>) -> Vec<Problem> {
    // The PDF data marks code with backticks, which it sets as code; the files carry none.
    let mut at: HashMap<(Place, String), Vec<&Value>> = HashMap::new();
    for r in rows {
        at.entry((place_of(r), flat(&text(r, "headline"))))
            .or_default()
            .push(r);
    }
    let mut out = Vec::new();
    for item in &report.escalations.items {
        let place = (item.repo.clone(), item.path.clone(), item.line.to_string());
        let why = match at.get(&(place, flat(&item.headline))) {
            None => Some("is the heading of no problem at that place"),
            Some(own) => wrong(&item.what_to_do, own, fixes, true),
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

fn sheet_problems(xlsx_name: &str, xlsx: &[u8], rows: &[Value], fixes: &Fixes<'_>) -> Vec<Problem> {
    // A sheet that cannot be read is refused by the recount.
    let Ok(grid) = sheet_grid(xlsx, v::ALL_PROBLEMS) else {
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
        // The cell goes on with what the other rows at the place ask for: another row of the same
        // rule right behind the first text, before the texts of the other rules in `fix`.
        let next = format!(" {ALSO_FLAGGED}");
        let first = fix.split(next.as_str()).next().unwrap_or(&fix);
        let why = if !fix.is_empty() {
            (!starts_alike(&fix, &said) && !opens_with(&said, first))
                .then_some("does not open with its own fix")
        } else {
            wrong(&said, &[row], fixes, true)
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

pub(super) fn problems(
    entries: &Entries,
    report: &AuditReportJson,
    own: &[OwnFix],
) -> Vec<Problem> {
    let mut out = moved(own, entries, report);
    // A package whose rows cannot be read is refused by the recount.
    let Ok(rows) = array_of(entries, ALL_FINDINGS_JSON) else {
        return out;
    };
    let fixes = Fixes::of(&rows);
    out.extend(pdf_problems(report, &rows, &fixes));
    if let Some(stem) = super::consistency::package_stem(entries) {
        let name = camerata_api_types::package_paths::workbook_name(&stem);
        if let Some(xlsx) = entries.get(&name) {
            out.extend(sheet_problems(&name, xlsx, &rows, &fixes));
        }
    }
    out
}

#[cfg(test)]
mod look_up_tests;
