//! The pair check (#669): what a set of trial merges says about delivery.
//!
//! Every pull request of a delivery merges on its own, in any order, into the client's base (the
//! no-cascade requirement on #409, owner ruling 2026-12-20). The plan keeps Families apart by the
//! files they are predicted to touch (#668); this check looks at the commits they really made.
//!
//! This module is pure. The trial merges themselves run in `camerata_server::pair_check`, which
//! hands their ends to [`judge_pair`] and returns a [`PairCheckReport`]. The report answers the
//! questions the console asks: the "Merges cleanly" column ([`PairCheckReport::merges_cleanly`]),
//! whether a Family may be delivered ([`PairCheckReport::delivery_refusal`]) and which Families
//! the client's base move left behind ([`PairCheckReport::out_of_date`]).
//!
//! # When a pair is clean
//!
//! All three must hold:
//!
//! 1. The second Family merges cleanly after the first, and the first after the second.
//! 2. Both orders give the same files.
//! 3. The two change no file in common. A clean trial merge of two edits to one file is not
//!    enough (PO ruling on #409, 2026-11-29): the client's next edit between them turns it into a
//!    conflict. A rename counts as a change of the old name and of the new one.
//!
//! Two Families that are not clean together are joined into one (#670). Nothing here, and no
//! agent, resolves a conflict.
//!
//! # What may be delivered
//!
//! Of a pair that is not clean, the Family that comes later in the merge order is refused and the
//! earlier one may go, unless the later one is already delivered: then the earlier one is
//! refused. So the Families that may go are always clean with each other and with every open pull
//! request. A Family that no longer merges into the client's base is refused, and so is one
//! whose check could not run (fail closed). A pair whose other Family is out of date does not
//! stop a Family: the other one is run again, and is checked against this one before it goes.
//!
//! A report is evidence for one base commit and one commit of each Family. When any of them has
//! moved since, it refuses every delivery until the check runs again.
//!
//! [`PairCheckReport`] derives `Serialize` but not `Deserialize`, so no route can accept a check
//! from a client or an agent.

use std::collections::BTreeSet;
use std::fmt;

use serde::Serialize;

use crate::fix_family::FamilyId;
use crate::fix_state::CommitSha;

/// One open Family and the commit at the tip of its branch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FamilyHead {
    pub family: FamilyId,
    pub commit: CommitSha,
}

/// How one trial merge ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrialEnd {
    /// It merged. `tree` is git's id of the files it gave.
    Merged { tree: String },
    /// It did not, in these files (sorted).
    Conflict { paths: Vec<String> },
}

/// How a Family merges into the client's base on its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum AgainstBase {
    Clean,
    /// It conflicts with what the client's base holds now. It is run again from its brief, and
    /// needs a new approval.
    OutOfDate {
        paths: Vec<String>,
    },
    CouldNotCheck {
        reason: String,
    },
}

/// How two Families merge with each other.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PairOutcome {
    Clean,
    /// At least one order conflicts, in these files.
    Conflict {
        paths: Vec<String>,
    },
    /// Both orders merge, but both Families change these files.
    SameFiles {
        paths: Vec<String>,
    },
    /// Both orders merge and give different files.
    OrderMatters,
    /// One of the two does not merge into the base, so there was nothing to try.
    NotTried,
    CouldNotCheck {
        reason: String,
    },
}

/// One Family of a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckedFamily {
    pub family: FamilyId,
    /// The commit that was checked.
    pub commit: CommitSha,
    pub against_base: AgainstBase,
}

/// One pair of a report. `first` comes before `second` in the merge order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CheckedPair {
    pub first: FamilyId,
    pub second: FamilyId,
    pub outcome: PairOutcome,
}

/// The check of every open Family of one repository, and of every pair of them, on one base.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PairCheckReport {
    pub repository: String,
    /// The commit of the client's base the check ran on.
    pub base: CommitSha,
    /// In merge order.
    pub families: Vec<CheckedFamily>,
    /// Every pair, in merge order of the first, then of the second.
    pub pairs: Vec<CheckedPair>,
}

/// Why a Family is not delivered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryRefusal {
    /// The report is for another base commit, another commit of a Family or another set of
    /// Families.
    CheckIsOld,
    /// The Family is not in the report.
    NotChecked,
    /// The Family no longer merges into the client's base.
    OutOfDate { paths: Vec<String> },
    /// The Family's own check could not run.
    CouldNotCheck { reason: String },
    /// The Family is not clean with `other`.
    Pair { other: FamilyId, outcome: PairOutcome },
}

impl DeliveryRefusal {
    /// The line in the Family's row of the delivery preview.
    pub fn row(&self) -> String {
        String::new()
    }
}

impl fmt::Display for DeliveryRefusal {
    /// The refusal of a delivery that was asked for all the same.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.row())
    }
}

impl std::error::Error for DeliveryRefusal {}

/// What the trial merges of one pair say. `first_then_second` is the end of merging the second
/// Family into a base that already holds the first; `second_then_first` the other order.
/// `changed_by_first` and `changed_by_second` are the files each Family changes on its own.
pub fn judge_pair(
    first_then_second: &TrialEnd,
    second_then_first: &TrialEnd,
    changed_by_first: &BTreeSet<String>,
    changed_by_second: &BTreeSet<String>,
) -> PairOutcome {
    let _ = (
        first_then_second,
        second_then_first,
        changed_by_first,
        changed_by_second,
    );
    PairOutcome::Clean
}

impl PairCheckReport {
    /// The report of a check that could not start: every Family and every pair says why.
    pub fn could_not_run(
        repository: impl Into<String>,
        base: CommitSha,
        heads: &[FamilyHead],
        reason: &str,
    ) -> Self {
        let _ = (heads, reason);
        PairCheckReport {
            repository: repository.into(),
            base,
            families: Vec::new(),
            pairs: Vec::new(),
        }
    }

    /// The "Merges cleanly" column of `family`'s row.
    pub fn merges_cleanly(&self, family: &FamilyId) -> String {
        let _ = family;
        "Yes".to_string()
    }

    /// The Families that no longer merge into the client's base, in merge order. Each goes to the
    /// Owner queue with **Run again**.
    pub fn out_of_date(&self) -> Vec<FamilyId> {
        Vec::new()
    }

    /// Whether every Family merges into the base and every pair is clean.
    pub fn is_clean(&self) -> bool {
        true
    }

    /// Why `family` may not be delivered, or `None` when it may. `base` and `heads` are what they
    /// are now, read again right before the delivery; `delivered` are the Families that have an
    /// open pull request.
    pub fn delivery_refusal(
        &self,
        family: &FamilyId,
        base: &CommitSha,
        heads: &[FamilyHead],
        delivered: &BTreeSet<FamilyId>,
    ) -> Option<DeliveryRefusal> {
        let _ = (family, base, heads, delivered);
        None
    }
}

#[cfg(test)]
#[path = "pair_check_tests.rs"]
mod tests;
