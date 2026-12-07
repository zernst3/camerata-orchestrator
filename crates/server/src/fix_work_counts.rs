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
//! row ([`FindingKey::printed_id`]). The places beside a ruled-out row (`beside_ruled_out`) are
//! findings too, so the caller lists every place of `problems.total`.
//!
//! # Inputs
//!
//! - The sealed package's own counts object ([`ReportCounts`]). The before counts are a copy of
//!   it, never a recount.
//! - The sealed findings, each with its severity and its sealed class ([`PlaceClass`]). Their
//!   number, their classes and their severity tiers must match the sealed counts, or the function
//!   refuses: the list and the counts would describe two different packages.
//! - The engagement's Fixes, each with the findings it holds and its state from
//!   [`camerata_app_core::fix_state::fix_state`]. Scope enters through that state: an excluded
//!   Fix is [`FixState::NotRequested`] (step 1 of the state function).
//! - The owner's Fix-time decisions per finding (#403): accepted by the client or ruled out, with
//!   the client person who decided when the owner recorded one.
//!
//! # Where each finding is counted
//!
//! Every finding is counted exactly once, in the first of these that applies:
//!
//! 1. Held by a Fix: under the Fix's state ([`WorkState`], mapping below).
//! 2. A Fix-time decision: accepted or ruled out, decided at Fix time with the client person.
//! 3. Its sealed class:
//!
//! | Sealed class        | In a Fix          | Fix-time decision  | Neither                                  |
//! |---------------------|-------------------|--------------------|------------------------------------------|
//! | For action          | the Fix's state   | accepted/ruled out | error: missing                           |
//! | Accepted            | the Fix's state   | accepted/ruled out | accepted, decided in the sealed inspection |
//! | Information only    | the Fix's state   | accepted/ruled out | not attempted: information only          |
//! | Needs a decision    | the Fix's state   | accepted/ruled out | not attempted: awaiting a decision       |
//!
//! A finding held by a Fix and also decided would be counted twice, and so would one held by two
//! Fixes or listed twice in one Fix: each is an error naming the finding. So is a finding the
//! sealed package does
//! not have. A finding for action in no Fix and with no decision would be counted nowhere, so it
//! is an error naming the finding. A finding for action is in the package's Fix plan, so the
//! engagement must hold it (an excluded Fix still holds it, as Not requested).
//!
//! So the caller passes each Fix with the findings it holds NOW: a finding the owner accepted or
//! ruled out at Fix time (#403) leaves its Fix's list, and a finding the owner chose to fix joins
//! one. Passing the package's own Fix membership with a Fix-time decision on one of its findings
//! is refused as counted twice, never resolved silently in favour of either.
//!
//! # The state mapping
//!
//! | [`FixState`]                     | [`WorkState`]     | Note                                  |
//! |----------------------------------|-------------------|---------------------------------------|
//! | Not requested                    | Not requested     | counted on its own                    |
//! | To do                            | To do             |                                       |
//! | Stopped                          | To do             | the Family is back to "Ready to run" (#401) |
//! | Building                         | Building          |                                       |
//! | Claimed fixed                    | Building          | a commit, evidence not good yet       |
//! | Still open                       | Still open        |                                       |
//! | Could not verify                 | Could not verify  |                                       |
//! | Awaiting approval                | Awaiting approval |                                       |
//! | Approved, not verified           | Could not verify  | never Verified (A3); also counted in `approved_not_verified` |
//! | Verified fixed                   | Verified          |                                       |
//! | Delivered (verified or not)      | Delivered         | not verified also in `delivered_not_verified` |
//! | Merged (verified or not)         | Merged            | not verified also in `merged_not_verified` |
//!
//! Only Verified, and Delivered or Merged after being verified, count as fixed
//! ([`FixState::counts_as_fixed`]); [`FixWorkCounts::findings_fixed`] counts those findings.
//!
//! # The identity
//!
//! For findings: the nine states plus accepted, ruled out and not attempted equal the sealed
//! `problems.total` ([`FixWorkCounts::adds_up`]). For Fixes: the nine states equal the number of
//! Fixes. Both hold by construction once the input is accepted, and are asserted in debug builds.
//! When the input would break them, the function returns a [`CountsError`] whose text starts with
//! "Counts do not add up. Export is blocked." and names the finding, and nothing is counted.
//!
//! # The strip
//!
//! The engagement strip shows seven numbers of the Fixes ([`StateCounts::strip`]): To do,
//! Building, Awaiting approval, Verified, Delivered, Merged, Not requested. The same counts over
//! findings are in [`FixWorkCounts::findings`].

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use camerata_app_core::fix_state::FixState;
use serde::Serialize;

use crate::report_export::counts::{tier_of, SeverityCounts};
use crate::report_export::ReportCounts;
use crate::review_tree::PlaceClass;

/// The first sentence of every refusal: the strip and the export print it as given.
pub const COUNTS_DO_NOT_ADD_UP: &str = "Counts do not add up. Export is blocked.";

/// A finding of the sealed package: the site key of the row that heads its place.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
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
    /// The state a Fix in `state` is counted under.
    #[must_use]
    pub fn of(state: &FixState) -> Self {
        match state {
            FixState::NotRequested => Self::NotRequested,
            FixState::ToDo | FixState::Stopped { .. } => Self::ToDo,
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

    /// Count `n` more under `state`, and in the matching not-verified count.
    fn add(&mut self, state: &FixState, n: usize) {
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
        *slot += n;
        match state {
            FixState::ApprovedNotVerified => self.approved_not_verified += n,
            FixState::Delivered { verified: false } => self.delivered_not_verified += n,
            FixState::Merged { verified: false } => self.merged_not_verified += n,
            _ => {}
        }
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

/// Findings no Fix holds and nobody decided.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct NotAttemptedTally {
    pub total: usize,
    /// Information only in the sealed inspection: nothing to act on.
    pub information_only: usize,
    /// Needs a decision in the sealed inspection, and none recorded yet: in the Owner queue.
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
    InFix { fix: FixId, state: WorkState },
    Accepted { decided_by: DecidedBy },
    RuledOut { decided_by: DecidedBy },
    NotAttempted { reason: NotAttemptedReason },
}

/// One finding and where it is counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FindingWork {
    pub finding: FindingKey,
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
    pub findings: usize,
    pub by_severity: SeverityCounts,
}

/// Every number about the Fix work.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FixWorkCounts {
    /// The sealed counts, copied.
    pub before: ReportCounts,
    /// Findings by the state of the Fix that holds them.
    pub findings: StateCounts,
    /// Fixes by state. The strip reads these.
    pub fixes: StateCounts,
    /// Findings whose Fix counts as fixed (verified, or delivered or merged after verification).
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
    /// Whether the findings add up to the sealed total and the Fixes to their number.
    #[must_use]
    pub fn adds_up(&self) -> bool {
        self.findings.total() + self.accepted.total + self.ruled_out + self.not_attempted.total
            == self.before.problems.total
            && self.fixes.total() == self.per_fix.len()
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
        }
    }
}

impl std::error::Error for CountsError {}

/// Every number about the Fix work, or the reason they cannot add up (see the module docs).
///
/// # Errors
///
/// A [`CountsError`] naming the finding (or the Fix or the count) when the input would count a
/// finding twice or not at all, or when the sealed findings describe another package than the
/// sealed counts.
pub fn fix_work_counts(input: &FixWorkInput<'_>) -> Result<FixWorkCounts, CountsError> {
    let sealed = sealed_by_key(input)?;
    let holders = holders_of(input, &sealed)?;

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
        let mut by_severity = SeverityCounts::default();
        for k in &fx.findings {
            by_severity.add(&sealed[k].severity);
        }
        out.fixes.add(&fx.state, 1);
        out.findings.add(&fx.state, fx.findings.len());
        if fx.state.counts_as_fixed() {
            out.findings_fixed += fx.findings.len();
        }
        out.per_fix.push(FixWorkRow {
            fix: fx.id.clone(),
            state: WorkState::of(&fx.state),
            counts_as_fixed: fx.state.counts_as_fixed(),
            findings: fx.findings.len(),
            by_severity,
        });
    }

    for f in input.sealed_findings {
        let outcome = match holders.get(&f.key) {
            Some(Held::Fix(fx)) => FindingOutcome::InFix {
                fix: fx.id.clone(),
                state: WorkState::of(&fx.state),
            },
            Some(Held::Decision(d)) => {
                let decided_by = DecidedBy::AtFixTime {
                    client_person: d.client_person.clone(),
                };
                match d.outcome {
                    DecisionOutcome::AcceptedByClient => {
                        out.accepted.total += 1;
                        out.accepted.at_fix_time += 1;
                        FindingOutcome::Accepted { decided_by }
                    }
                    DecisionOutcome::RuledOut => {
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
        };
        out.per_finding.push(FindingWork {
            finding: f.key.clone(),
            severity: tier_of(&f.severity),
            outcome,
        });
    }

    debug_assert!(out.adds_up(), "fix work counts do not add up: {out:?}");
    Ok(out)
}

/// The sealed findings by key, once each, after checking they describe the sealed counts.
fn sealed_by_key<'a>(
    input: &FixWorkInput<'a>,
) -> Result<BTreeMap<&'a FindingKey, &'a SealedFinding>, CountsError> {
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
    let p = &input.sealed_counts.problems;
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

/// What holds a finding: a Fix or a Fix-time decision.
enum Held<'a> {
    Fix(&'a FixWork),
    Decision(&'a FixTimeDecision),
}

impl Held<'_> {
    fn holder(&self) -> Holder {
        match self {
            Self::Fix(fx) => Holder::Fix(fx.id.clone()),
            Self::Decision(d) => Holder::Decision(d.outcome),
        }
    }
}

/// Each finding's one holder, Fixes first, then decisions. A finding held twice, a holder naming
/// a finding the sealed package does not have and a Fix listed twice are all refused.
fn holders_of<'a>(
    input: &FixWorkInput<'a>,
    sealed: &BTreeMap<&'a FindingKey, &'a SealedFinding>,
) -> Result<BTreeMap<&'a FindingKey, Held<'a>>, CountsError> {
    let mut fix_ids = BTreeSet::new();
    let mut holders: BTreeMap<&FindingKey, Held<'a>> = BTreeMap::new();
    let mut hold = |finding: &'a FindingKey, by: Held<'a>| {
        if !sealed.contains_key(finding) {
            return Err(CountsError::NotInSealedInspection {
                finding: finding.clone(),
                held: by.holder(),
            });
        }
        if let Some(first) = holders.get(finding) {
            return Err(CountsError::CountedTwice {
                finding: finding.clone(),
                first: first.holder(),
                second: by.holder(),
            });
        }
        holders.insert(finding, by);
        Ok(())
    };
    for fx in input.fixes {
        if !fix_ids.insert(&fx.id) {
            return Err(CountsError::FixTwice { fix: fx.id.clone() });
        }
        for k in &fx.findings {
            hold(k, Held::Fix(fx))?;
        }
    }
    for d in input.decisions {
        hold(&d.finding, Held::Decision(d))?;
    }
    Ok(holders)
}

#[cfg(test)]
#[path = "fix_work_counts_tests.rs"]
mod tests;
