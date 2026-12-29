//! The row of a further place with what the agent wrote about that place
//! ([`super::super::place_texts`]), and the check that no such row is rated lower for its words.

use std::collections::{BTreeMap, HashMap, HashSet};

use super::super::reply::{
    self, Problem, ProblemPlace, FINDER_PIECE_CAPTURE, FINDER_PROBLEM_CAPTURE, FINDER_SURE_CAPTURE,
    FINDER_UNSURE_WHY_CAPTURE,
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
    Some((
        part(FINDER_PIECE_CAPTURE)?,
        part(FINDER_PROBLEM_CAPTURE)?,
        f.detail.clone(),
    ))
}

/// The end is what a rescan knows such a severity by.
const RATED_HIGHER: &str = "the problem that this place belongs to is rated higher";

/// What [`write_on`] needs to know and what it leaves for [`rated_by_words`].
#[derive(Debug, Default)]
pub(super) struct OwnTexts {
    /// The rules that can hold a problem for a person's decision themselves.
    choices: HashSet<String>,
    /// The text of the problem for each row that has one of its own and names no severity.
    of_the_problem: HashMap<RowKey, String>,
}

impl OwnTexts {
    pub(super) fn new(choices: HashSet<String>) -> Self {
        Self {
            choices,
            of_the_problem: HashMap::new(),
        }
    }
}

/// The finding `place` would be if it were a problem of its own: its text and its rating go the
/// way those of a problem go.
fn as_a_problem(repo: &str, p: &Problem, place: &ProblemPlace) -> Option<Finding> {
    let own = place.own.as_ref()?;
    let sure = own.sure.unwrap_or(p.sure);
    let mut one = p.clone();
    one.places.clear();
    if own.has_text() {
        one.title.clone_from(&own.title);
        one.what.clone_from(&own.what);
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

/// Give `row`, the copy of the problem `p` at `place`, what the agent wrote about that place.
pub(super) fn write_on(row: &mut Finding, p: &Problem, place: &ProblemPlace, texts: &mut OwnTexts) {
    let (Some(own), Some(one)) = (&place.own, as_a_problem(&row.repo, p, place)) else {
        return;
    };
    if own.has_text() {
        let of_the_problem = std::mem::replace(&mut row.detail, one.detail.clone());
        if own.severity.is_none() {
            if let Some(key) = row_key(row) {
                texts.of_the_problem.insert(key, of_the_problem);
            }
        }
    }
    if own.severity.is_some() {
        row.severity.clone_from(&one.severity);
    }
    let sure = own.sure.filter(|sure| *sure != p.sure);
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
/// the problem's text has is no rating.
pub(super) fn rated_by_words(rows: Vec<Finding>, texts: &OwnTexts) -> Vec<Finding> {
    let rate =
        |rows: Vec<Finding>| apply_severity_ceiling_rules(apply_severity_calibration_rules(rows));
    if texts.of_the_problem.is_empty() {
        return rate(rows);
    }
    let one = |f: Finding| rate(vec![f]).pop().expect("one row in, one row out");
    rows.into_iter()
        .map(|f| {
            let text = row_key(&f).and_then(|key| texts.of_the_problem.get(&key));
            let twin = text.map(|text| {
                one(Finding {
                    detail: text.clone(),
                    ..f.clone()
                })
            });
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
