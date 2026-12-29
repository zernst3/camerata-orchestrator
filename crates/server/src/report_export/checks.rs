//! The open checks of a package: what a client's file says of a problem whose severity depends on
//! something the code around it does not show.
//!
//! Every file reads a check from here: the workbook's cells, the ticket's paragraph, the PDF's lines
//! and the `check` entry of `json/inspection.json`. The sentences are the approved ones of
//! [`camerata_api_types::checks`]; the texts between them are the reviewer's own, through
//! [`client_prose`] and without code marks. Who wrote the check, when and any note of theirs is in none of them.

use camerata_api_types::checks::{
    until_checked, CheckAnswer, CheckQuestion, CheckResult, CHECKS_HEADING, CHECKS_POINTER,
    CHECK_FIRST,
};
use serde::Serialize;

use super::client_prose;
use crate::onboard::SitePlace;
use crate::xlsx_export::vocabulary as v;
use crate::xlsx_export::FindingRow;

/// How many checks the PDF lists; the sheet All problems has every one.
pub const PDF_MAX_CHECKS: usize = 10;

/// One open check as `json/inspection.json` carries it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckInFiles {
    pub question: String,
    pub how_to_check: String,
    pub answers: Vec<AnswerInFiles>,
}

/// One answer of a check and what it makes of the problem: a severity or `no_problem`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AnswerInFiles {
    pub answer: String,
    pub result: CheckResult,
}

/// A text of the reviewer's as every file has it. The backticks around code go here: the cells and
/// the files for tools have none, so the PDF has to say the same without them.
fn in_files(text: &str) -> String {
    crate::client_text::without_code_marks(&client_prose(text)).into_owned()
}

impl CheckInFiles {
    pub fn of(question: &CheckQuestion) -> Self {
        Self {
            question: in_files(&question.what),
            how_to_check: in_files(&question.how),
            answers: question
                .answers
                .iter()
                .map(|a| AnswerInFiles {
                    answer: in_files(&a.text),
                    result: a.result,
                })
                .collect(),
        }
    }

    fn asked(&self) -> CheckQuestion {
        CheckQuestion {
            what: self.question.clone(),
            how: self.how_to_check.clone(),
            answers: self
                .answers
                .iter()
                .map(|a| CheckAnswer {
                    text: a.answer.clone(),
                    result: a.result,
                })
                .collect(),
        }
    }

    /// The cell Check first: the question and how to check it.
    pub fn what_and_how(&self) -> String {
        self.asked().what_and_how()
    }

    /// The cell What the answer changes: one line for each answer.
    pub fn answer_lines(&self) -> Vec<String> {
        self.asked().answers.iter().map(CheckAnswer::line).collect()
    }

    /// The whole check in one paragraph, for a ticket.
    pub fn paragraph(&self, severity: &str) -> String {
        self.asked().paragraph(&severity.to_ascii_lowercase())
    }

    /// The one line under a serious problem of the PDF.
    pub fn line(&self, severity: &str) -> String {
        format!(
            "{CHECK_FIRST} {} {}",
            self.question.trim(),
            until_checked(&severity.to_ascii_lowercase())
        )
    }
}

/// One check of a Fix and the places of the Fix that depend on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FixCheck {
    pub check: CheckInFiles,
    /// The severity that counts for these places until somebody has checked.
    pub severity: String,
    pub places: Vec<SitePlace>,
}

/// `found`, with the places of the same check at the same severity together, in the order they come.
pub(crate) fn gathered<'a>(
    found: impl Iterator<Item = (&'a CheckInFiles, &'a str, &'a [SitePlace])>,
) -> Vec<FixCheck> {
    let mut out: Vec<FixCheck> = Vec::new();
    for (check, severity, places) in found {
        let at = out
            .iter()
            .position(|c| c.check == *check && c.severity.eq_ignore_ascii_case(severity));
        let entry = match at {
            Some(at) => &mut out[at],
            None => {
                out.push(FixCheck {
                    check: check.clone(),
                    severity: severity.to_string(),
                    places: Vec::new(),
                });
                out.last_mut().expect("just added")
            }
        };
        for place in places {
            if !entry.places.contains(place) {
                entry.places.push(place.clone());
            }
        }
    }
    out
}

/// How many of `places` depend on one of `checks`.
fn depending(checks: &[&FixCheck], places: &[SitePlace]) -> usize {
    places
        .iter()
        .filter(|p| checks.iter().any(|c| c.places.contains(p)))
        .count()
}

/// The cell Check first of a Fix or a Task; empty when no place of it depends on a check.
pub(crate) fn places_cell(checks: &[&FixCheck], places: &[SitePlace]) -> String {
    match depending(checks, places) {
        0 => String::new(),
        n => camerata_api_types::checks::places_depend(n, places.len()),
    }
}

/// The checks a ticket opens with, a paragraph for each. One that does not stand for every place of
/// the ticket names its places above it.
pub(crate) fn ticket_paragraphs(
    checks: &[&FixCheck],
    places: &[SitePlace],
    with_repo: bool,
) -> Vec<String> {
    checks
        .iter()
        .map(|c| {
            let text = c.check.paragraph(&c.severity);
            if places.iter().all(|p| c.places.contains(p)) {
                return text;
            }
            let mut names: Vec<String> = c
                .places
                .iter()
                .map(|at| crate::xlsx_export::place_label_of(at, with_repo))
                .collect();
            if names.len() > crate::xlsx_export::tickets::INLINE_SITES {
                names = vec![v::places_count(names.len())];
            }
            format!("{}\n{text}", names.join("\n"))
        })
        .collect()
}

/// The PDF's list of checks under "After this report".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChecksJson {
    pub heading: String,
    /// The worst first, at most [`PDF_MAX_CHECKS`].
    pub items: Vec<CheckLineJson>,
    /// Where each one's way to check stands.
    pub pointer: String,
}

/// One question of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckLineJson {
    pub severity: String,
    pub question: String,
    /// The place that depends on it, or how many do.
    pub place: String,
    /// What each answer means.
    pub answers: Vec<String>,
}

/// The list for the PDF; `None` when nothing depends on a check. `rows` are the worst first.
pub(crate) fn pdf_list(rows: &[FindingRow]) -> Option<ChecksJson> {
    let found = gathered(
        rows.iter()
            .filter_map(|r| Some((r.check()?, r.severity_shown(), r.found_at()))),
    );
    if found.is_empty() {
        return None;
    }
    Some(ChecksJson {
        heading: CHECKS_HEADING.to_string(),
        items: found
            .iter()
            .take(PDF_MAX_CHECKS)
            .map(|c| CheckLineJson {
                severity: c.severity.to_ascii_lowercase(),
                question: c.check.question.clone(),
                place: match c.places.as_slice() {
                    [(repo, path, line, _)] => v::place_text(repo, path, *line),
                    places => v::places_count(places.len()),
                },
                answers: c.check.answer_lines(),
            })
            .collect(),
        pointer: CHECKS_POINTER.to_string(),
    })
}

/// Whether a client's file has a place for a check on `f`: a problem of the sheet All problems. An
/// advisory, a convention and a rule that could not be completed stand on sheets of their own.
pub(crate) fn has_a_place(f: &crate::onboard::Finding) -> bool {
    f.rule_id != crate::dep_audit::DEP_AUDIT_RULE_ID
        && crate::xlsx_export::ALL_PROBLEMS_SHEET_KINDS
            .contains(&camerata_api_types::audit::KindOnWire(f.kind.clone()).tag())
}
