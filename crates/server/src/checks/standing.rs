//! Which check stands on which row, worked out from the records.
//!
//! A check says something about its row only while the decision written with it is the one in force
//! there ([`CheckRecord::stands_on`]). Any later decision closes it, whoever made it. Undoing that
//! decision opens it again, since the check's own is in force again.
//!
//! Two decisions of a check are read here: its Confirmed, and the False positive of an answer that
//! said "no problem". When the False positive is taken back, by the check's own undo or as any other
//! decision, the Confirmed is in force again and nobody has answered.

use std::collections::{BTreeMap, HashMap};

use camerata_api_types::checks::record::{AnswerGiven, CheckRecord, CheckStanding, CutShort};
use camerata_api_types::checks::wire::{AnsweredView, RowCheckView};
use camerata_api_types::checks::CheckResult;
use camerata_api_types::decisions::{Decision, DecisionState};
use chrono::{DateTime, FixedOffset};

/// The check that stands on one row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RowCheck {
    pub record: CheckRecord,
    pub standing: CheckStanding,
    /// The ids of the checks written with it for one group that stand where it does, itself included.
    /// Empty for a row's own check and for an answered one.
    pub group: Vec<String>,
}

impl RowCheck {
    pub fn is_open(&self) -> bool {
        self.standing == CheckStanding::Open
    }

    /// The answer, once somebody has checked.
    pub fn answer(&self) -> Option<&AnswerGiven> {
        (self.standing == CheckStanding::Answered)
            .then(|| self.record.answer())
            .flatten()
    }

    /// Whether somebody has checked and it is no problem.
    pub fn rules_out(&self) -> bool {
        self.answer()
            .is_some_and(|a| a.result == CheckResult::NoProblem)
    }

    /// What was cut short, when it is unfinished.
    pub fn cut_short(&self) -> Option<CutShort> {
        (self.standing == CheckStanding::Unfinished)
            .then(|| self.record.cut_short())
            .flatten()
    }

    /// The check as its row carries it to a screen that shows the inspection `inspection`.
    pub fn view(&self, inspection: &str) -> RowCheckView {
        RowCheckView {
            id: self.record.id.clone(),
            standing: self.standing,
            question: self.record.question.clone(),
            group: self.group.clone(),
            answered: self.answer().map(|a| AnsweredView {
                answer: a.answer.clone(),
                result: a.result,
                said_by: a.said_by.clone(),
                note: a.note.clone(),
                at: a.at.clone(),
                earlier_inspection: (a.run_id != inspection)
                    .then(|| crate::inspections::started_of(&a.run_id).unwrap_or_default()),
            }),
            cut_short: self.cut_short(),
            problem: self.problem().unwrap_or_default(),
        }
    }

    /// Why it holds the export, in words; `None` when it does not. The form refuses every question
    /// this names, so only a file changed by hand has one.
    pub fn problem(&self) -> Option<String> {
        match self.standing {
            CheckStanding::Unfinished => self.cut_short().map(|cut| cut.words().to_string()),
            CheckStanding::Open => self.record.question.problem(),
            CheckStanding::Answered => None,
        }
    }
}

fn time(at: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(at).ok()
}

/// Whether `d` is a decision written in the same moment as a check or an answer of the moment `at`.
pub(super) fn written_with(d: &Decision, at: &str, state: &DecisionState) -> bool {
    d.state == *state && d.decided_at == at
}

/// Where `check` stands on its row, given the decision in force there. `None` when it says nothing
/// of the row any more.
fn standing(check: &CheckRecord, in_force: Option<&Decision>) -> Option<CheckStanding> {
    if !check.is_active() {
        return None;
    }
    if check.cut_short().is_some_and(CutShort::is_undo) {
        // Whatever was decided since: the severity may still be the one that was to go.
        return Some(CheckStanding::Unfinished);
    }
    if check.parts.is_none() {
        // Cut short: the row still has what it had before, or the check's own decision. A decision
        // made since settled the row.
        let since = in_force.is_some_and(|d| {
            !written_with(d, &check.at, &DecisionState::Confirmed)
                && time(&d.decided_at)
                    .zip(time(&check.at))
                    .is_none_or(|(decided, written)| decided > written)
        });
        return (!since).then_some(CheckStanding::Unfinished);
    }
    let in_force = in_force?;
    let is = |id: Option<&str>| id == Some(in_force.id.as_str());
    let Some(answer) = check.answer() else {
        return is(check.decision()).then_some(CheckStanding::Open);
    };
    match &answer.parts {
        None => (is(check.decision())
            || written_with(in_force, &answer.at, &DecisionState::FalsePositive))
        .then_some(CheckStanding::Unfinished),
        Some(_) if is(check.stands_on()) => Some(CheckStanding::Answered),
        // The False positive was taken back.
        Some(_) => is(check.decision()).then_some(CheckStanding::Open),
    }
}

/// The check that stands on each row, by site key: the last one written of those that say something.
pub fn of_rows<'d>(
    checks: &[CheckRecord],
    in_force: impl Fn(&str) -> Option<&'d Decision>,
) -> HashMap<String, RowCheck> {
    let mut rows: HashMap<String, RowCheck> = HashMap::new();
    for check in checks {
        if let Some(standing) = standing(check, in_force(&check.key)) {
            rows.insert(
                check.key.clone(),
                RowCheck {
                    record: check.clone(),
                    standing,
                    group: Vec::new(),
                },
            );
        }
    }
    let alike = |r: &RowCheck| {
        let group = r.record.group.as_ref()?;
        (r.standing != CheckStanding::Answered).then(|| (group.id.clone(), r.cut_short()))
    };
    let mut together: BTreeMap<(String, Option<CutShort>), Vec<String>> = BTreeMap::new();
    for row in rows.values() {
        if let Some(at) = alike(row) {
            together.entry(at).or_default().push(row.record.id.clone());
        }
    }
    for row in rows.values_mut() {
        if let Some(ids) = alike(row).and_then(|at| together.get(&at)) {
            row.group.clone_from(ids);
            row.group.sort();
        }
    }
    rows
}

/// The check that waits with the stale decision `decision` of the row it was made on. A decision of a
/// group waits row by row, so `decision` is the record of the row. While an answer is being taken back,
/// its False positive or the Confirmed below it can be the one that waits.
pub fn waiting_with<'c>(checks: &'c [CheckRecord], decision: &str) -> Option<&'c CheckRecord> {
    checks
        .iter()
        .rev()
        .filter(|c| c.is_active() && c.parts.is_some() && c.undo_begun_at.is_none())
        .find(|c| {
            c.stands_on() == Some(decision)
                || (c.cut_short() == Some(CutShort::UndoOfAnswer) && c.decision() == Some(decision))
        })
}

/// The severity an answer sets; `None` for "no problem".
pub(super) fn severity_of(answer: &AnswerGiven) -> Option<&'static str> {
    match answer.result {
        CheckResult::NoProblem => None,
        severity => severity.severity(),
    }
}
