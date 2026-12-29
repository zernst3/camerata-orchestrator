//! The gate's check of the open checks: every file says the same of a problem whose severity depends
//! on something nobody has looked up yet.
//!
//! [`counts_problems_with`](super::counts_check::counts_problems_with) calls [`problems`] after the
//! recount, which counts the places itself. Like the recount it reads the archive's own files with a
//! tally of its own and never calls the code that wrote them (`report_export::checks`). The rows of
//! `json/all-findings.json`, held to `json/inspection.json` by the dataset parity check, say which
//! problem has a check, and then:
//!
//! 1. The sheet All problems has a question in Check first at exactly those places, and the severity
//!    beside it is the worst of the place's rows.
//! 2. The ticket of each such row's Fix states its whole check and the severity the row has, once
//!    for each different check, and no ticket states a check no row has.
//! 3. The list of the PDF has the questions of those rows at their severities, up to its limit.
//!
//! [`unfinished`] holds a package while a check was saved only in part: what the reviewer meant is
//! not all there, so no file could say it.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::checks::{
    until_checked, CheckAnswer, CheckResult, CHECK_FIRST, COLUMN_CHECK_FIRST,
};
use camerata_api_types::package_paths::{ALL_FINDINGS_JSON, TICKETS_CSV};
use serde_json::Value;

use super::counts_check::{array_of, column_of, place_key_of, problem, severity_slot, text};
use super::reading::even_csv_of;
use super::report::Problem;
use crate::report_export::checks::PDF_MAX_CHECKS;
use crate::report_export::{AuditReportJson, ReviewedReport};
use crate::xlsx_export::vocabulary as v;

type Entries = BTreeMap<String, Vec<u8>>;
type Place = (String, String, String, String);

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The question of a row's open check; `None` for a row without one.
pub(super) fn question_of(row: &Value) -> Option<String> {
    let check = row.get("check").filter(|c| !c.is_null())?;
    Some(one_line(&text(check, "question")))
}

pub(super) fn problems(entries: &Entries, report: &AuditReportJson) -> Vec<Problem> {
    let Ok(live) = array_of(entries, ALL_FINDINGS_JSON) else {
        // The recount refuses a package without the file.
        return Vec::new();
    };
    let rows: Vec<(&Value, String)> = live
        .iter()
        .filter_map(|r| Some((r, question_of(r)?)))
        .collect();
    let mut out = sheet_problems(entries, live.iter(), &rows);
    out.extend(ticket_problems(entries, &rows));
    out.extend(pdf_problems(report, &rows));
    out
}

/// The sheet All problems against the rows: one row there is one place.
fn sheet_problems<'a>(
    entries: &Entries,
    live: impl Iterator<Item = &'a Value>,
    rows: &[(&Value, String)],
) -> Vec<Problem> {
    let mut asked: BTreeMap<Place, Vec<&str>> = BTreeMap::new();
    for (row, question) in rows {
        asked.entry(place_key_of(row)).or_default().push(question);
    }
    let mut worst: BTreeMap<Place, usize> = BTreeMap::new();
    let mut place_of_row: BTreeMap<String, Place> = BTreeMap::new();
    for row in live {
        let place = place_key_of(row);
        let slot = severity_slot(&text(row, "severity"));
        let kept = worst.entry(place.clone()).or_insert(slot);
        *kept = (*kept).min(slot);
        place_of_row.insert(text(row, "site_id"), place);
    }
    let Some((name, bytes)) = entries.iter().find(|(name, _)| name.ends_with(".xlsx")) else {
        return Vec::new();
    };
    let Ok(grid) = super::archive::xlsx_sheet_grid(bytes, v::ALL_PROBLEMS) else {
        return Vec::new();
    };
    let at = format!("sheet {:?}", v::ALL_PROBLEMS);
    let Some(column) = column_of(&grid, COLUMN_CHECK_FIRST) else {
        return asked
            .iter()
            .next()
            .map(|_| {
                problem(
                    name,
                    &at,
                    format!(
                        "{} places have an open check in {ALL_FINDINGS_JSON} and the sheet has no \
                         column {COLUMN_CHECK_FIRST:?}",
                        asked.len()
                    ),
                )
            })
            .into_iter()
            .collect();
    };
    let (Some(id), Some(severity)) = (
        column_of(&grid, v::H_ROW_ID),
        column_of(&grid, v::H_SEVERITY),
    ) else {
        return vec![problem(name, &at, "the sheet names no Row id or severity")];
    };
    let mut out = Vec::new();
    let mut seen: BTreeSet<Place> = BTreeSet::new();
    let cell = |row: &[String], at: usize| row.get(at).cloned().unwrap_or_default();
    for row in grid.iter().skip(1) {
        let said = one_line(&cell(row, column));
        let row_id = cell(row, id);
        let place = place_of_row.get(&row_id);
        let questions = place.and_then(|p| asked.get(p));
        match (questions, place) {
            (Some(questions), Some(place)) => {
                seen.insert(place.clone());
                if !questions.iter().all(|q| said.contains(*q)) {
                    out.push(problem(
                        name,
                        &format!("{at} row {row_id}"),
                        "the place has an open check and the sheet does not say what to check",
                    ));
                }
                let shown = severity_slot(&cell(row, severity).to_ascii_lowercase());
                if worst.get(place) != Some(&shown) {
                    out.push(problem(
                        name,
                        &format!("{at} row {row_id}"),
                        "the severity beside the check is not the one of the place's rows",
                    ));
                }
            }
            _ if !said.is_empty() => out.push(problem(
                name,
                &format!("{at} row {row_id}"),
                "the sheet states a check and no row of the place has one",
            )),
            _ => {}
        }
    }
    if seen.len() != asked.len() {
        out.push(problem(
            name,
            &at,
            format!(
                "{} places have an open check in {ALL_FINDINGS_JSON} and the sheet shows {}",
                asked.len(),
                seen.len()
            ),
        ));
    }
    out
}

/// A row's check as its Fix's ticket has to state it. Two checks that differ in anything, the way
/// to check or an answer too, are two paragraphs there.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct Stated {
    /// The whole check of the row, which tells two of them apart.
    whole: String,
    question: String,
    /// How to check it, and what each answer means.
    says: Vec<String>,
    until: String,
}

impl Stated {
    fn of(row: &Value, question: &str) -> Self {
        let check = &row["check"];
        let answers = check["answers"].as_array().into_iter().flatten();
        let answers = answers.map(|a| {
            CheckAnswer {
                text: text(a, "answer"),
                // A result nobody knows is none a ticket could state.
                result: serde_json::from_value(a["result"].clone())
                    .unwrap_or(CheckResult::NoProblem),
            }
            .line()
        });
        Self {
            whole: check.to_string(),
            question: question.to_string(),
            says: std::iter::once(one_line(&text(check, "how_to_check")))
                .chain(answers)
                .collect(),
            until: until_checked(&text(row, "severity").to_ascii_lowercase()),
        }
    }

    fn is_in(&self, paragraph: &str) -> bool {
        paragraph.starts_with(&format!("{CHECK_FIRST} {}", self.question))
            && self.says.iter().all(|part| paragraph.contains(part))
            && paragraph.ends_with(&self.until)
    }
}

fn ticket_problems(entries: &Entries, rows: &[(&Value, String)]) -> Vec<Problem> {
    let Some(Ok(csv)) = entries.get(TICKETS_CSV).map(|b| even_csv_of(b)) else {
        // The Task checks refuse a package without readable tickets.
        return Vec::new();
    };
    let column = |name: &str| csv.headers().iter().position(|h| h == name);
    let (Some(ids), Some(description)) = (column(v::H_FIX_IDS), column("Description")) else {
        return Vec::new();
    };
    let Ok(tickets) = csv.rows() else {
        return Vec::new();
    };
    // What the rows of each Fix ask, and how often a ticket may say so: once for each check at each
    // severity.
    let mut asked: BTreeMap<String, BTreeSet<Stated>> = BTreeMap::new();
    for (row, question) in rows {
        let fix = text(row, "fix_id");
        if !fix.is_empty() {
            asked
                .entry(fix)
                .or_default()
                .insert(Stated::of(row, question));
        }
    }
    let mut out = Vec::new();
    let mut left: BTreeSet<&String> = asked.keys().collect();
    for ticket in tickets {
        let fixes: Vec<&str> = ticket
            .get(ids)
            .unwrap_or("")
            .lines()
            .map(str::trim)
            .collect();
        let at = format!("ticket of {}", fixes.join(", "));
        let said: Vec<String> = ticket
            .get(description)
            .unwrap_or("")
            .split("\n\n")
            .flat_map(|p| p.find(CHECK_FIRST).map(|at| one_line(&p[at..])))
            .collect();
        let mut wanted = 0;
        for fix in &fixes {
            left.retain(|f| f.as_str() != *fix);
            for check in asked.get(*fix).into_iter().flatten() {
                wanted += 1;
                if !said.iter().any(|p| check.is_in(p)) {
                    out.push(problem(
                        TICKETS_CSV,
                        &at,
                        format!(
                            "a problem of {fix} has an open check and the ticket does not state it \
                             at the severity of {ALL_FINDINGS_JSON}"
                        ),
                    ));
                }
            }
        }
        if said.len() != wanted {
            out.push(problem(
                TICKETS_CSV,
                &at,
                format!(
                    "the ticket states {} checks and the rows of its fixes have {wanted}",
                    said.len()
                ),
            ));
        }
    }
    for fix in left {
        out.push(problem(
            TICKETS_CSV,
            "Description",
            format!("a problem of {fix} has an open check and no ticket holds that fix"),
        ));
    }
    out
}

fn pdf_problems(report: &AuditReportJson, rows: &[(&Value, String)]) -> Vec<Problem> {
    let asked: BTreeSet<(String, String)> = rows
        .iter()
        .map(|(row, question)| (question.clone(), text(row, "severity").to_ascii_lowercase()))
        .collect();
    let listed: Vec<(String, String)> = report
        .methodology
        .checks
        .iter()
        .flat_map(|list| &list.items)
        .map(|c| (one_line(&c.question), c.severity.clone()))
        .collect();
    let at = "methodology.checks";
    let mut out = Vec::new();
    if listed.iter().any(|c| !asked.contains(c)) {
        out.push(problem(
            "PDF data",
            at,
            format!("the list has a check, or a severity, that no row of {ALL_FINDINGS_JSON} has"),
        ));
    }
    // Two checks with the same question and other answers are two entries.
    let distinct: BTreeSet<&(String, String)> = listed.iter().collect();
    if distinct.len() < asked.len() && listed.len() < PDF_MAX_CHECKS {
        out.push(problem(
            "PDF data",
            at,
            format!(
                "the rows have {} checks and the list names {}",
                asked.len(),
                distinct.len()
            ),
        ));
    }
    out
}

/// One problem for each row whose check was saved only in part, or that says too little to be
/// printed.
pub(super) fn unfinished(reviewed: &ReviewedReport) -> Vec<Problem> {
    reviewed
        .report()
        .findings
        .iter()
        .filter_map(|f| {
            let why = reviewed.check_on(&f.site_key)?.problem()?;
            Some(Problem::new(
                "reviewer decisions",
                format!("{} line {}", f.path, f.line),
                format!("{why} Then export again."),
                Some(f.rule_id.clone()),
            ))
        })
        .collect()
}
