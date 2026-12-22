//! Fix states (#404): the one place a Fix's state comes from.
//!
//! A Fix's state is computed from its evidence by [`fix_state`], never set by hand, by an agent or
//! by a request. Claimed fixed, verified fixed and could not verify are different states, and a Fix
//! that was not verified never counts as fixed ([`FixState::counts_as_fixed`]). A Unit of Work's
//! state is derived from its Fixes by [`unit_state`]: the least advanced Fix decides.
//!
//! This module is pure. It produces no evidence (the test run is #405, the re-check #406, the
//! approval #407, delivery #408 to #411) and stores nothing; callers gather the evidence and call
//! it every time they need a state. [`FixState`] derives `Serialize` but not `Deserialize`, so no
//! route can accept a state from a client or an agent:
//!
//! ```
//! use camerata_app_core::fix_state::FixState;
//! let json = serde_json::to_string(&FixState::AwaitingApproval).unwrap();
//! assert_eq!(json, r#"{"state":"awaiting_approval"}"#);
//! ```
//!
//! ```compile_fail
//! use camerata_app_core::fix_state::FixState;
//! let _: FixState = serde_json::from_str(r#"{"state":"verified_fixed"}"#).unwrap();
//! ```
//!
//! # How a state is decided
//!
//! The steps run in this order and the first that applies decides:
//!
//! 1. Scope excluded (#672): **Not requested**.
//! 2. The run: not started is **To do**, running is **Building**, stopped is **Stopped** with the
//!    run's reason. Only a run that ended in a commit goes on; that commit is the *current
//!    commit*.
//! 3. Every piece of evidence must be for the current commit. A re-check, a test run, a review, a
//!    search for new problems, an owner decision or a delivery for another commit is out of date
//!    and counts as missing (#407: "missing or out of date"). An empty commit id never matches.
//! 4. The re-check gives each finding its own state ([`FindingState`]). Any finding still
//!    reported, at its own path or at a new one, makes the Fix **Still open** (a rename is not a
//!    fix).
//! 5. Known failures: a test newly failing against the baseline, a review that sent the change
//!    back or a new problem in a changed file. Any of them makes the Fix **Claimed fixed**,
//!    naming the failures and anything still missing. The change has to go back to the builder;
//!    that is not a question of whether it could be verified.
//! 6. An approval without verification for the current commit (#407, owner ruling A3):
//!    **Approved, not verified**. It never counts as fixed, and later evidence does not turn it
//!    into verified fixed: the owner approves again.
//! 7. The owner marked the current commit could not verify (#407): **Could not verify**, naming
//!    the evidence reasons that apply and then the owner's reason.
//! 8. Evidence that came back but cannot settle the question: **Could not verify**, naming every
//!    reason (AI review incomplete, rules changed, repository not re-checked, tests could not run,
//!    no suite and not acknowledged).
//! 9. Evidence not there yet for the current commit: **Claimed fixed**, naming what is missing.
//! 10. Everything present and good: with no approval, **Awaiting approval**; with an approval for
//!     the current commit, **Verified fixed**; with an approval for an earlier commit, the
//!     approval is void and the Fix falls back to **Claimed fixed** (#407).
//! 11. A delivery of the current commit overrides steps 4 to 10: **Delivered**, or **Merged** once
//!     the client merged it, each carrying whether the delivered commit was verified fixed. A
//!     delivery is a fact this function reports, not one it allows: the guarded push (#408) is
//!     what refuses to deliver a commit without a current approval, and a Fix delivered without
//!     one reads Delivered, not verified.
//!
//! An approval of either kind for an earlier commit is reported in
//! [`FixStateReport::voided_approval`] whatever the state, and among the holds when the state is
//! Claimed fixed.
//!
//! "Everything good" means: every finding resolved by a re-check of the current commit, with the
//! AI review finished and the rule selection unchanged (either one names its reason even when
//! every finding reads resolved, because the search for new problems in the changed files ran
//! under the same conditions); the client's tests ran on the current commit with no new failure
//! against the baseline, or the repository has no suite and the owner acknowledged that (Part B
//! ruling; [`FixStateReport::no_test_suite`] carries it so later text can say the change was not
//! tested); the adversarial review passed on the current commit; the search for new problems ran
//! on the current commit and found none. A Fix with no findings never passes the re-check: there
//! is nothing to verify, and an empty list must not read as "all resolved".
//!
//! # Unit of Work order
//!
//! [`unit_state`] returns the least advanced state of a Unit of Work's Fixes, by this total order
//! from least to most advanced:
//!
//! Stopped, To do, Building, Still open, Claimed fixed with a known failure, Could not verify,
//! Claimed fixed (only missing evidence), Awaiting approval, Approved not verified, Delivered (not
//! verified), Merged (not verified), Verified fixed, Delivered (verified), Merged (verified), Not
//! requested.
//!
//! Why: a Stopped run needs the owner before anything else moves, so it decides first. Still open
//! and a known failure are known to be wrong and go back to the builder, so they sit below Could
//! not verify, which needs the owner to rerun or decide; all three sit below Claimed fixed that
//! only waits for evidence, which may still become verified on its own. Every state that does not
//! count as fixed ranks below every state that does, so a Unit of Work counts as fixed only when
//! every requested Fix in it does. Not requested ranks last so that it never decides a Unit of Work
//! that holds requested work; a Unit of Work of only excluded Fixes is Not requested. Among Fixes
//! of the same rank, the first one decides.
//!
//! A Unit of Work is built, approved and delivered as one commit on one branch, so its Fixes share
//! their run, approval and delivery; mixed delivery states inside one Unit of Work come only from
//! inconsistent input, and the order then reports the verification gap first.

use camerata_api_types::uow::{RetestEvidence, SourceFinding};
use serde::Serialize;

/// A full git commit id. Two are the same commit only when both are non-empty and equal: an
/// unknown commit never matches, so evidence with no commit counts as missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct CommitSha(String);

impl CommitSha {
    /// Wrap a commit id as recorded (a full 40 or 64 character id; a short id does not match a
    /// full one).
    #[must_use]
    pub fn new(sha: impl Into<String>) -> Self {
        Self(sha.into())
    }

    /// The commit id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether `self` and `other` name the same commit. Never true for an empty id.
    #[must_use]
    pub fn same_as(&self, other: &str) -> bool {
        !self.0.is_empty() && self.0 == other
    }
}

/// Whether the client wants this Fix done (#672).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// Included, or not decided yet (an undecided Fix is never started, so it reads To do).
    Included,
    /// The client does not want it: Not requested.
    Excluded,
}

/// Where the Fix's run stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunEvidence {
    /// Never started.
    NotStarted,
    /// A builder is working on it now (also after a Send back, until the next commit).
    Building,
    /// The run stopped before a usable commit, or was stopped; the reason is shown as given.
    Stopped { reason: String },
    /// The run ended in this commit, the latest Camerata made for the Fix.
    Committed { commit: CommitSha },
}

/// The client's tests on the Fix's change (#405).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestEvidence {
    /// Not run yet. Client tests turned off read as `CouldNotRun` with that reason.
    NotRun,
    /// The suite could not run on `commit`.
    CouldNotRun { commit: CommitSha, reason: String },
    /// The suite ran on `commit`; `newly_failing` are tests failing now that passed in the
    /// baseline (tests already failing in the baseline are not in it).
    Ran {
        commit: CommitSha,
        newly_failing: Vec<String>,
    },
    /// The repository has no test suite; `acknowledged` when the owner acknowledged that.
    NoSuite { acknowledged: bool },
}

/// The adversarial review of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewEvidence {
    /// No review has finished.
    NotRun,
    /// The review passed `commit`.
    Passed { commit: CommitSha },
    /// The review sent `commit` back to the builder.
    SentBack { commit: CommitSha },
}

/// The owner's latest approval record for the Fix's Unit of Work (#407). A revoked approval is
/// `None`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalEvidence {
    /// No approval stands.
    None,
    /// Approved on complete evidence for `commit`.
    Approved { commit: CommitSha },
    /// Approved without verification for `commit` (owner ruling A3).
    ApprovedWithoutVerification { commit: CommitSha },
    /// The owner marked `commit` could not verify, with a reason shown to the client later
    /// (#407).
    MarkedCouldNotVerify { commit: CommitSha, reason: String },
}

/// The search for new problems in the files the change touched (`FixOutcome::introduced`,
/// produced with the re-check, #406).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewProblemsEvidence {
    /// No search has run on the change.
    NotChecked,
    /// The search ran on `commit`; `introduced` are the fingerprints of new problems it found.
    Checked {
        commit: CommitSha,
        introduced: Vec<String>,
    },
}

/// The Fix's delivery (#408 to #411). A pull request closed without merging is `NotDelivered`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryEvidence {
    /// Not delivered.
    NotDelivered,
    /// `commit` was pushed and its pull request is open.
    Delivered { commit: CommitSha },
    /// The client merged the pull request that delivered `commit`.
    Merged { commit: CommitSha },
}

/// Everything known about one Fix. Every field is input; nothing here is a state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixEvidence {
    pub scope: Scope,
    pub run: RunEvidence,
    /// The latest re-check of the Fix's places (#406), if any.
    pub recheck: Option<RetestEvidence>,
    pub tests: TestEvidence,
    pub review: ReviewEvidence,
    pub new_problems: NewProblemsEvidence,
    pub approval: ApprovalEvidence,
    pub delivery: DeliveryEvidence,
}

/// What one finding of the Fix looks like in the re-check of the current commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FindingState {
    /// No re-check of the current commit yet.
    NoReCheckYet,
    /// The re-check lists it resolved and the rule selection is unchanged. The AI review need
    /// not have finished: a finding listed resolved is gone. An unfinished AI review is named on
    /// the Fix instead, which is then Could not verify, never fixed.
    Resolved,
    /// The re-check still reports it where it was.
    StillOpen,
    /// The re-check reports it at another file: still open.
    Moved { to: String },
    /// The re-check did not cover it (its repository was not re-checked, or the re-check does
    /// not mention it).
    NotReChecked,
    /// Not re-checked and the re-check's AI review did not finish. The re-check record does not
    /// say which of the two kept a finding out, so when the AI review did not finish every
    /// not-re-checked finding is named this way.
    AiReviewIncomplete,
    /// Not reported, but the rule selection changed since the inspection, so its absence may
    /// mean the rule is no longer selected.
    RulesChanged,
}

/// One finding's state inside a Fix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FindingBreakdown {
    /// `SourceFinding::key`.
    pub key: String,
    /// `SourceFinding::fingerprint`, what the re-check matches on.
    pub fingerprint: String,
    pub state: FindingState,
}

/// Why a Fix could not be verified. A Could not verify state names every reason that applies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "reason", rename_all = "snake_case")]
pub enum CouldNotVerify {
    AiReviewIncomplete,
    RulesChanged,
    RepositoryNotReChecked,
    TestsCouldNotRun {
        detail: String,
    },
    NoSuiteNotAcknowledged,
    /// The owner marked the current commit could not verify (#407), with the reason.
    MarkedByOwner {
        detail: String,
    },
}

/// What holds a Claimed fixed Fix back: evidence missing for the current commit, or a known
/// failure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "hold", rename_all = "snake_case")]
pub enum Hold {
    /// No re-check of the current commit.
    NoReCheck,
    /// The Fix lists no findings, so there is nothing a re-check could show resolved.
    NoFindings,
    /// The client's tests have not run on the current commit.
    NoTestRun,
    /// No review has passed or sent back the current commit.
    NoReview,
    /// No search for new problems has run on the current commit.
    NoNewProblemCheck,
    /// Tests failing now that passed in the baseline.
    NewlyFailingTests { tests: Vec<String> },
    /// The review sent the current commit back.
    ReviewSentBack,
    /// New problems in the changed files (fingerprints).
    NewProblems { fingerprints: Vec<String> },
    /// The approval was for an earlier commit, so it is void (#407).
    ApprovalVoid { approved_commit: CommitSha },
}

impl Hold {
    /// Whether this hold is a known failure (the change has to go back to the builder) rather
    /// than missing evidence or a void approval.
    fn is_failure(&self) -> bool {
        matches!(
            self,
            Self::NewlyFailingTests { .. } | Self::ReviewSentBack | Self::NewProblems { .. }
        )
    }
}

/// A Fix's state. Computed by [`fix_state`] only; serialized for display, never deserialized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum FixState {
    /// The client excluded it (#672).
    NotRequested,
    ToDo,
    Building,
    Stopped {
        reason: String,
    },
    /// The re-check still reports at least one of its findings, including one that only moved.
    StillOpen,
    CouldNotVerify {
        reasons: Vec<CouldNotVerify>,
    },
    /// A commit exists; the evidence does not show it good yet.
    ClaimedFixed {
        holds: Vec<Hold>,
    },
    /// Every piece of evidence is present and good; the owner has not decided.
    AwaitingApproval,
    /// The owner approved the current commit without verification (A3). Never counts as fixed.
    ApprovedNotVerified,
    VerifiedFixed,
    /// The current commit was delivered; `verified` when it was verified fixed.
    Delivered {
        verified: bool,
    },
    /// The client merged the delivered commit; `verified` when it was verified fixed.
    Merged {
        verified: bool,
    },
}

impl FixState {
    /// Whether this state counts as fixed: verified fixed, or delivered or merged after being
    /// verified fixed. Approved not verified, and anything delivered unverified, never does.
    #[must_use]
    pub fn counts_as_fixed(&self) -> bool {
        matches!(
            self,
            Self::VerifiedFixed
                | Self::Delivered { verified: true }
                | Self::Merged { verified: true }
        )
    }

    /// The place in the Unit of Work order, least advanced first (see the module docs).
    fn progress_rank(&self) -> u8 {
        match self {
            Self::Stopped { .. } => 0,
            Self::ToDo => 1,
            Self::Building => 2,
            Self::StillOpen => 3,
            Self::ClaimedFixed { holds } if holds.iter().any(Hold::is_failure) => 4,
            Self::CouldNotVerify { .. } => 5,
            Self::ClaimedFixed { .. } => 6,
            Self::AwaitingApproval => 7,
            Self::ApprovedNotVerified => 8,
            Self::Delivered { verified: false } => 9,
            Self::Merged { verified: false } => 10,
            Self::VerifiedFixed => 11,
            Self::Delivered { verified: true } => 12,
            Self::Merged { verified: true } => 13,
            Self::NotRequested => 14,
        }
    }
}

/// The result of [`fix_state`]: the Fix's state and the state of each of its findings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixStateReport {
    pub state: FixState,
    /// One entry per finding of the Fix, in the Fix's order.
    pub findings: Vec<FindingBreakdown>,
    /// The repository has no test suite and the owner acknowledged it. Set from the test
    /// evidence whatever the state; on a verified state it means the change was verified without
    /// tests, and text about it must say so.
    pub no_test_suite: bool,
    /// The commit of an approval that is void because a later commit exists (#407), whatever
    /// the state, so the approval pane can say which approval a later commit voided.
    pub voided_approval: Option<CommitSha>,
}

/// The state of a Fix whose findings are `findings`, from its `evidence`. The steps and their
/// order are in the module docs.
#[must_use]
pub fn fix_state(findings: &[SourceFinding], evidence: &FixEvidence) -> FixStateReport {
    // The re-check counts only when it read the current commit.
    let recheck = match &evidence.run {
        RunEvidence::Committed { commit } => evidence
            .recheck
            .as_ref()
            .filter(|r| commit.same_as(&r.to_sha)),
        _ => None,
    };
    let breakdown: Vec<FindingBreakdown> = findings
        .iter()
        .map(|f| FindingBreakdown {
            key: f.key.clone(),
            fingerprint: f.fingerprint.clone(),
            state: recheck.map_or(FindingState::NoReCheckYet, |r| {
                finding_state(&f.fingerprint, r)
            }),
        })
        .collect();
    let no_test_suite = matches!(evidence.tests, TestEvidence::NoSuite { acknowledged: true });
    let state = match (evidence.scope, &evidence.run) {
        (Scope::Excluded, _) => FixState::NotRequested,
        (Scope::Included, RunEvidence::NotStarted) => FixState::ToDo,
        (Scope::Included, RunEvidence::Building) => FixState::Building,
        (Scope::Included, RunEvidence::Stopped { reason }) => FixState::Stopped {
            reason: reason.clone(),
        },
        (Scope::Included, RunEvidence::Committed { commit }) => {
            committed_state(commit, recheck, &breakdown, evidence)
        }
    };
    FixStateReport {
        state,
        findings: breakdown,
        no_test_suite,
        voided_approval: match &evidence.run {
            RunEvidence::Committed { commit } => voided_approval(commit, &evidence.approval),
            _ => None,
        },
    }
}

/// One finding's state in a re-check of the current commit. Known-bad entries win over the
/// others when a record lists a fingerprint twice, and a fingerprint the record does not mention
/// is not re-checked: absence from a report proves nothing on its own.
fn finding_state(fingerprint: &str, r: &RetestEvidence) -> FindingState {
    let listed = |list: &[String]| list.iter().any(|x| x == fingerprint);
    if let Some(to) = r.moved.get(fingerprint) {
        FindingState::Moved { to: to.clone() }
    } else if listed(&r.still_open) {
        FindingState::StillOpen
    } else if listed(&r.not_rechecked) {
        if r.ai_incomplete {
            FindingState::AiReviewIncomplete
        } else {
            FindingState::NotReChecked
        }
    } else if listed(&r.resolved) {
        if r.rules_changed {
            FindingState::RulesChanged
        } else {
            FindingState::Resolved
        }
    } else {
        FindingState::NotReChecked
    }
}

/// Steps 4 to 10 of the module docs, for a run that ended in `commit`.
fn committed_state(
    commit: &CommitSha,
    recheck: Option<&RetestEvidence>,
    breakdown: &[FindingBreakdown],
    evidence: &FixEvidence,
) -> FixState {
    let before = before_delivery(commit, recheck, breakdown, evidence);
    let verified = before == FixState::VerifiedFixed;
    match &evidence.delivery {
        DeliveryEvidence::Delivered { commit: d } if commit.same_as(d.as_str()) => {
            FixState::Delivered { verified }
        }
        DeliveryEvidence::Merged { commit: d } if commit.same_as(d.as_str()) => {
            FixState::Merged { verified }
        }
        _ => before,
    }
}

/// Steps 4 to 9: the state of the current commit before any delivery.
fn before_delivery(
    commit: &CommitSha,
    recheck: Option<&RetestEvidence>,
    breakdown: &[FindingBreakdown],
    evidence: &FixEvidence,
) -> FixState {
    if breakdown.iter().any(|f| {
        matches!(
            f.state,
            FindingState::StillOpen | FindingState::Moved { .. }
        )
    }) {
        return FixState::StillOpen;
    }
    // Holds are pushed in gate order (re-check, tests, review, new problems, approval), each
    // either missing evidence or a known failure.
    let mut holds = Vec::new();
    let mut failed = false;
    let mut unverifiable = Vec::new();

    // The re-check. An unfinished AI review or a changed rule selection weighs on the whole
    // re-check, not only on the findings it kept out: the search for new problems in the changed
    // files ran under the same conditions.
    match recheck {
        None => holds.push(Hold::NoReCheck),
        Some(_) if breakdown.is_empty() => holds.push(Hold::NoFindings),
        Some(r) => {
            if r.ai_incomplete {
                unverifiable.push(CouldNotVerify::AiReviewIncomplete);
            }
            if r.rules_changed {
                unverifiable.push(CouldNotVerify::RulesChanged);
            }
            if breakdown
                .iter()
                .any(|f| f.state == FindingState::NotReChecked)
            {
                unverifiable.push(CouldNotVerify::RepositoryNotReChecked);
            }
        }
    }

    // The client's tests.
    match &evidence.tests {
        TestEvidence::Ran {
            commit: c,
            newly_failing,
        } if commit.same_as(c.as_str()) => {
            if !newly_failing.is_empty() {
                failed = true;
                holds.push(Hold::NewlyFailingTests {
                    tests: newly_failing.clone(),
                });
            }
        }
        TestEvidence::CouldNotRun { commit: c, reason } if commit.same_as(c.as_str()) => {
            unverifiable.push(CouldNotVerify::TestsCouldNotRun {
                detail: reason.clone(),
            });
        }
        TestEvidence::NoSuite { acknowledged: true } => {}
        TestEvidence::NoSuite {
            acknowledged: false,
        } => {
            unverifiable.push(CouldNotVerify::NoSuiteNotAcknowledged);
        }
        _ => holds.push(Hold::NoTestRun),
    }

    // The adversarial review.
    match &evidence.review {
        ReviewEvidence::Passed { commit: c } if commit.same_as(c.as_str()) => {}
        ReviewEvidence::SentBack { commit: c } if commit.same_as(c.as_str()) => {
            failed = true;
            holds.push(Hold::ReviewSentBack);
        }
        _ => holds.push(Hold::NoReview),
    }

    // New problems in the changed files.
    match &evidence.new_problems {
        NewProblemsEvidence::Checked {
            commit: c,
            introduced,
        } if commit.same_as(c.as_str()) => {
            if !introduced.is_empty() {
                failed = true;
                holds.push(Hold::NewProblems {
                    fingerprints: introduced.clone(),
                });
            }
        }
        _ => holds.push(Hold::NoNewProblemCheck),
    }

    // The approval: for the current commit, for an earlier one (void) or none.
    // The owner's decision: an approval or a mark for an earlier commit no longer applies; a
    // voided approval is named among the holds.
    let (approved_current, approved_unverified, marked) = match &evidence.approval {
        ApprovalEvidence::None => (false, false, None),
        ApprovalEvidence::Approved { commit: c } => (commit.same_as(c.as_str()), false, None),
        ApprovalEvidence::ApprovedWithoutVerification { commit: c } => {
            let current = commit.same_as(c.as_str());
            (current, current, None)
        }
        ApprovalEvidence::MarkedCouldNotVerify { commit: c, reason } => (
            false,
            false,
            commit.same_as(c.as_str()).then(|| reason.clone()),
        ),
    };
    if let Some(approved_commit) = voided_approval(commit, &evidence.approval) {
        holds.push(Hold::ApprovalVoid { approved_commit });
    }

    if failed {
        FixState::ClaimedFixed { holds }
    } else if approved_unverified {
        FixState::ApprovedNotVerified
    } else if let Some(detail) = marked {
        unverifiable.push(CouldNotVerify::MarkedByOwner { detail });
        FixState::CouldNotVerify {
            reasons: unverifiable,
        }
    } else if !unverifiable.is_empty() {
        FixState::CouldNotVerify {
            reasons: unverifiable,
        }
    } else if !holds.is_empty() {
        FixState::ClaimedFixed { holds }
    } else if approved_current {
        FixState::VerifiedFixed
    } else {
        FixState::AwaitingApproval
    }
}

/// The commit of an approval (of either kind) for a commit other than `commit`: void (#407).
fn voided_approval(commit: &CommitSha, approval: &ApprovalEvidence) -> Option<CommitSha> {
    match approval {
        ApprovalEvidence::Approved { commit: c }
        | ApprovalEvidence::ApprovedWithoutVerification { commit: c }
            if !commit.same_as(c.as_str()) =>
        {
            Some(c.clone())
        }
        _ => None,
    }
}

/// The state of a Unit of Work: the least advanced of its Fixes' states (see the module docs for
/// the order). Among Fixes of the same rank the first decides. `None` for a Unit of Work with no
/// Fixes.
#[must_use]
pub fn unit_state(fixes: &[FixState]) -> Option<FixState> {
    let mut least: Option<&FixState> = None;
    for s in fixes {
        if least.is_none_or(|l| s.progress_rank() < l.progress_rank()) {
            least = Some(s);
        }
    }
    least.cloned()
}

#[cfg(test)]
#[path = "fix_state_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "fix_state_sweep_tests.rs"]
mod sweep_tests;
