//! When a row became critical or high through the reviewer's own work.
//!
//! A decision made on a group counts for a critical or high row only when the row was shown at that
//! severity (`release_gate::needs_decision`). The rules can raise a saved row when it is loaded
//! ([`crate::severity_bounds::settle`]); the reviewer can too: another rule with a minimum, a
//! departure called a defect, such a change taken back, another standard. Each of these has a
//! time. The row is worked out again as it was after each of them, and the last moment it became more
//! severe and was critical or high from then on is marked on it: from medium to high, and from high
//! to critical. A decision made since counts.

use std::collections::HashMap;

use camerata_api_types::audit::RuleConvention;
use camerata_api_types::decisions::{effective_by_key, Decision, StandardRuling};
use camerata_api_types::edits::{Edit, EditField};
use camerata_rules::RuleSet;
use chrono::{DateTime, Utc};

use super::apply_edits;
use crate::onboard::{Finding, ScanReport};
use crate::severity_bounds::settle::{is_major, rank_of, settle_rows, RAISED_ON_LOAD_CAPTURE};
use crate::severity_bounds::severity_is_the_reviewers;

type Time = DateTime<Utc>;

/// A stored time. One that cannot be read counts as later than every decision: the row is asked
/// about once more, never let through unseen.
fn time(at: &str) -> Time {
    DateTime::parse_from_rfc3339(at).map_or(Time::MAX_UTC, |t| t.with_timezone(&Utc))
}

/// Whether a record made at `from` and taken back at `until` was in force right after `now`.
fn in_force(from: &str, until: Option<&str>, now: Time) -> bool {
    time(from) <= now && until.is_none_or(|until| time(until) > now)
}

/// Whether an edit of `field` lets the rules move the severity of a row. An edit of the severity
/// itself does not count here: a group decision covers a row that carries one only when that severity
/// was set on the same group, and those are [`mark_decided_under_a_severity`]'s.
fn moves_severity(field: EditField) -> bool {
    matches!(field, EditField::RuleId | EditField::Kind)
}

/// The reviewer's work that can raise a row, and the rows as they were before it.
pub(super) struct Raises<'a> {
    /// Taken back ones too: taking one back is a change like any other.
    edits: HashMap<&'a str, Vec<&'a Edit>>,
    /// The rows of a ruled rule after each change of a ruling, the oldest (no ruling) first.
    ruled: Vec<(Time, HashMap<String, Finding>)>,
    /// The rows with an edit, as they were before the edits.
    unedited: HashMap<String, Finding>,
}

impl<'a> Raises<'a> {
    /// `report` is the report before the rulings; `edits` and `rulings` hold the ones taken back.
    pub(super) fn new(report: &ScanReport, edits: &'a [Edit], rulings: &[StandardRuling]) -> Self {
        let mut by_row: HashMap<&str, Vec<&Edit>> = HashMap::new();
        for e in edits.iter().filter(|e| moves_severity(e.field)) {
            by_row.entry(e.key.as_str()).or_default().push(e);
        }
        Self {
            edits: by_row,
            ruled: rows_after_each_ruling(report, rulings),
            unedited: HashMap::new(),
        }
    }

    /// Remember the rows the edits are about to change.
    pub(super) fn before_the_edits(&mut self, rows: &[Finding]) {
        self.unedited = rows
            .iter()
            .filter(|f| self.edits.contains_key(f.site_key.as_str()))
            .map(|f| (f.site_key.clone(), f.clone()))
            .collect();
    }

    /// Mark every row of `rows` that is critical or high and once was less severe, with the moment
    /// of its last raise ([`Self::last_raise`]). A mark that is later already stands.
    pub(super) fn mark(&self, rows: &mut [Finding], rules: Option<&RuleSet>) {
        for f in rows {
            if !is_major(&f.severity) || severity_is_the_reviewers(f) {
                continue;
            }
            let Some(raised) = self.last_raise(f, rules) else {
                continue;
            };
            let stands = f
                .captures
                .get(RAISED_ON_LOAD_CAPTURE)
                .is_some_and(|at| time(at) >= raised);
            if !stands {
                f.captures
                    .insert(RAISED_ON_LOAD_CAPTURE.to_string(), raised.to_rfc3339());
            }
        }
    }

    /// The last moment after which `f` was critical or high and before which it was less severe. A
    /// step from high to critical is one: who decided the row while it was high did not decide it
    /// as critical. A step up that was taken back is none: the row is as severe as it was before
    /// the step, and was seen like that.
    fn last_raise(&self, f: &Finding, rules: Option<&RuleSet>) -> Option<Time> {
        let edits = self.edits.get(f.site_key.as_str());
        let edits: &[&Edit] = edits.map_or(&[], Vec::as_slice);
        let was_ruled = self
            .ruled
            .iter()
            .any(|(_, rows)| rows.contains_key(&f.site_key));
        if edits.is_empty() && !was_ruled {
            return None;
        }
        let mut times: Vec<Time> = edits
            .iter()
            .flat_map(|e| std::iter::once(e.at.as_str()).chain(e.discarded_at.as_deref()))
            .map(time)
            .collect();
        if was_ruled {
            times.extend(self.ruled.iter().map(|(at, _)| *at));
        }
        times.push(Time::MIN_UTC);
        times.sort_unstable();
        times.dedup();
        let shown = rank_of(&f.severity);
        // As severe as can be, so the first moment, which has nothing before it, is no raise.
        let mut was = 0;
        let mut raised = None;
        for at in times {
            let severity = self.severity_after(f, edits, was_ruled, at, rules);
            // Not shown at all: less severe than any severity.
            let now = severity.as_deref().map_or(u8::MAX, rank_of);
            if now < was && was > shown && severity.as_deref().is_some_and(is_major) {
                raised = Some(at);
            }
            was = now;
        }
        raised
    }

    /// The severity the table showed `f` at right after `at`. None when it did not show the row.
    fn severity_after(
        &self,
        f: &Finding,
        edits: &[&Edit],
        was_ruled: bool,
        at: Time,
        rules: Option<&RuleSet>,
    ) -> Option<String> {
        let key = f.site_key.as_str();
        let base = if was_ruled {
            // A row the rulings of then did not have was not shown at all.
            let then = self.ruled.iter().rev().find(|(from, _)| *from <= at);
            then.and_then(|(_, rows)| rows.get(key))
        } else {
            self.unedited.get(key)
        }?;
        let then: Vec<&Edit> = edits
            .iter()
            .copied()
            .filter(|e| in_force(&e.at, e.discarded_at.as_deref(), at))
            .collect();
        let mut row = [base.clone()];
        apply_edits(&mut row, &then);
        settle_rows(&mut row, rules);
        let [row] = row;
        Some(row.severity)
    }
}

/// Mark every critical or high row that has a group decision made while a severity set on the group
/// showed it less severe, and that severity is gone now. Whoever decided the group did not see the
/// row this severe. The routes refuse to take such a severity back; this holds for every other way
/// it can go (two requests at the same moment, an edit that went stale).
///
/// Moments are whole seconds. A severity taken back in the second of the decision counts as gone
/// after it: the row is asked about once more, never let through unseen.
pub(super) fn mark_decided_under_a_severity(
    rows: &mut [Finding],
    edits: &[Edit],
    records: &[Decision],
) {
    let mut gone: HashMap<&str, Vec<&Edit>> = HashMap::new();
    let on_a_group = |e: &&Edit| e.field == EditField::Severity && e.group_node.is_some();
    for e in edits.iter().filter(on_a_group) {
        gone.entry(e.key.as_str()).or_default().push(e);
    }
    if gone.is_empty() {
        return;
    }
    let in_force = effective_by_key(records);
    for f in rows.iter_mut().filter(|f| is_major(&f.severity)) {
        let Some(edits) = gone.get(f.site_key.as_str()) else {
            continue;
        };
        let record = in_force.get(f.site_key.as_str());
        let Some(record) = record.filter(|r| r.inherited_from.is_some()) else {
            continue;
        };
        let decided = time(&record.decided_at);
        let stood = |e: &&&Edit| {
            let until = e.discarded_at.as_deref().map(time);
            time(&e.at) <= decided && until.is_none_or(|until| until >= decided)
        };
        let Some(shown) = edits.iter().rev().find(stood) else {
            continue;
        };
        if rank_of(&shown.new) <= rank_of(&f.severity) {
            continue;
        }
        let Some(after) = decided.checked_add_signed(chrono::Duration::seconds(1)) else {
            continue;
        };
        let raised = shown.discarded_at.as_deref().map_or(after, time).max(after);
        let mark = f.captures.get(RAISED_ON_LOAD_CAPTURE);
        if mark.is_none_or(|at| time(at) < raised) {
            f.captures
                .insert(RAISED_ON_LOAD_CAPTURE.to_string(), raised.to_rfc3339());
        }
    }
}

/// The rows of every rule with a ruling, before any of `rulings` and after each change of one.
/// Empty without a ruling, the common case.
fn rows_after_each_ruling(
    report: &ScanReport,
    rulings: &[StandardRuling],
) -> Vec<(Time, HashMap<String, Finding>)> {
    if rulings.is_empty() {
        return Vec::new();
    }
    let is_ruled = |repo: &str, rule_id: &str| {
        rulings
            .iter()
            .any(|r| r.repo == repo && r.rule_id.eq_ignore_ascii_case(rule_id))
    };
    let conventions: Vec<RuleConvention> = report
        .conventions
        .iter()
        .filter(|c| is_ruled(&c.repo, &c.rule_id))
        .cloned()
        .collect();
    let mut times: Vec<Time> = rulings
        .iter()
        .flat_map(|r| std::iter::once(r.decided_at.as_str()).chain(r.revoked_at.as_deref()))
        .map(time)
        .collect();
    times.push(Time::MIN_UTC);
    times.sort_unstable();
    times.dedup();
    times
        .into_iter()
        .map(|at| {
            let then: Vec<StandardRuling> = rulings
                .iter()
                .filter(|r| in_force(&r.decided_at, r.revoked_at.as_deref(), at))
                .map(|r| StandardRuling {
                    revoked_at: None,
                    ..r.clone()
                })
                .collect();
            let mut rows = report.findings.clone();
            crate::conventions::resolve_with_discarded(
                &mut rows,
                &mut conventions.clone(),
                &then,
                &report.discarded,
            );
            let of_ruled_rules = rows
                .into_iter()
                .filter(|f| is_ruled(&f.repo, &f.rule_id))
                .map(|f| (f.site_key.clone(), f))
                .collect();
            (at, of_ruled_rules)
        })
        .collect()
}

#[cfg(test)]
#[path = "raised_tests.rs"]
mod tests;
