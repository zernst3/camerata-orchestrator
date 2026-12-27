//! The counts behind the report, from the reviewed statuses. The page is made from them, and the
//! gate counts them again from the same statuses.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::evidence::FileRead;
use super::review::Reviewed;
use super::statuses::{FixStatus, NewProblem};
use crate::reinspection::delivered::Severity;

/// How many problems have each status.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StatusCounts {
    pub fixed: usize,
    pub still_open: usize,
    pub moved: usize,
    pub regressed: usize,
    pub not_confirmed: usize,
}

impl StatusCounts {
    /// Still open, moved and returned together.
    #[must_use]
    pub fn open(&self) -> usize {
        self.still_open + self.moved + self.regressed
    }

    fn add(&mut self, status: FixStatus) {
        *match status {
            FixStatus::Fixed => &mut self.fixed,
            FixStatus::StillOpen => &mut self.still_open,
            FixStatus::Moved => &mut self.moved,
            FixStatus::Regressed => &mut self.regressed,
            FixStatus::NotConfirmed => &mut self.not_confirmed,
        } += 1;
    }

    #[must_use]
    pub fn of(&self, status: FixStatus) -> usize {
        match status {
            FixStatus::Fixed => self.fixed,
            FixStatus::StillOpen => self.still_open,
            FixStatus::Moved => self.moved,
            FixStatus::Regressed => self.regressed,
            FixStatus::NotConfirmed => self.not_confirmed,
        }
    }

    #[must_use]
    pub fn total(&self) -> usize {
        FixStatus::ALL.iter().map(|s| self.of(*s)).sum()
    }
}

/// Problems by severity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeverityCounts {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

impl SeverityCounts {
    fn add(&mut self, severity: Severity) {
        *match severity.counted() {
            Severity::Critical => &mut self.critical,
            Severity::High => &mut self.high,
            Severity::Medium => &mut self.medium,
            Severity::Low | Severity::Info => &mut self.low,
        } += 1;
    }

    #[must_use]
    pub fn total(&self) -> usize {
        self.critical + self.high + self.medium + self.low
    }

    /// Critical and high together.
    #[must_use]
    pub fn major(&self) -> usize {
        self.critical + self.high
    }
}

/// What the client had decided about the problems that are not fixed. Only counts: no free text
/// reaches the report.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remaining {
    pub accepted_risk: usize,
    pub fix_later: usize,
    /// Everything else: to be fixed.
    pub to_fix: usize,
}

/// Every count and condition the report rests on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Facts {
    /// The original report's problems by severity, in full. Its dependency advisories are not
    /// among them, because the package counts them apart.
    pub original: SeverityCounts,
    /// The critical and high ones by status.
    pub major: StatusCounts,
    /// The medium and low ones by status.
    pub other: StatusCounts,
    /// Not fixed, by the client's decision.
    pub remaining: Remaining,
    /// The original report's critical and high dependency advisories by status.
    pub major_advisories: StatusCounts,
    /// Its medium and low ones by status.
    pub other_advisories: StatusCounts,
    /// New problems anywhere in the inspected code.
    pub new: SeverityCounts,
    /// The new critical and high ones that are in files that did not change.
    pub new_major_elsewhere: usize,
    /// Files with source code that changed between the two commits.
    pub changed_files: usize,
    /// Those of them that were not read in full.
    pub changed_not_read: usize,
    /// The later inspection ran with the original library, all of its rules as they were.
    pub same_rules: bool,
    /// How many of the original rules it did not have, had switched off or had with another text.
    pub rules_changed: usize,
    /// How many rules it could not complete.
    pub rules_not_completed: usize,
}

impl Facts {
    /// Count `reviewed`.
    #[must_use]
    pub fn of(reviewed: &Reviewed) -> Self {
        let seen = &reviewed.verification;
        let rules_changed = seen.rules.changed.as_ref().map_or(0, Vec::len);
        let mut facts = Self {
            same_rules: rules_changed == 0 && seen.rules.same_as(&seen.original),
            rules_changed,
            rules_not_completed: seen.not_completed.len(),
            ..Self::default()
        };
        for problem in &reviewed.problems {
            if problem.found.is_advisory() {
                if problem.found.severity.is_major() {
                    facts.major_advisories.add(problem.status);
                } else {
                    facts.other_advisories.add(problem.status);
                }
                continue;
            }
            facts.original.add(problem.found.severity);
            if problem.found.severity.is_major() {
                facts.major.add(problem.status);
            } else {
                facts.other.add(problem.status);
            }
            if problem.status != FixStatus::Fixed {
                let kind = problem.found.decision.as_ref().map(|d| d.kind.as_str());
                *match kind {
                    Some("Ignored" | "BaselineAccepted" | "WaivedInline") => {
                        &mut facts.remaining.accepted_risk
                    }
                    Some("TechDebtLater") => &mut facts.remaining.fix_later,
                    _ => &mut facts.remaining.to_fix,
                } += 1;
            }
        }
        for new in reviewed.new_problems() {
            facts.new.add(new.severity);
            facts.new_major_elsewhere +=
                usize::from(new.severity.is_major() && !new.in_changed_file);
        }
        for file in &reviewed.verification.changed {
            if file.read != FileRead::NotCode {
                facts.changed_files += 1;
                facts.changed_not_read += usize::from(file.read != FileRead::InFull);
            }
        }
        facts
    }

    /// Whether every critical and high problem of the original report is fixed, and every critical
    /// and high dependency advisory too: a reader of the sentence does not know that the package
    /// counts those apart.
    #[must_use]
    pub fn all_major_fixed(&self) -> bool {
        self.original.major() == self.major.total()
            && self.major.fixed == self.original.major()
            && self.major_advisories.fixed == self.major_advisories.total()
    }

    /// The dependency advisories of the original report by status, whatever their severity.
    #[must_use]
    pub fn advisories(&self) -> StatusCounts {
        let (a, b) = (&self.major_advisories, &self.other_advisories);
        StatusCounts {
            fixed: a.fixed + b.fixed,
            still_open: a.still_open + b.still_open,
            moved: a.moved + b.moved,
            regressed: a.regressed + b.regressed,
            not_confirmed: a.not_confirmed + b.not_confirmed,
        }
    }

    /// Whether the report may say that the changed code shows no new critical or high problem:
    /// every changed file was read in full, every rule is the original one and was completed, and
    /// none was reported. One in a file that did not change counts too, so that the sentence never
    /// hides it.
    #[must_use]
    pub fn no_new_major(&self) -> bool {
        self.changed_not_read == 0
            && self.same_rules
            && self.rules_not_completed == 0
            && self.new.major() == 0
    }
}

/// New problems, the worst first, then by place.
pub(super) fn worst_first(mut new: Vec<&NewProblem>) -> Vec<&NewProblem> {
    new.sort_by(|a, b| (a.severity, &a.at).cmp(&(b.severity, &b.at)));
    new
}

/// How many of `items` fall under each key.
pub(super) fn tally<K: Ord>(items: impl Iterator<Item = K>) -> BTreeMap<K, usize> {
    let mut out = BTreeMap::new();
    for item in items {
        *out.entry(item).or_default() += 1;
    }
    out
}
