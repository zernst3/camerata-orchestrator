//! The row of a further place with what the agent wrote about that place
//! ([`super::super::place_texts`]), and the check that no such row is rated lower for its words.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::super::place_texts::{self, PlaceText};
use super::super::reply::{
    self, Problem, ProblemPlace, FINDER_PIECE_CAPTURE, FINDER_PLACE_CAPTURE,
    FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE,
};
use super::cited_rules;
use crate::ai_audit::{
    apply_severity_calibration_rules, apply_severity_ceiling_rules, STAGE1_CAPTURE,
};
use crate::onboard::Finding;
use camerata_rules::severity_bounds::severity_rank;

/// A row of a place: the piece, the number of the problem in it, and the row's text.
type RowKey = (String, String, String);

fn row_key(f: &Finding) -> Option<RowKey> {
    let part = |k: &str| f.captures.get(k).cloned();
    let (piece, number) = match part(FINDER_PROBLEM_CAPTURE) {
        Some(number) => (part(FINDER_PIECE_CAPTURE)?, number),
        // The held row of a place that could not be checked is of no problem.
        None => (f.path.clone(), f.line.to_string()),
    };
    Some((piece, number, f.detail.clone()))
}

/// The end is what a rescan knows such a severity by.
const RATED_HIGHER: &str = "the problem that this place belongs to is rated higher";

/// What [`write_on`] needs to know and what it leaves for [`rated_by_words`].
#[derive(Debug, Default)]
pub(super) struct OwnTexts<'a> {
    /// The files as the agent saw them.
    files: &'a [(String, String)],
    /// The rules that can hold a problem for a person's decision themselves.
    choices: HashSet<String>,
    /// The texts under which a row may not be rated lower than under its own: the problem's, when
    /// an entry names no severity, and each text alone when several entries are about the place. Each is
    /// the detail and the snippet, which both rate a row.
    no_lower_than: HashMap<RowKey, Vec<(String, String)>>,
    /// What an entry says of the main place of its problem, by the piece and the number.
    at_the_main_place: HashMap<(String, String), PlaceText>,
}

impl<'a> OwnTexts<'a> {
    pub(super) fn new(choices: HashSet<String>, files: &'a [(String, String)]) -> Self {
        Self {
            choices,
            files,
            ..Self::default()
        }
    }

    /// `row` ends no lower than it would with this `detail` and this `snippet`.
    fn hold_up(&mut self, row: &Finding, detail: String, snippet: String) {
        if let Some(key) = row_key(row).filter(|_| detail != row.detail) {
            let texts = self.no_lower_than.entry(key).or_default();
            texts.push((detail, snippet));
        }
    }

    /// `place` is where `main`, the row of `p`, stands itself. What it says goes onto that row
    /// with [`Self::finish_main_rows`]: the rows of the other places are copies of it as it is.
    pub(super) fn note_main_place(&mut self, main: &Finding, p: &Problem, place: &ProblemPlace) {
        let (Some(own), Some((piece, number, _))) = (&place.own, row_key(main)) else {
            return;
        };
        let said = self.at_the_main_place.entry((piece, number));
        let first = said.or_insert_with(|| PlaceText {
            title: p.title.clone(),
            what: p.what.clone(),
            ..PlaceText::default()
        });
        *first = place_texts::join(std::mem::take(first), own.clone(), p);
    }

    /// `rows` where their quotes stand. The line that the agent writes for a problem can be off by a few, and
    /// an entry of its places can name the line that was written: that is another place. Without a word on a
    /// place nothing changes.
    pub(super) fn at_the_quote(&self, rows: &[Finding], problems: &[Problem]) -> Vec<Finding> {
        let mut quoted = rows.to_vec();
        for (row, p) in quoted.iter_mut().zip(problems) {
            if has_texts(p) {
                crate::ai_audit::resolve_finding_lines(std::slice::from_mut(row), self.files);
            }
        }
        quoted
    }

    /// The rows of `problems` themselves, once the rows of their places are made.
    pub(super) fn finish_main_rows(&mut self, rows: &mut [Finding], problems: &[Problem]) {
        if rows.len() != problems.len() {
            return;
        }
        let at_the_quote = self.at_the_quote(rows, problems);
        for ((row, p), quoted) in rows.iter_mut().zip(problems).zip(at_the_quote) {
            if !has_texts(p) {
                continue;
            }
            // The row itself is moved to its quote later on.
            mark_place(row, quoted.line);
            let key = row_key(row).map(|(piece, number, _)| (piece, number));
            let Some(mut own) = key.and_then(|key| self.at_the_main_place.remove(&key)) else {
                continue;
            };
            if (&own.title, &own.what) == (&p.title, &p.what) && own.beside.is_empty() {
                own = PlaceText {
                    title: String::new(),
                    what: String::new(),
                    ..own
                };
            }
            write_on(row, p, &own, self);
        }
    }
}

/// Whether something is written about a further place of `p`.
pub(super) fn has_texts(p: &Problem) -> bool {
    p.places.iter().any(|place| place.own.is_some())
}

/// Mark the row of a place with its `line`, so no later step takes it for the row of another place
/// of its problem.
pub(super) fn mark_place(row: &mut Finding, line: usize) {
    row.captures
        .insert(FINDER_PLACE_CAPTURE.to_string(), line.to_string());
}

/// The text of the held row of a place that could not be checked, with what the agent wrote about
/// that place behind the sentence that says so.
pub(super) fn write_on_held(held: &mut Finding, own: &PlaceText, texts: &mut OwnTexts) {
    let whole = own.whole_text();
    let said = [&own.title, &whole, &own.unsure_why];
    let sentence = |text: &&String| {
        let ends = text.ends_with(['.', '!', '?']);
        format!("{text}{}", if ends { "" } else { "." })
    };
    let said: Vec<String> = said
        .iter()
        .filter(|text| !text.is_empty())
        .map(sentence)
        .collect();
    if said.is_empty() {
        return;
    }
    // The words of one entry never lower the row below what another entry gives alone.
    let mut alone = Vec::new();
    if !own.beside.is_empty() {
        for one in own.one_by_one() {
            let mut row = held.clone();
            write_on_held(&mut row, &one, &mut OwnTexts::default());
            alone.push((row.detail, row.snippet));
        }
    }
    let (without, snippet) = (held.detail.clone(), held.snippet.clone());
    let said = reply::lead_text(&said.join(" "));
    held.detail = format!("{without} The reviewer wrote about it: {said}");
    // The later merge of rows at one place compares the snippets.
    if own.has_text() {
        let title = reply::lead_text(&own.title);
        held.snippet = format!("{snippet}: {title}");
    }
    texts.hold_up(held, without, snippet);
    for (detail, snippet) in alone {
        texts.hold_up(held, detail, snippet);
    }
}

/// The finding `place` would be if it were a problem of its own: its text and its rating go the
/// way those of a problem go.
fn as_a_problem(repo: &str, p: &Problem, own: &PlaceText) -> Option<Finding> {
    let sure = own.sure.unwrap_or(p.sure);
    let mut one = p.clone();
    one.places.clear();
    if own.has_text() {
        one.title.clone_from(&own.title);
        one.what = own.whole_text();
    }
    if let Some(severity) = &own.severity {
        one.severity.clone_from(severity);
    }
    if own.sure.is_some() {
        one.unsure_why.clone_from(&own.unsure_why);
    }
    one.sure = sure;
    let one = [one];
    let (findings, _) = reply::to_findings(repo, "", &one, &BTreeMap::new(), &HashSet::new());
    super::rating::apply_agent_rating(findings, &one).pop()
}

/// Give `row`, the row of the problem `p` at one place, what the agent wrote about that place.
pub(super) fn write_on(row: &mut Finding, p: &Problem, own: &PlaceText, texts: &mut OwnTexts) {
    let Some(one) = as_a_problem(&row.repo, p, own) else {
        return;
    };
    if own.has_text() {
        let of_the_problem = std::mem::replace(&mut row.detail, one.detail.clone());
        let alone = own.one_by_one().into_iter();
        for alone in alone.filter_map(|text| as_a_problem(&row.repo, p, &text)) {
            texts.hold_up(row, alone.detail, row.snippet.clone());
        }
        if own.is_like_the_problem() {
            texts.hold_up(row, of_the_problem, row.snippet.clone());
        }
    }
    if own.severity.is_some() {
        row.severity.clone_from(&one.severity);
    }
    // An unsure place of an unsure problem can have a reason of its own.
    let has_a_reason = !own.unsure_why.is_empty();
    let sure = own
        .sure
        .filter(|sure| *sure != p.sure || (!sure && has_a_reason));
    // A problem can be held for more than the agent's own doubt, and that holds for every place.
    let held_otherwise = p.only_another_way
        || cited_rules(row)
            .iter()
            .any(|rule| texts.choices.contains(rule));
    if let Some(sure) = sure {
        row.confidence.clone_from(&one.confidence);
        row.needs_review = one.needs_review || (row.needs_review && held_otherwise);
        let marks = [FINDER_SURE_CAPTURE, FINDER_UNSURE_WHY_CAPTURE];
        for key in marks {
            let is_hold = sure && held_otherwise && key == FINDER_UNSURE_WHY_CAPTURE;
            match one.captures.get(key) {
                Some(value) => {
                    row.captures.insert(key.to_string(), value.clone());
                }
                None if is_hold => {}
                None => {
                    row.captures.remove(key);
                }
            }
        }
    }
    if sure.is_some() || own.severity.is_some() {
        if let Some(verdict) = one.captures.get(STAGE1_CAPTURE) {
            row.captures
                .insert(STAGE1_CAPTURE.to_string(), verdict.clone());
        }
    }
}

/// The floors and ceilings that go by the words of a row. A row with a text of its own that names
/// no severity ends no lower than it would with the text of its problem: leaving out a word that
/// the problem's text has is no rating. Nor do the words of one entry for a place lower the row of another.
pub(super) fn rated_by_words(rows: Vec<Finding>, texts: &OwnTexts) -> Vec<Finding> {
    let rate =
        |rows: Vec<Finding>| apply_severity_ceiling_rules(apply_severity_calibration_rules(rows));
    if texts.no_lower_than.is_empty() {
        return rate(rows);
    }
    let one = |f: Finding| rate(vec![f]).pop().expect("one row in, one row out");
    rows.into_iter()
        .map(|f| {
            let others = row_key(&f).and_then(|key| texts.no_lower_than.get(&key));
            let twin = others.into_iter().flatten().map(|(detail, snippet)| {
                one(Finding {
                    detail: detail.clone(),
                    snippet: snippet.clone(),
                    ..f.clone()
                })
            });
            let twin = twin.min_by_key(|twin| severity_rank(&twin.severity));
            let reason_before = f.calibration_rationale.clone();
            let mut row = one(f);
            let Some(twin) = twin else { return row };
            if severity_rank(&twin.severity) < severity_rank(&row.severity) {
                // A rescan leaves a severity alone that ends with "rated higher"
                // (`carried_severity`): it has only the words of this place.
                let from = std::mem::replace(&mut row.severity, twin.severity);
                let to = row.severity.clone();
                row.calibration_rationale = reason_before;
                crate::ai_audit::record_severity_adjustment(&mut row, &from, &to, RATED_HIGHER);
            }
            row
        })
        .collect()
}
