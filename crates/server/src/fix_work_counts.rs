//! Fix work counts (#412): one pure function computes every number about the Fix work.
//!
//! The engagement strip, the Findings view, the pull request text and the fix record read their
//! numbers from [`fix_work_counts`] and from nothing else, so they cannot disagree. The function
//! reads no file, stores nothing and calls no model: callers gather the inputs and call it every
//! time they need a number.
//!
//! # The unit
//!
//! A finding is a place with a problem in the sealed package: one of `problems.total` of the
//! sealed counts ([`ReportCounts`]), never a row. It is keyed by [`FindingKey`], the site key of
//! the row that heads the place, and named to the owner by the Row id the package prints for that
//! row ([`FindingKey::printed_id`]). The output carries that Row id for each finding
//! ([`FindingWork::row_id`]) and never the raw site key. A place beside a ruled-out row
//! (`problems.beside_ruled_out`) has no row of its own and so no Row id: a package with one is
//! refused ([`CountsError::BesideRuledOut`]); the release gate already refuses such a package.
//!
//! # Inputs
//!
//! - The sealed package's own counts object ([`ReportCounts`]). The before counts are a copy of
//!   it, never a recount.
//! - The sealed findings, each with its severity and its sealed class ([`PlaceClass`]). Their
//!   number, their classes and their severity tiers must match the sealed counts, or the function
//!   refuses: the list and the counts would describe two different packages. The caller builds
//!   the list from the package's places (`review_tree::places_of`), one entry per place, never
//!   one per row.
//! - The engagement's Fixes, each with the findings it holds and its state from
//!   [`camerata_app_core::fix_state::fix_state`]. Scope enters through that state: an excluded
//!   Fix is [`FixState::NotRequested`] (step 1 of the state function). A place may be held by more
//!   than one Fix, as the package's Fix plan allows (`FixShare`): the caller passes each Fix's
//!   real membership and this function applies the rule below.
//! - The owner's Fix-time decisions per finding (#403): accepted by the client, ruled out or
//!   "Fix it" on a finding that needs a decision, with the client person who decided when the
//!   owner recorded one. A finding has at most one decision.
//!
//! # Where each finding is counted
//!
//! Every finding is counted exactly once, in the first of these that applies:
//!
//! 1. Held by a Fix: under the Fix's state ([`WorkState`], mapping below). A finding that needs a
//!    decision counts under its Fix only when the owner's "Fix it" choice is recorded for it;
//!    without it the finding stays "not attempted: awaiting a decision", whatever Fix holds it.
//! 2. A Fix-time decision: accepted or ruled out, decided at Fix time with the client person.
//! 3. Its sealed class:
//!
//! | Sealed class     | In a Fix          | Accepted or ruled out at Fix time | Neither                       |
//! |------------------|-------------------|-----------------------------------|-------------------------------|
//! | For action       | the Fix's state   | accepted or ruled out             | error: missing                |
//! | Accepted         | the Fix's state   | accepted or ruled out (1)         | accepted, in the sealed inspection |
//! | Information only | the Fix's state   | accepted or ruled out             | not attempted: information only |
//! | Needs a decision | the Fix's state with "Fix it", else awaiting a decision | accepted or ruled out | not attempted: awaiting a decision |
//!
//! (1) A finding the sealed inspection already accepted that the owner also accepts at Fix time
//! is counted as accepted at Fix time, not in the sealed inspection: the later decision names the
//! client person. It is still counted once.
//!
//! ## A place held by more than one Fix
//!
//! A shared place is counted once, under the LEAST advanced of the Fixes that hold it, in the
//! order of [`camerata_app_core::fix_state::family_state`] (#404): Not requested never decides
//! while a requested Fix holds the place, and among Fixes of the same rank the first listed
//! decides. It counts as fixed only when EVERY Fix that holds it counts as fixed, so a place
//! shared by a Verified Fix and a Not requested Fix is counted under Verified but is not in
//! [`FixWorkCounts::findings_fixed`] ([`FindingOutcome::InFix`] says `fixed: false`). The other
//! Fixes show the place in [`FixWorkRow::held`] but not in [`FixWorkRow::findings`].
//!
//! ## Refusals
//!
//! A finding listed twice in one Fix, decided twice or held by a Fix and also accepted or ruled
//! out at Fix time would be counted twice: each is an error naming the finding and both places.
//! So the caller passes each Fix with the findings it holds NOW: a finding the owner accepted or
//! ruled out at Fix time (#403) leaves every Fix's list. A "Fix it" choice on a finding no Fix
//! holds, a "Fix it" choice on a finding the sealed inspection does not list as needing a
//! decision and a finding the sealed package does not have are errors naming the finding. A
//! finding for action in no Fix and with no decision would be counted nowhere, so it is an error
//! naming the finding: a finding for action is in the package's Fix plan, so the engagement must
//! hold it (an excluded Fix still holds it, as Not requested).
//!
//! # The state mapping
//!
//! | [`FixState`]                       | [`WorkState`]     | Note                                  |
//! |------------------------------------|-------------------|---------------------------------------|
//! | Not requested                      | Not requested     | counted on its own                    |
//! | To do                              | To do             |                                       |
//! | Stopped                            | To do             | the Family is back to "Ready to run" (#401) |
//! | Building                           | Building          |                                       |
//! | Claimed fixed, evidence missing    | Building          | a commit, evidence not good yet       |
//! | Claimed fixed, a known failure     | Still open        | tests newly failing, review sent back or new problems |
//! | Still open                         | Still open        |                                       |
//! | Could not verify                   | Could not verify  |                                       |
//! | Awaiting approval                  | Awaiting approval |                                       |
//! | Approved, not verified             | Could not verify  | never Verified (A3); also counted in `approved_not_verified` |
//! | Verified fixed                     | Verified          |                                       |
//! | Delivered (verified or not)        | Delivered         | not verified also in `delivered_not_verified` |
//! | Merged (verified or not)           | Merged            | not verified also in `merged_not_verified` |
//!
//! Only Verified, and Delivered or Merged after being verified, count as fixed
//! ([`FixState::counts_as_fixed`]); [`FixWorkCounts::findings_fixed`] counts those findings.
//! Delivered and Merged keep a separate not-verified count (`delivered_not_verified`,
//! `merged_not_verified`), and every screen that prints Delivered or Merged prints it as
//! `<n> delivered, not verified yet` (or `<n> merged, not verified yet`) (#399, #413; ruled by
//! the PO on #412). The words come from one place: [`StateCounts::not_verified_lines`], built
//! on [`DELIVERED_NOT_VERIFIED`] and [`MERGED_NOT_VERIFIED`].
//!
//! # The identity
//!
//! For findings: the nine states plus accepted, ruled out and not attempted equal the sealed
//! `problems.total`. For Fixes: the nine states equal the number of Fixes. [`FixWorkCounts::check`]
//! checks every part against the per-finding and per-Fix lists:
//!
//! - every total and sub-count (accepted, ruled out, not attempted, findings fixed);
//! - each of the nine states, over findings and over Fixes, one by one;
//! - each per-Fix row: its state, whether it counts as fixed (only Verified, Delivered or Merged
//!   can; Verified always does), its finding count, its severities and that it holds at least
//!   the findings counted under it;
//! - each finding counted under a Fix: that the Fix has a row, that the finding's state is the
//!   Fix's state and that it is marked fixed only under a Fix that counts as fixed;
//! - the severity tiers of the findings against the sealed tiers;
//! - the not-verified parts: Delivered and Merged exactly, Approved not verified no larger than
//!   Could not verify.
//!
//! These hold by construction once the input is accepted, and are checked again before the
//! counts are returned, in every build: a broken part returns an error
//! ([`CountsError::DoesNotAddUp`], [`CountsError::StateDoesNotAddUp`],
//! [`CountsError::MoreThanItsWhole`], [`CountsError::FixRowWrong`] or
//! [`CountsError::FindingWrong`]). Every refusal starts with "Counts do not add up. Export is
//! blocked." and names the finding (or the Fix or the count), and nothing is counted.
//!
//! # The strip
//!
//! The engagement strip shows seven numbers of the Fixes ([`StateCounts::strip`]): To do,
//! Building, Awaiting approval, Verified, Delivered, Merged, Not requested. Could not verify and
//! Still open are shown beside them whenever they are not zero (#399), so the strip adds up to
//! the number of Fixes. The same counts over findings are in [`FixWorkCounts::findings`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use camerata_app_core::fix_state::{family_state, FixState, Hold};
use serde::Serialize;

use crate::report_export::counts::{tier_of, SeverityCounts};
use crate::report_export::ReportCounts;
use crate::review_tree::PlaceClass;

/// The first sentence of every refusal: the strip and the export print it as given.
pub const COUNTS_DO_NOT_ADD_UP: &str = "Counts do not add up. Export is blocked.";

/// The words after the number for Delivered Fixes or findings not verified yet, as every screen
/// prints them: "2 delivered, not verified yet" (#399, #413; ruled by the PO on #412).
pub const DELIVERED_NOT_VERIFIED: &str = "delivered, not verified yet";

/// The words after the number for Merged Fixes or findings not verified yet.
pub const MERGED_NOT_VERIFIED: &str = "merged, not verified yet";

/// A finding of the sealed package: the site key of the row that heads its place. Never printed
/// or serialised in the counts: [`Self::printed_id`] names it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FindingKey(String);

impl FindingKey {
    /// Wrap the site key of the row that heads the place.
    #[must_use]
    pub fn new(site_key: impl Into<String>) -> Self {
        Self(site_key.into())
    }

    /// The site key as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The Row id the package prints for the row that heads the place.
    #[must_use]
    pub fn printed_id(&self) -> String {
        crate::report_export::site_id(&self.0)
    }
}

/// The id of a Fix of the package (`FixNode::id`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct FixId(String);

impl FixId {
    /// Wrap a Fix id.
    #[must_use]
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    /// The Fix id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One finding of the sealed package, as sealed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SealedFinding {
    pub key: FindingKey,
    /// The severity of the place (its head row); counted by [`tier_of`].
    pub severity: String,
    /// The class of the place in the sealed package.
    pub class: PlaceClass,
}

/// One Fix of the engagement: the findings it holds and its state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixWork {
    pub id: FixId,
    /// Every finding the Fix holds now. A place shared with another Fix is listed in both.
    pub findings: Vec<FindingKey>,
    /// From [`camerata_app_core::fix_state::fix_state`]; an excluded Fix is Not requested.
    pub state: FixState,
}

/// What the owner recorded for a finding at Fix time (#403).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionOutcome {
    AcceptedByClient,
    RuledOut,
    /// "Fix it" on a finding that needs a decision: it counts under the Fix that holds it.
    FixIt,
}

/// One Fix-time decision on a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixTimeDecision {
    pub finding: FindingKey,
    pub outcome: DecisionOutcome,
    /// Who decided at the client, when the owner recorded it (optional on the form).
    pub client_person: Option<String>,
}

/// Everything the counts are computed from.
#[derive(Debug, Clone, Copy)]
pub struct FixWorkInput<'a> {
    /// The sealed package's own counts object.
    pub sealed_counts: &'a ReportCounts,
    /// Every finding of the sealed package, in the package's order.
    pub sealed_findings: &'a [SealedFinding],
    /// The engagement's Fixes, in the package's order.
    pub fixes: &'a [FixWork],
    /// The owner's Fix-time decisions, at most one per finding.
    pub decisions: &'a [FixTimeDecision],
}

/// The state a Fix is counted under (the mapping is in the module docs).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkState {
    ToDo,
    Building,
    AwaitingApproval,
    Verified,
    Delivered,
    Merged,
    NotRequested,
    CouldNotVerify,
    StillOpen,
}

impl WorkState {
    /// Every state, in the strip's order and then Could not verify and Still open.
    pub const ALL: [Self; 9] = [
        Self::ToDo,
        Self::Building,
        Self::AwaitingApproval,
        Self::Verified,
        Self::Delivered,
        Self::Merged,
        Self::NotRequested,
        Self::CouldNotVerify,
        Self::StillOpen,
    ];

    /// The word the strip and the refusals print for the state.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::ToDo => "To do",
            Self::Building => "Building",
            Self::AwaitingApproval => "Awaiting approval",
            Self::Verified => "Verified",
            Self::Delivered => "Delivered",
            Self::Merged => "Merged",
            Self::NotRequested => "Not requested",
            Self::CouldNotVerify => "Could not verify",
            Self::StillOpen => "Still open",
        }
    }

    /// Whether a Fix in this state can count as fixed (Verified always does; Delivered and
    /// Merged do after verification).
    fn can_count_as_fixed(self) -> bool {
        matches!(self, Self::Verified | Self::Delivered | Self::Merged)
    }

    /// The state a Fix in `state` is counted under.
    #[must_use]
    pub fn of(state: &FixState) -> Self {
        match state {
            FixState::NotRequested => Self::NotRequested,
            FixState::ToDo | FixState::Stopped { .. } => Self::ToDo,
            FixState::ClaimedFixed { holds } if holds.iter().any(is_known_failure) => {
                Self::StillOpen
            }
            FixState::Building | FixState::ClaimedFixed { .. } => Self::Building,
            FixState::StillOpen => Self::StillOpen,
            FixState::CouldNotVerify { .. } | FixState::ApprovedNotVerified => Self::CouldNotVerify,
            FixState::AwaitingApproval => Self::AwaitingApproval,
            FixState::VerifiedFixed => Self::Verified,
            FixState::Delivered { .. } => Self::Delivered,
            FixState::Merged { .. } => Self::Merged,
        }
    }
}

/// Whether a hold is a known failure (the change goes back to the builder) rather than missing
/// evidence or a void approval: the same split #404 ranks by. Every hold is named, so a new one
/// has to be placed here.
// Twin of #404's private `Hold::is_failure` (app-core fix_state.rs); keep the two in step.
fn is_known_failure(hold: &Hold) -> bool {
    match hold {
        Hold::NewlyFailingTests { .. } | Hold::ReviewSentBack | Hold::NewProblems { .. } => true,
        Hold::NoReCheck
        | Hold::NoFindings
        | Hold::NoTestRun
        | Hold::NoReview
        | Hold::NoNewProblemCheck
        | Hold::ApprovalVoid { .. } => false,
    }
}

/// Counts per [`WorkState`], of findings or of Fixes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct StateCounts {
    pub to_do: usize,
    pub building: usize,
    pub awaiting_approval: usize,
    pub verified: usize,
    pub delivered: usize,
    pub merged: usize,
    pub not_requested: usize,
    pub could_not_verify: usize,
    pub still_open: usize,
    /// Of `could_not_verify`: approved without verification (A3).
    pub approved_not_verified: usize,
    /// Of `delivered`: delivered without being verified fixed.
    pub delivered_not_verified: usize,
    /// Of `merged`: merged without being verified fixed.
    pub merged_not_verified: usize,
}

impl StateCounts {
    /// The nine states added up (the `_not_verified` counts are already inside them).
    #[must_use]
    pub fn total(&self) -> usize {
        self.to_do
            + self.building
            + self.awaiting_approval
            + self.verified
            + self.delivered
            + self.merged
            + self.not_requested
            + self.could_not_verify
            + self.still_open
    }

    /// The count of one state.
    #[must_use]
    pub fn of(&self, state: WorkState) -> usize {
        *self.slot(state)
    }

    /// The engagement strip's seven numbers, in its order, with their words.
    #[must_use]
    pub fn strip(&self) -> [(&'static str, usize); 7] {
        [
            ("To do", self.to_do),
            ("Building", self.building),
            ("Awaiting approval", self.awaiting_approval),
            ("Verified", self.verified),
            ("Delivered", self.delivered),
            ("Merged", self.merged),
            ("Not requested", self.not_requested),
        ]
    }

    /// The not-verified lines a screen prints beside Delivered and Merged, each only when not
    /// zero: "1 delivered, not verified yet", "2 merged, not verified yet".
    #[must_use]
    pub fn not_verified_lines(&self) -> Vec<String> {
        [
            (self.delivered_not_verified, DELIVERED_NOT_VERIFIED),
            (self.merged_not_verified, MERGED_NOT_VERIFIED),
        ]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, words)| format!("{n} {words}"))
        .collect()
    }

    fn slot(&self, state: WorkState) -> &usize {
        match state {
            WorkState::ToDo => &self.to_do,
            WorkState::Building => &self.building,
            WorkState::AwaitingApproval => &self.awaiting_approval,
            WorkState::Verified => &self.verified,
            WorkState::Delivered => &self.delivered,
            WorkState::Merged => &self.merged,
            WorkState::NotRequested => &self.not_requested,
            WorkState::CouldNotVerify => &self.could_not_verify,
            WorkState::StillOpen => &self.still_open,
        }
    }

    /// Count one more under `state`, and in the matching not-verified count.
    fn add(&mut self, state: &FixState) {
        let slot = match WorkState::of(state) {
            WorkState::ToDo => &mut self.to_do,
            WorkState::Building => &mut self.building,
            WorkState::AwaitingApproval => &mut self.awaiting_approval,
            WorkState::Verified => &mut self.verified,
            WorkState::Delivered => &mut self.delivered,
            WorkState::Merged => &mut self.merged,
            WorkState::NotRequested => &mut self.not_requested,
            WorkState::CouldNotVerify => &mut self.could_not_verify,
            WorkState::StillOpen => &mut self.still_open,
        };
        *slot += 1;
        match state {
            FixState::ApprovedNotVerified => self.approved_not_verified += 1,
            FixState::Delivered { verified: false } => self.delivered_not_verified += 1,
            FixState::Merged { verified: false } => self.merged_not_verified += 1,
            _ => {}
        }
    }

    /// The findings or Fixes whose state counts as fixed: Verified, and Delivered or Merged after
    /// being verified. Call only after the not-verified parts are checked against their states.
    fn fixed(&self) -> usize {
        self.verified
            + (self.delivered - self.delivered_not_verified)
            + (self.merged - self.merged_not_verified)
    }
}

/// Accepted findings, by when they were decided.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct DecisionTally {
    pub total: usize,
    /// Decided in the sealed inspection (its accepted class).
    pub in_sealed_inspection: usize,
    /// Decided by the owner at Fix time.
    pub at_fix_time: usize,
}

/// Findings no Fix counts and nobody decided.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NotAttemptedTally {
    pub total: usize,
    /// Information only in the sealed inspection: nothing to act on.
    pub information_only: usize,
    /// Needs a decision in the sealed inspection, and none recorded yet: in the Owner queue. A
    /// Fix may hold it; it counts under the Fix only once "Fix it" is recorded.
    pub awaiting_decision: usize,
}

/// Who decided a finding was accepted or ruled out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "decided", rename_all = "snake_case")]
pub enum DecidedBy {
    /// The sealed inspection classed it accepted.
    SealedInspection,
    /// The owner recorded it at Fix time, with the client person when given.
    AtFixTime { client_person: Option<String> },
}

/// Why a finding was not attempted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotAttemptedReason {
    InformationOnly,
    AwaitingDecision,
}

/// Where one finding is counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum FindingOutcome {
    /// Counted under `fix`, the least advanced Fix that holds it. `fixed` only when every Fix
    /// that holds it counts as fixed.
    InFix {
        fix: FixId,
        state: WorkState,
        fixed: bool,
    },
    Accepted {
        decided_by: DecidedBy,
    },
    RuledOut {
        decided_by: DecidedBy,
    },
    NotAttempted {
        reason: NotAttemptedReason,
    },
}

/// One finding and where it is counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FindingWork {
    /// For joining in code only; never serialised, so no record or text prints the raw key.
    #[serde(skip)]
    pub finding: FindingKey,
    /// The Row id the package prints for the finding ([`FindingKey::printed_id`]).
    pub row_id: String,
    /// The severity tier (critical, high, medium or low).
    pub severity: &'static str,
    pub outcome: FindingOutcome,
}

/// One Fix and what it holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixWorkRow {
    pub fix: FixId,
    pub state: WorkState,
    pub counts_as_fixed: bool,
    /// The findings counted under this Fix.
    pub findings: usize,
    /// Every finding the Fix holds: also a place shared with a less advanced Fix (counted there)
    /// and a place awaiting a decision (not attempted until "Fix it" is recorded).
    pub held: usize,
    /// The severities of the findings counted under this Fix.
    pub by_severity: SeverityCounts,
}

/// Every number about the Fix work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixWorkCounts {
    /// The sealed counts, copied.
    pub before: ReportCounts,
    /// Findings by the state of the Fix they are counted under.
    pub findings: StateCounts,
    /// Fixes by state. The strip reads these.
    pub fixes: StateCounts,
    /// Findings counted as fixed: every Fix that holds them is verified, or delivered or merged
    /// after verification.
    pub findings_fixed: usize,
    pub accepted: DecisionTally,
    /// Findings the owner ruled out at Fix time (a ruled-out row is never a problem of the
    /// sealed package, so none is ruled out before). Who decided is in [`Self::per_finding`].
    pub ruled_out: usize,
    pub not_attempted: NotAttemptedTally,
    /// One entry per sealed finding, in the package's order.
    pub per_finding: Vec<FindingWork>,
    /// One entry per Fix, in the input order.
    pub per_fix: Vec<FixWorkRow>,
}

impl FixWorkCounts {
    /// Whether every part adds up ([`Self::check`]).
    #[must_use]
    pub fn adds_up(&self) -> bool {
        self.check().is_ok()
    }

    /// Every identity of the counts (module docs), or the first part that is off.
    ///
    /// # Errors
    ///
    /// - [`CountsError::DoesNotAddUp`] with the counted and the expected number when a total, a
    ///   list, a severity tier or a Delivered or Merged not-verified part disagrees.
    /// - [`CountsError::MoreThanItsWhole`] when a part is larger than its whole.
    /// - [`CountsError::StateDoesNotAddUp`] when one of the nine states, over findings or over
    ///   Fixes, disagrees with the per-finding or per-Fix list.
    /// - [`CountsError::FixRowWrong`] naming the Fix when a per-Fix row is listed twice, counts
    ///   as fixed in a state that never does, is Verified but does not count as fixed or
    ///   disagrees with the findings counted under it (their number, their severities or more
    ///   than it holds).
    /// - [`CountsError::FindingWrong`] naming the finding when a finding counted under a Fix has
    ///   no row for that Fix, a state other than its Fix's or is marked fixed under a Fix that
    ///   does not count as fixed.
    pub fn check(&self) -> Result<(), CountsError> {
        let listed = ListedTally::of(&self.per_finding);
        let sealed = self.before.problems.total;
        let in_fixes = self.findings.total();
        let fix_rows: usize = self.per_fix.iter().map(|r| r.findings).sum();
        let a = &self.accepted;
        let n = &self.not_attempted;
        let equal = [
            (
                "findings",
                in_fixes + a.total + self.ruled_out + n.total,
                sealed,
            ),
            ("findings listed one by one", self.per_finding.len(), sealed),
            ("Fixes", self.fixes.total(), self.per_fix.len()),
            ("findings in a Fix", listed.in_fix, in_fixes),
            ("findings of the Fix rows", fix_rows, in_fixes),
            ("findings fixed", listed.fixed, self.findings_fixed),
            (
                "accepted findings",
                a.in_sealed_inspection + a.at_fix_time,
                a.total,
            ),
            (
                "findings accepted in the sealed inspection",
                listed.accepted_sealed,
                a.in_sealed_inspection,
            ),
            (
                "findings accepted at Fix time",
                listed.accepted_at_fix_time,
                a.at_fix_time,
            ),
            ("findings ruled out", listed.ruled_out, self.ruled_out),
            (
                "findings not attempted",
                n.information_only + n.awaiting_decision,
                n.total,
            ),
            (
                "findings that are information only",
                listed.information_only,
                n.information_only,
            ),
            (
                "findings awaiting a decision",
                listed.awaiting_decision,
                n.awaiting_decision,
            ),
        ];
        for (what, counted, expected) in equal {
            if counted != expected {
                return Err(CountsError::DoesNotAddUp {
                    what,
                    counted,
                    expected,
                });
            }
        }
        let (f, x) = (&self.findings, &self.fixes);
        let within = [
            (
                "findings approved without verification",
                f.approved_not_verified,
                "findings that could not be verified",
                f.could_not_verify,
            ),
            (
                "findings delivered without being verified",
                f.delivered_not_verified,
                "findings delivered",
                f.delivered,
            ),
            (
                "findings merged without being verified",
                f.merged_not_verified,
                "findings merged",
                f.merged,
            ),
            (
                "Fixes approved without verification",
                x.approved_not_verified,
                "Fixes that could not be verified",
                x.could_not_verify,
            ),
            (
                "Fixes delivered without being verified",
                x.delivered_not_verified,
                "Fixes delivered",
                x.delivered,
            ),
            (
                "Fixes merged without being verified",
                x.merged_not_verified,
                "Fixes merged",
                x.merged,
            ),
        ];
        for (part, part_count, whole, whole_count) in within {
            if part_count > whole_count {
                return Err(CountsError::MoreThanItsWhole {
                    part,
                    part_count,
                    whole,
                    whole_count,
                });
            }
        }
        let fixed_states = f.fixed();
        if self.findings_fixed > fixed_states {
            return Err(CountsError::MoreThanItsWhole {
                part: "findings fixed",
                part_count: self.findings_fixed,
                whole: "findings verified, or delivered or merged after verification",
                whole_count: fixed_states,
            });
        }
        self.check_states()?;
        self.check_rows()
    }

    /// Each of the nine states over findings and over Fixes, one by one, and the severity tiers
    /// of the findings against the sealed tiers.
    fn check_states(&self) -> Result<(), CountsError> {
        for state in WorkState::ALL {
            let findings = self
                .per_finding
                .iter()
                .filter(
                    |w| matches!(&w.outcome, FindingOutcome::InFix { state: s, .. } if *s == state),
                )
                .count();
            let fixes = self.per_fix.iter().filter(|r| r.state == state).count();
            for (of, counted, expected) in [
                ("findings", findings, self.findings.of(state)),
                ("Fixes", fixes, self.fixes.of(state)),
            ] {
                if counted != expected {
                    return Err(CountsError::StateDoesNotAddUp {
                        of,
                        state,
                        counted,
                        expected,
                    });
                }
            }
        }
        let mut tiers = SeverityCounts::default();
        for w in &self.per_finding {
            tiers.add(w.severity);
        }
        let sealed = &self.before.problems.by_severity;
        for (what, counted, expected) in [
            ("critical findings", tiers.critical, sealed.critical),
            ("high findings", tiers.high, sealed.high),
            ("medium findings", tiers.medium, sealed.medium),
            ("low findings", tiers.low, sealed.low),
        ] {
            if counted != expected {
                return Err(CountsError::DoesNotAddUp {
                    what,
                    counted,
                    expected,
                });
            }
        }
        Ok(())
    }

    /// Each per-Fix row against the findings counted under it, each finding in a Fix against its
    /// Fix's row, and the Delivered and Merged not-verified parts exactly.
    fn check_rows(&self) -> Result<(), CountsError> {
        let mut rows: BTreeMap<&FixId, RowTally<'_>> = BTreeMap::new();
        for row in &self.per_fix {
            let wrong = |what| CountsError::FixRowWrong {
                fix: row.fix.clone(),
                what,
            };
            if rows.insert(&row.fix, RowTally::new(row)).is_some() {
                return Err(wrong("it is listed twice"));
            }
            if row.counts_as_fixed && !row.state.can_count_as_fixed() {
                return Err(wrong("it counts as fixed in a state that never does"));
            }
            if row.state == WorkState::Verified && !row.counts_as_fixed {
                return Err(wrong("it is Verified but does not count as fixed"));
            }
        }
        let mut findings_not_verified = (0, 0);
        for w in &self.per_finding {
            let FindingOutcome::InFix { fix, state, fixed } = &w.outcome else {
                continue;
            };
            let wrong = |what| CountsError::FindingWrong {
                finding: w.finding.clone(),
                what,
            };
            let Some(t) = rows.get_mut(fix) else {
                return Err(wrong("it is counted under a Fix with no row"));
            };
            if *state != t.row.state {
                return Err(wrong("its state is not its Fix's state"));
            }
            if *fixed && !t.row.counts_as_fixed {
                return Err(wrong(
                    "it is marked fixed under a Fix that does not count as fixed",
                ));
            }
            t.findings += 1;
            t.by_severity.add(w.severity);
            match (t.row.state, t.row.counts_as_fixed) {
                (WorkState::Delivered, false) => findings_not_verified.0 += 1,
                (WorkState::Merged, false) => findings_not_verified.1 += 1,
                _ => {}
            }
        }
        let mut fixes_not_verified = (0, 0);
        for t in rows.values() {
            let wrong = |what| CountsError::FixRowWrong {
                fix: t.row.fix.clone(),
                what,
            };
            if t.row.findings != t.findings {
                return Err(wrong(
                    "its finding count is not the findings counted under it",
                ));
            }
            if t.row.by_severity != t.by_severity {
                return Err(wrong("its severities are not those of its findings"));
            }
            if t.row.held < t.row.findings {
                return Err(wrong("it holds fewer findings than are counted under it"));
            }
            match (t.row.state, t.row.counts_as_fixed) {
                (WorkState::Delivered, false) => fixes_not_verified.0 += 1,
                (WorkState::Merged, false) => fixes_not_verified.1 += 1,
                _ => {}
            }
        }
        let (f, x) = (&self.findings, &self.fixes);
        for (what, counted, expected) in [
            (
                "findings delivered without being verified",
                findings_not_verified.0,
                f.delivered_not_verified,
            ),
            (
                "findings merged without being verified",
                findings_not_verified.1,
                f.merged_not_verified,
            ),
            (
                "Fixes delivered without being verified",
                fixes_not_verified.0,
                x.delivered_not_verified,
            ),
            (
                "Fixes merged without being verified",
                fixes_not_verified.1,
                x.merged_not_verified,
            ),
        ] {
            if counted != expected {
                return Err(CountsError::DoesNotAddUp {
                    what,
                    counted,
                    expected,
                });
            }
        }
        Ok(())
    }
}

/// One per-Fix row and what the findings counted under it add up to.
struct RowTally<'a> {
    row: &'a FixWorkRow,
    findings: usize,
    by_severity: SeverityCounts,
}

impl<'a> RowTally<'a> {
    fn new(row: &'a FixWorkRow) -> Self {
        Self {
            row,
            findings: 0,
            by_severity: SeverityCounts::default(),
        }
    }
}

/// What the per-finding list adds up to, to compare with the totals.
#[derive(Default)]
struct ListedTally {
    in_fix: usize,
    fixed: usize,
    accepted_sealed: usize,
    accepted_at_fix_time: usize,
    ruled_out: usize,
    information_only: usize,
    awaiting_decision: usize,
}

impl ListedTally {
    fn of(per_finding: &[FindingWork]) -> Self {
        let mut t = Self::default();
        for w in per_finding {
            match &w.outcome {
                FindingOutcome::InFix { fixed, .. } => {
                    t.in_fix += 1;
                    t.fixed += usize::from(*fixed);
                }
                FindingOutcome::Accepted {
                    decided_by: DecidedBy::SealedInspection,
                } => t.accepted_sealed += 1,
                FindingOutcome::Accepted {
                    decided_by: DecidedBy::AtFixTime { .. },
                } => t.accepted_at_fix_time += 1,
                FindingOutcome::RuledOut { .. } => t.ruled_out += 1,
                FindingOutcome::NotAttempted {
                    reason: NotAttemptedReason::InformationOnly,
                } => t.information_only += 1,
                FindingOutcome::NotAttempted {
                    reason: NotAttemptedReason::AwaitingDecision,
                } => t.awaiting_decision += 1,
            }
        }
        t
    }
}

/// Where a finding is already counted, to name both places when it is counted twice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holder {
    Fix(FixId),
    Decision(DecisionOutcome),
}

impl fmt::Display for Holder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Fix(id) => write!(f, "in Fix {}", id.as_str()),
            Self::Decision(DecisionOutcome::AcceptedByClient) => {
                f.write_str("accepted by the client")
            }
            Self::Decision(DecisionOutcome::RuledOut) => f.write_str("ruled out"),
            Self::Decision(DecisionOutcome::FixIt) => f.write_str("chosen to fix"),
        }
    }
}

/// Why the counts refuse. Every message starts with [`COUNTS_DO_NOT_ADD_UP`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CountsError {
    /// A finding for action in no Fix and with no decision.
    Missing { finding: FindingKey },
    /// A finding counted in two places.
    CountedTwice {
        finding: FindingKey,
        first: Holder,
        second: Holder,
    },
    /// A Fix or a decision names a finding the sealed package does not have.
    NotInSealedInspection { finding: FindingKey, held: Holder },
    /// The sealed findings list a finding twice.
    SealedTwice { finding: FindingKey },
    /// The engagement lists a Fix twice.
    FixTwice { fix: FixId },
    /// The sealed findings do not match the sealed counts.
    SealedListDisagrees {
        what: &'static str,
        listed: usize,
        sealed: usize,
    },
    /// The sealed package has places beside a ruled-out row: no Row id names them.
    BesideRuledOut { places: usize },
    /// "Fix it" was recorded for a finding no Fix holds.
    ChosenToFixInNoFix { finding: FindingKey },
    /// "Fix it" was recorded for a finding the sealed inspection does not list as needing a
    /// decision: only such a finding has the choice (#403).
    ChosenToFixWithoutDecision { finding: FindingKey },
    /// One of the nine states, over findings or over Fixes, disagrees with the lists.
    StateDoesNotAddUp {
        of: &'static str,
        state: WorkState,
        counted: usize,
        expected: usize,
    },
    /// A per-Fix row disagrees with the findings counted under it or with its state.
    FixRowWrong { fix: FixId, what: &'static str },
    /// A finding counted under a Fix disagrees with that Fix's row.
    FindingWrong {
        finding: FindingKey,
        what: &'static str,
    },
    /// A total or a list of the computed counts disagrees with what it must equal.
    DoesNotAddUp {
        what: &'static str,
        counted: usize,
        expected: usize,
    },
    /// A part of the computed counts is larger than the whole it belongs to.
    MoreThanItsWhole {
        part: &'static str,
        part_count: usize,
        whole: &'static str,
        whole_count: usize,
    },
}

impl fmt::Display for CountsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{COUNTS_DO_NOT_ADD_UP} ")?;
        match self {
            Self::Missing { finding } => write!(
                f,
                "Finding {} is in no Fix and has no decision, and the sealed inspection lists it \
                 for action.",
                finding.printed_id()
            ),
            Self::CountedTwice {
                finding,
                first,
                second,
            } => write!(
                f,
                "Finding {} is counted twice: {first} and {second}.",
                finding.printed_id()
            ),
            Self::NotInSealedInspection { finding, held } => write!(
                f,
                "Finding {}, {held}, is not in the sealed inspection.",
                finding.printed_id()
            ),
            Self::SealedTwice { finding } => write!(
                f,
                "Finding {} is listed twice in the sealed inspection.",
                finding.printed_id()
            ),
            Self::FixTwice { fix } => write!(f, "Fix {} is listed twice.", fix.as_str()),
            Self::SealedListDisagrees {
                what,
                listed,
                sealed,
            } => write!(
                f,
                "The sealed inspection counts {sealed} {what} but {listed} are listed."
            ),
            Self::BesideRuledOut { places } => write!(
                f,
                "The sealed inspection has {places} {} beside a ruled-out row, and such a place \
                 has no Row id to count it by.",
                if *places == 1 { "place" } else { "places" }
            ),
            Self::ChosenToFixInNoFix { finding } => write!(
                f,
                "Finding {} was chosen to fix but is in no Fix.",
                finding.printed_id()
            ),
            Self::ChosenToFixWithoutDecision { finding } => write!(
                f,
                "Finding {} was chosen to fix, but the sealed inspection does not list it as \
                 needing a decision.",
                finding.printed_id()
            ),
            Self::StateDoesNotAddUp {
                of,
                state,
                counted,
                expected,
            } => write!(
                f,
                "The counted {of} in {} come to {counted}, not {expected}.",
                state.label()
            ),
            Self::FixRowWrong { fix, what } => {
                write!(f, "The row of Fix {} is wrong: {what}.", fix.as_str())
            }
            Self::FindingWrong { finding, what } => {
                write!(f, "Finding {} is wrong: {what}.", finding.printed_id())
            }
            Self::DoesNotAddUp {
                what,
                counted,
                expected,
            } => write!(f, "The counted {what} come to {counted}, not {expected}."),
            Self::MoreThanItsWhole {
                part,
                part_count,
                whole,
                whole_count,
            } => write!(f, "{part_count} {part} but only {whole_count} {whole}."),
        }
    }
}

impl std::error::Error for CountsError {}

/// Every number about the Fix work, or the reason they cannot add up (see the module docs).
///
/// # Errors
///
/// A [`CountsError`] naming the finding (or the Fix or the count) when the input would count a
/// finding twice or not at all, when the sealed findings describe another package than the
/// sealed counts or when the computed counts do not add up.
pub fn fix_work_counts(input: &FixWorkInput<'_>) -> Result<FixWorkCounts, CountsError> {
    let sealed = sealed_by_key(input)?;
    let holding = holding_of(input, &sealed)?;

    let mut out = FixWorkCounts {
        before: input.sealed_counts.clone(),
        findings: StateCounts::default(),
        fixes: StateCounts::default(),
        findings_fixed: 0,
        accepted: DecisionTally::default(),
        ruled_out: 0,
        not_attempted: NotAttemptedTally::default(),
        per_finding: Vec::with_capacity(input.sealed_findings.len()),
        per_fix: Vec::with_capacity(input.fixes.len()),
    };

    for fx in input.fixes {
        out.fixes.add(&fx.state);
        out.per_fix.push(FixWorkRow {
            fix: fx.id.clone(),
            state: WorkState::of(&fx.state),
            counts_as_fixed: fx.state.counts_as_fixed(),
            findings: 0,
            held: fx.findings.len(),
            by_severity: SeverityCounts::default(),
        });
    }

    for f in input.sealed_findings {
        let holders = holding.fixes.get(&f.key);
        let awaiting =
            matches!(f.class, PlaceClass::NeedsDecision) && !holding.fix_it.contains(&f.key);
        let outcome = match holders {
            Some(holders) if !awaiting => {
                let at = least_advanced(input.fixes, holders);
                let owner = &input.fixes[at];
                let fixed = holders
                    .iter()
                    .all(|&i| input.fixes[i].state.counts_as_fixed());
                out.findings.add(&owner.state);
                out.findings_fixed += usize::from(fixed);
                out.per_fix[at].findings += 1;
                out.per_fix[at].by_severity.add(&f.severity);
                FindingOutcome::InFix {
                    fix: owner.id.clone(),
                    state: WorkState::of(&owner.state),
                    fixed,
                }
            }
            _ => match holding.settled.get(&f.key) {
                Some(d) => {
                    let decided_by = DecidedBy::AtFixTime {
                        client_person: d.decision.client_person.clone(),
                    };
                    match d.settled {
                        Settled::Accepted => {
                            out.accepted.total += 1;
                            out.accepted.at_fix_time += 1;
                            FindingOutcome::Accepted { decided_by }
                        }
                        Settled::RuledOut => {
                            out.ruled_out += 1;
                            FindingOutcome::RuledOut { decided_by }
                        }
                    }
                }
                None => match f.class {
                    PlaceClass::ForAction(_) => {
                        return Err(CountsError::Missing {
                            finding: f.key.clone(),
                        })
                    }
                    PlaceClass::AcceptedRisk => {
                        out.accepted.total += 1;
                        out.accepted.in_sealed_inspection += 1;
                        FindingOutcome::Accepted {
                            decided_by: DecidedBy::SealedInspection,
                        }
                    }
                    PlaceClass::InformationOnly => {
                        out.not_attempted.total += 1;
                        out.not_attempted.information_only += 1;
                        FindingOutcome::NotAttempted {
                            reason: NotAttemptedReason::InformationOnly,
                        }
                    }
                    PlaceClass::NeedsDecision => {
                        out.not_attempted.total += 1;
                        out.not_attempted.awaiting_decision += 1;
                        FindingOutcome::NotAttempted {
                            reason: NotAttemptedReason::AwaitingDecision,
                        }
                    }
                },
            },
        };
        out.per_finding.push(FindingWork {
            finding: f.key.clone(),
            row_id: f.key.printed_id(),
            severity: tier_of(&f.severity),
            outcome,
        });
    }

    finish(out)
}

/// The counts, once every identity is checked again: in every build, a broken one is an error.
fn finish(out: FixWorkCounts) -> Result<FixWorkCounts, CountsError> {
    out.check()?;
    Ok(out)
}

/// Of the Fixes at `holders` (indexes into `fixes`, never empty), the one a shared place is
/// counted under: the least advanced in the #404 order, the first listed among equals.
fn least_advanced(fixes: &[FixWork], holders: &[usize]) -> usize {
    let states: Vec<FixState> = holders.iter().map(|&i| fixes[i].state.clone()).collect();
    let least = family_state(&states);
    holders
        .iter()
        .zip(&states)
        .find(|(_, s)| least.as_ref() == Some(*s))
        .map_or(holders[0], |(&i, _)| i)
}

/// The sealed findings by key, once each, after checking they describe the sealed counts.
fn sealed_by_key<'a>(
    input: &FixWorkInput<'a>,
) -> Result<BTreeMap<&'a FindingKey, &'a SealedFinding>, CountsError> {
    let p = &input.sealed_counts.problems;
    if p.beside_ruled_out > 0 {
        return Err(CountsError::BesideRuledOut {
            places: p.beside_ruled_out,
        });
    }
    let mut by_key = BTreeMap::new();
    let mut listed = ProblemTally::default();
    for f in input.sealed_findings {
        if by_key.insert(&f.key, f).is_some() {
            return Err(CountsError::SealedTwice {
                finding: f.key.clone(),
            });
        }
        listed.add(f);
    }
    let s = &p.by_severity;
    let pairs = [
        ("problems", listed.total, p.total),
        ("problems for action", listed.for_action, p.for_action),
        ("accepted problems", listed.accepted, p.accepted),
        (
            "problems that are information only",
            listed.information_only,
            p.information_only,
        ),
        (
            "problems that need a decision",
            listed.needs_decision,
            p.needs_decision,
        ),
        ("critical problems", listed.by_severity.critical, s.critical),
        ("high problems", listed.by_severity.high, s.high),
        ("medium problems", listed.by_severity.medium, s.medium),
        ("low problems", listed.by_severity.low, s.low),
    ];
    for (what, listed, sealed) in pairs {
        if listed != sealed {
            return Err(CountsError::SealedListDisagrees {
                what,
                listed,
                sealed,
            });
        }
    }
    Ok(by_key)
}

/// What the sealed findings list adds up to, to compare with the sealed counts.
#[derive(Default)]
struct ProblemTally {
    total: usize,
    for_action: usize,
    accepted: usize,
    information_only: usize,
    needs_decision: usize,
    by_severity: SeverityCounts,
}

impl ProblemTally {
    fn add(&mut self, f: &SealedFinding) {
        self.total += 1;
        self.by_severity.add(&f.severity);
        match f.class {
            PlaceClass::ForAction(_) => self.for_action += 1,
            PlaceClass::AcceptedRisk => self.accepted += 1,
            PlaceClass::InformationOnly => self.information_only += 1,
            PlaceClass::NeedsDecision => self.needs_decision += 1,
        }
    }
}

/// A Fix-time decision that settles a finding outside every Fix.
#[derive(Clone, Copy)]
enum Settled {
    Accepted,
    RuledOut,
}

struct SettledBy<'a> {
    settled: Settled,
    decision: &'a FixTimeDecision,
}

/// Who holds each finding: the Fixes (indexes into the input, in its order), the findings
/// accepted or ruled out at Fix time and the findings chosen to fix.
struct Holding<'a> {
    fixes: BTreeMap<&'a FindingKey, Vec<usize>>,
    settled: BTreeMap<&'a FindingKey, SettledBy<'a>>,
    fix_it: BTreeSet<&'a FindingKey>,
}

/// Who holds each finding, after refusing a Fix listed twice, a finding listed twice in one Fix,
/// a finding decided twice, a finding in a Fix and also accepted or ruled out, "Fix it" on a
/// finding no Fix holds and a holder naming a finding the sealed package does not have.
fn holding_of<'a>(
    input: &FixWorkInput<'a>,
    sealed: &BTreeMap<&'a FindingKey, &'a SealedFinding>,
) -> Result<Holding<'a>, CountsError> {
    let not_sealed = |finding: &FindingKey, held: Holder| {
        if sealed.contains_key(finding) {
            Ok(())
        } else {
            Err(CountsError::NotInSealedInspection {
                finding: finding.clone(),
                held,
            })
        }
    };
    let mut fix_ids = BTreeSet::new();
    let mut fixes: BTreeMap<&FindingKey, Vec<usize>> = BTreeMap::new();
    for (i, fx) in input.fixes.iter().enumerate() {
        if !fix_ids.insert(&fx.id) {
            return Err(CountsError::FixTwice { fix: fx.id.clone() });
        }
        for k in &fx.findings {
            not_sealed(k, Holder::Fix(fx.id.clone()))?;
            let holders = fixes.entry(k).or_default();
            if holders.last() == Some(&i) {
                return Err(CountsError::CountedTwice {
                    finding: k.clone(),
                    first: Holder::Fix(fx.id.clone()),
                    second: Holder::Fix(fx.id.clone()),
                });
            }
            holders.push(i);
        }
    }
    let mut decided: BTreeMap<&FindingKey, DecisionOutcome> = BTreeMap::new();
    let mut settled = BTreeMap::new();
    let mut fix_it = BTreeSet::new();
    for d in input.decisions {
        let k = &d.finding;
        let this = Holder::Decision(d.outcome);
        not_sealed(k, this.clone())?;
        if let Some(first) = decided.insert(k, d.outcome) {
            return Err(CountsError::CountedTwice {
                finding: k.clone(),
                first: Holder::Decision(first),
                second: this,
            });
        }
        let in_fix = fixes.get(k).map(|h| &input.fixes[h[0]].id);
        let decision = match (d.outcome, in_fix) {
            (DecisionOutcome::FixIt, Some(_)) => {
                if !sealed
                    .get(k)
                    .is_some_and(|f| matches!(f.class, PlaceClass::NeedsDecision))
                {
                    return Err(CountsError::ChosenToFixWithoutDecision { finding: k.clone() });
                }
                fix_it.insert(k);
                continue;
            }
            (DecisionOutcome::FixIt, None) => {
                return Err(CountsError::ChosenToFixInNoFix { finding: k.clone() })
            }
            (_, Some(fix)) => {
                return Err(CountsError::CountedTwice {
                    finding: k.clone(),
                    first: Holder::Fix(fix.clone()),
                    second: this,
                })
            }
            (DecisionOutcome::AcceptedByClient, None) => Settled::Accepted,
            (DecisionOutcome::RuledOut, None) => Settled::RuledOut,
        };
        settled.insert(
            k,
            SettledBy {
                settled: decision,
                decision: d,
            },
        );
    }
    Ok(Holding {
        fixes,
        settled,
        fix_it,
    })
}

#[cfg(test)]
#[path = "fix_work_counts_tests.rs"]
mod tests;
