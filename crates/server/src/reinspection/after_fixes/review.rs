//! The owner's confirmations and corrections (#447).
//!
//! Every critical and high status is confirmed before a report can go out. The events are only
//! ever added, each with who and when. A confirmation names the exact status and evidence it was
//! given for ([`StatusMark`]), so it stops counting when either changes.
//!
//! A correction names what the owner was shown in the same way. When that changed, it lapses: the
//! status is the engine's again, and the problem waits for the owner whatever its severity, so that
//! neither a "Fixed" nor a "Still open" of the owner disappears unseen.
//!
//! A correction may always make a status worse, except that a problem found in its old file is not
//! Moved. It may only say Fixed where the evidence the ruling asks for is there
//! ([`PlaceStatus::supports_fixed`]): the owner settles a contradiction, and never fills a gap in
//! the evidence.
//!
//! [`PlaceStatus::supports_fixed`]: super::statuses::PlaceStatus::supports_fixed

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::statuses::{FixStatus, NewProblem, ProblemStatus, Verification, Why};
use crate::reinspection::delivered::RowId;

/// The status and the evidence a confirmation was given for, as a hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct StatusMark(pub String);

/// What the owner did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    /// The status is right. `mark` is the one the owner was shown.
    Confirm { mark: StatusMark },
    /// Take the confirmation back.
    Revoke,
    /// The status is another one. `mark` is the one the owner was shown.
    Correct { status: FixStatus, mark: StatusMark },
}

/// One event of the review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewEvent {
    pub row: RowId,
    #[serde(flatten)]
    pub action: Action,
    /// Needed for a correction, and to confirm a status the fix record disagrees with.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    pub by: String,
    /// RFC 3339, UTC.
    pub at: String,
}

/// Why an event is refused. [`std::fmt::Display`] is the sentence the owner reads.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReviewRefusal {
    #[error("This problem is not on the client's list.")]
    UnknownProblem,
    #[error("Say who decides.")]
    NoName,
    #[error("Write a reason.")]
    NoReason,
    #[error("The status changed after you opened it. Look at it again.")]
    StatusChanged,
    #[error("The fix record and this status disagree. Write a reason to confirm it.")]
    Disagrees,
    #[error("It cannot be called fixed: {0}")]
    NotProven(String),
    #[error("It was found in the file it was in before, so it did not move.")]
    NotMoved,
    #[error("It already has this status.")]
    SameStatus,
    #[error("It is not confirmed.")]
    NotConfirmed,
}

/// Who confirmed a status, and when.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Confirmation {
    pub by: String,
    pub at: String,
}

/// A problem with the owner's review applied.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ReviewedProblem {
    /// What the engine found. Its own status stays as it was.
    #[serde(flatten)]
    pub found: ProblemStatus,
    /// The status that counts: the engine's, or the owner's correction.
    pub status: FixStatus,
    pub corrected: bool,
    /// The owner corrected it, and what the owner was shown then has changed since.
    pub lapsed: bool,
    pub mark: StatusMark,
    pub confirmed: Option<Confirmation>,
}

impl ReviewedProblem {
    /// Whether the owner still has to confirm it.
    #[must_use]
    pub fn waits(&self) -> bool {
        (self.found.severity.is_major() || self.lapsed) && self.confirmed.is_none()
    }

    /// Whether the fix record disagrees with the status that counts.
    #[must_use]
    pub fn disagreement(&self) -> Option<String> {
        if !self.corrected {
            return self.found.disagrees.clone();
        }
        let status = self.status.as_reinspection();
        match &self.found.fix {
            Some(fix) => (!crate::fix_record_agreement::agrees(fix.claim, status))
                .then(|| crate::fix_record_agreement::held_sentence(&fix.line, status)),
            None => self.found.disagrees.clone(),
        }
    }
}

/// A verification with the review applied: what the report and its checks are made from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Reviewed {
    #[serde(skip)]
    pub verification: Verification,
    pub problems: Vec<ReviewedProblem>,
}

impl Reviewed {
    /// Apply `events`, in order. Events for a problem that is not listed do nothing.
    #[must_use]
    pub fn of(verification: &Verification, events: &[ReviewEvent]) -> Self {
        let problems = verification
            .problems
            .iter()
            .map(|found| {
                let mut problem = ReviewedProblem {
                    status: found.status,
                    corrected: false,
                    lapsed: false,
                    mark: mark(found, found.status),
                    confirmed: None,
                    found: found.clone(),
                };
                for event in events.iter().filter(|e| e.row == found.row) {
                    match &event.action {
                        Action::Confirm { mark } => {
                            problem.confirmed = (*mark == problem.mark).then(|| Confirmation {
                                by: event.by.clone(),
                                at: event.at.clone(),
                            });
                        }
                        Action::Revoke => problem.confirmed = None,
                        Action::Correct {
                            status,
                            mark: shown,
                        } => {
                            // The owner decided on other evidence than today's.
                            if *shown != problem.mark || refused(found, *status).is_some() {
                                problem.lapsed = true;
                                continue;
                            }
                            problem.lapsed = false;
                            problem.status = *status;
                            problem.corrected = *status != found.status;
                            problem.mark = mark(found, *status);
                            problem.confirmed = None;
                        }
                    }
                }
                problem
            })
            .collect();
        Self {
            verification: verification.clone(),
            problems,
        }
    }

    /// The new problems, and two kinds of reports that were matched to an old one:
    ///
    /// - what was reported at the place of a problem that the owner called fixed against it. When
    ///   the old one is gone, that report is about something else;
    /// - a critical or high report for a problem that the original report lists as medium or low.
    ///   Without this the summary would count no critical or high problem for it anywhere.
    #[must_use]
    pub fn new_problems(&self) -> Vec<&NewProblem> {
        let matched = self.problems.iter().flat_map(|p| {
            let gone = p.status == FixStatus::Fixed;
            let minor = !p.found.severity.is_major();
            p.found
                .places
                .iter()
                .flat_map(|place| &place.reported)
                .filter(move |new| gone || (minor && new.severity.is_major()))
        });
        let mut seen = std::collections::BTreeSet::new();
        super::facts::worst_first(
            self.verification
                .new_problems
                .iter()
                .chain(matched)
                .filter(|new| seen.insert((&new.row, &new.at)))
                .collect(),
        )
    }

    /// The problems the owner has not confirmed: every critical and high one, and each whose
    /// correction lapsed.
    #[must_use]
    pub fn waiting(&self) -> Vec<&ReviewedProblem> {
        self.problems.iter().filter(|p| p.waits()).collect()
    }
}

/// Why the evidence of `problem` does not carry a correction to `status`; `None` when it does.
fn refused(problem: &ProblemStatus, status: FixStatus) -> Option<ReviewRefusal> {
    match status {
        FixStatus::Fixed => not_proven(problem).map(ReviewRefusal::NotProven),
        // The page names where it is now, and that is not another file.
        FixStatus::Moved => (!problem.now_at().is_empty() && !problem.only_in_other_files())
            .then_some(ReviewRefusal::NotMoved),
        FixStatus::StillOpen | FixStatus::Regressed | FixStatus::NotConfirmed => None,
    }
}

/// Why `problem` can't be called fixed; `None` when the evidence carries it.
fn not_proven(problem: &ProblemStatus) -> Option<String> {
    if problem.places.is_empty() {
        return Some("No place of it is known.".to_string());
    }
    let place = problem.places.iter().find(|p| !p.supports_fixed())?;
    let why = match &place.outcome {
        super::statuses::PlaceOutcome::NotConfirmed { reasons } => reasons
            .iter()
            .filter(|why| !why.owner_may_settle())
            .map(Why::sentence)
            .collect::<Vec<_>>()
            .join(" "),
        _ => "The problem was found at the final commit.".to_string(),
    };
    let other_repo = place.original.repo != problem.places[0].original.repo;
    Some(problem.about(&place.original, &why, other_repo))
}

/// The mark of `status` with the evidence of `problem`.
fn mark(problem: &ProblemStatus, status: FixStatus) -> StatusMark {
    let seen = serde_json::json!({
        "row": problem.row,
        "severity": problem.severity,
        "status": status,
        "found": problem.status,
        "places": problem.places,
        "fix": problem.fix,
        "disagrees": problem.disagrees,
    });
    StatusMark(format!(
        "sha256:{:x}",
        Sha256::digest(seen.to_string().as_bytes())
    ))
}

/// Check that `event` may be added to `events`. Nothing is stored here.
///
/// # Errors
/// [`ReviewRefusal`] when the event may not be added.
pub fn check(
    verification: &Verification,
    events: &[ReviewEvent],
    event: &ReviewEvent,
) -> Result<(), ReviewRefusal> {
    let now = Reviewed::of(verification, events);
    let problem = now
        .problems
        .iter()
        .find(|p| p.found.row == event.row)
        .ok_or(ReviewRefusal::UnknownProblem)?;
    if event.by.trim().is_empty() {
        return Err(ReviewRefusal::NoName);
    }
    let no_reason = event.reason.trim().is_empty();
    match &event.action {
        Action::Confirm { mark } | Action::Correct { mark, .. } if *mark != problem.mark => {
            Err(ReviewRefusal::StatusChanged)
        }
        Action::Confirm { .. } if no_reason && problem.disagreement().is_some() => {
            Err(ReviewRefusal::Disagrees)
        }
        Action::Confirm { .. } => Ok(()),
        Action::Revoke if problem.confirmed.is_none() => Err(ReviewRefusal::NotConfirmed),
        Action::Revoke => Ok(()),
        Action::Correct { status, .. } if *status == problem.status => {
            Err(ReviewRefusal::SameStatus)
        }
        Action::Correct { .. } if no_reason => Err(ReviewRefusal::NoReason),
        Action::Correct { status, .. } => refused(&problem.found, *status).map_or(Ok(()), Err),
    }
}

#[cfg(test)]
#[path = "review_tests.rs"]
mod tests;
