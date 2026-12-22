//! An earlier inspection exported again (#1189).
//!
//! An earlier inspection is exported from its own saved report, with the rules frozen with it
//! ([`crate::export_rules`], #560) and the decisions, edits and added findings it had when the
//! next inspection replaced it. The project keeps one set of decisions and edits, each stamped with
//! the moment it was made (and the moment it was revoked or discarded), so "as then" is read from
//! those stamps: no saved format changes.
//!
//! The moment is the **cutoff**: when the next newer inspection finished. A record made after it is
//! not part of the earlier inspection; a record revoked or discarded after it was still in force
//! then. The latest inspection has no cutoff: it is exported with everything as it stands.
//!
//! A stamp that cannot be read as a date fails the export with one sentence. The earlier
//! inspection's decisions are not guessed.

use chrono::{DateTime, FixedOffset};

use crate::edits::AddedFinding;
use crate::AppState;
use camerata_api_types::decisions::Decision;
use camerata_api_types::edits::Edit;

/// The records of one project as they stood at one moment.
#[derive(Debug, Clone)]
pub(crate) struct AsOf {
    cutoff: DateTime<FixedOffset>,
}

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
        let Some(next) = at.checked_sub(1).and_then(|i| newest_first.get(i)) else {
            return Ok(None);
        };
        let cutoff = parse("later inspection", &next.finished_at)?;
        let asof = Self { cutoff };
        // Every stamp the filters read must be readable before anything is exported.
        asof.decisions(state.decisions.list(project_id))?;
        asof.edits(state.edits.list(project_id))?;
        asof.added(state.edits.added(project_id))?;
        Ok(Some(asof))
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
