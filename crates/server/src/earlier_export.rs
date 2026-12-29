//! An earlier inspection exported again (#1189).
//!
//! An earlier inspection is exported from its own saved report, with the rules frozen with it
//! ([`crate::export_rules`], #560) and the decisions, edits, checks and added findings it had when the
//! next inspection replaced it. The project keeps one set of each, every record stamped with
//! the moment it was made (and the moment it was revoked or discarded), so "as then" is read from
//! those stamps.
//!
//! The moment is the **cutoff**: when the next newer inspection was recorded
//! ([`crate::inspections::InspectionEntry::recorded_at`]), not when it finished. Until it is
//! recorded the earlier one is the latest, and the reviewer rules on it. A record made after the
//! cutoff is not part of the earlier inspection; a record revoked or discarded after it was still in
//! force then. The latest inspection has no cutoff: it is exported with everything as it stands.
//!
//! A stamp that cannot be read as a date fails the export with one sentence. So does a next
//! inspection saved before the recorded moment was kept, when anything was ruled or changed after
//! it finished: which side of the moment that was is not known. The earlier inspection's decisions
//! are not guessed.

use chrono::{DateTime, FixedOffset};

use crate::edits::AddedFinding;
use crate::AppState;
use camerata_api_types::checks::record::CheckRecord;
use camerata_api_types::decisions::{Decision, UnsyncedChange, UnsyncedKind};
use camerata_api_types::edits::Edit;

/// The records of one project as they stood at one moment.
#[derive(Debug, Clone)]
pub(crate) struct AsOf {
    cutoff: DateTime<FixedOffset>,
}

/// The sentence for a next inspection saved before its recorded moment was kept, when something
/// changed after it finished.
const MOMENT_NOT_KEPT: &str = "This earlier inspection cannot be exported again: a decision, an edit or an added finding changed after the next inspection finished, and that inspection was saved by an older Camerata that did not keep when it was recorded, so what stood at the time is not known.";

/// The sentence for a stamp that is not a date.
fn unreadable(what: &str, value: &str) -> String {
    format!(
        "This earlier inspection cannot be exported again: a {what} is dated \"{value}\", which is not a date, so what stood at the time is not known."
    )
}

fn parse(what: &str, value: &str) -> Result<DateTime<FixedOffset>, String> {
    DateTime::parse_from_rfc3339(value.trim()).map_err(|_| unreadable(what, value))
}

impl AsOf {
    /// The moment `entry_id` was replaced by the next newer inspection of the project. `Ok(None)`
    /// for the latest inspection (nothing replaced it) and for an unknown id.
    pub(crate) fn of_entry(
        state: &AppState,
        project_id: &str,
        entry_id: &str,
    ) -> Result<Option<Self>, String> {
        let newest_first = state.inspections.list(project_id);
        let Some(at) = newest_first.iter().position(|e| e.id == entry_id) else {
            return Ok(None);
        };
        let newer = newest_first.iter().take(at).rev();
        let Some(next) = newer.clone().next() else {
            return Ok(None);
        };
        let cutoff = match &next.recorded_at {
            Some(moment) => parse("later inspection", moment)?,
            // Not known. The inspection that replaced this one need not be the next in the list: one
            // that was stopped stands before it, with the end it had itself. So the earliest end of
            // all that could have done it counts.
            None => {
                let mut earliest = parse("later inspection", &next.finished_at)?;
                for e in newer.take_while(|e| e.recorded_at.is_none()) {
                    earliest = earliest.min(parse("later inspection", &e.finished_at)?);
                }
                earliest
            }
        };
        let asof = Self { cutoff };
        let decisions = state.decisions.list(project_id);
        let edits = state.edits.list(project_id);
        let added = state.edits.added(project_id);
        let checks = state.checks.list(project_id);
        if next.recorded_at.is_none() && asof.anything_after(&decisions, &edits, &added, &checks)? {
            return Err(MOMENT_NOT_KEPT.to_string());
        }
        // Every stamp the filters read must be readable before anything is exported.
        asof.decisions(decisions)?;
        asof.edits(edits)?;
        asof.added(added)?;
        asof.checks(checks)?;
        Ok(Some(asof))
    }

    /// Whether any record was made, revoked or discarded after the cutoff.
    fn anything_after(
        &self,
        decisions: &[Decision],
        edits: &[Edit],
        added: &[AddedFinding],
        checks: &[CheckRecord],
    ) -> Result<bool, String> {
        let stamps = decisions
            .iter()
            .flat_map(|d| {
                [
                    ("decision", Some(&d.decided_at)),
                    ("decision's revoke", d.revoked_at.as_ref()),
                ]
            })
            .chain(edits.iter().flat_map(|e| {
                [
                    ("edit", Some(&e.at)),
                    ("edit's discard", e.discarded_at.as_ref()),
                ]
            }))
            .chain(added.iter().map(|a| ("added finding", Some(&a.at))))
            .chain(checks.iter().flat_map(|c| {
                let answers = c.answers_given.iter().flat_map(|a| {
                    [
                        ("answer", Some(&a.at)),
                        ("answer's undo", a.taken_back_at.as_ref()),
                    ]
                });
                [
                    ("check", Some(&c.at)),
                    ("check's undo", c.taken_back_at.as_ref()),
                ]
                .into_iter()
                .chain(answers)
            }));
        let mut found = false;
        for (what, value) in stamps {
            if let Some(value) = value {
                found |= self.after(what, value)?;
            }
        }
        Ok(found)
    }

    fn after(&self, what: &str, value: &str) -> Result<bool, String> {
        Ok(parse(what, value)? > self.cutoff)
    }

    /// The decisions in force at the cutoff: made by then, and not yet revoked.
    pub(crate) fn decisions(&self, all: Vec<Decision>) -> Result<Vec<Decision>, String> {
        let mut out = Vec::with_capacity(all.len());
        for mut d in all {
            if self.after("decision", &d.decided_at)? {
                continue;
            }
            if let Some(revoked) = d.revoked_at.as_deref() {
                if self.after("decision's revoke", revoked)? {
                    d.revoked_at = None;
                }
            }
            out.push(d);
        }
        Ok(out)
    }

    /// Leave the changes that hold this export: a decision made by the cutoff that is not stored yet
    /// belongs to the inspection and is missing from it. One whose moment nobody can say holds it
    /// too. An undo counts from the moment it is stored, so it can only fall after the cutoff.
    pub(crate) fn keep_what_is_missing(&self, unsynced: &mut Vec<UnsyncedChange>) {
        unsynced.retain(|c| {
            c.change == UnsyncedKind::Decision
                && !self.after("decision", &c.decided_at).unwrap_or(false)
        });
    }

    /// The edits made by the cutoff, those discarded after it counted as not discarded.
    pub(crate) fn edits(&self, all: Vec<Edit>) -> Result<Vec<Edit>, String> {
        let mut out = Vec::with_capacity(all.len());
        for mut e in all {
            if self.after("edit", &e.at)? {
                continue;
            }
            if let Some(discarded) = e.discarded_at.as_deref() {
                if self.after("edit's discard", discarded)? {
                    e.discarded_at = None;
                }
            }
            out.push(e);
        }
        Ok(out)
    }

    /// The checks written by the cutoff with the answers given by then. What was taken back after it
    /// counts as standing.
    pub(crate) fn checks(&self, all: Vec<CheckRecord>) -> Result<Vec<CheckRecord>, String> {
        let stood = |what: &str, taken_back: &mut Option<String>| -> Result<(), String> {
            if let Some(at) = taken_back.as_deref() {
                if self.after(what, at)? {
                    *taken_back = None;
                }
            }
            Ok(())
        };
        let mut out = Vec::with_capacity(all.len());
        for mut check in all {
            if self.after("check", &check.at)? {
                continue;
            }
            stood("check's undo", &mut check.taken_back_at)?;
            let mut answers = Vec::with_capacity(check.answers_given.len());
            for mut answer in std::mem::take(&mut check.answers_given) {
                if self.after("answer", &answer.at)? {
                    continue;
                }
                stood("answer's undo", &mut answer.taken_back_at)?;
                answers.push(answer);
            }
            check.answers_given = answers;
            out.push(check);
        }
        Ok(out)
    }

    /// The findings added by the cutoff.
    pub(crate) fn added(&self, all: Vec<AddedFinding>) -> Result<Vec<AddedFinding>, String> {
        let mut out = Vec::with_capacity(all.len());
        for a in all {
            if !self.after("added finding", &a.at)? {
                out.push(a);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
