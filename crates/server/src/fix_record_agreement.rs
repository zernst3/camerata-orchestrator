//! The fix record in the verification package (#793, part): the fix record line of each finding
//! and the check that holds a critical or high status that disagrees with it.
//!
//! Owner ruling A9 (2026-11-27): for the MVP the fix record is folded into the verification
//! package, not a separate deliverable. [`FixRecord::line`] is the one source of a finding's
//! fix record line: the Verification view's **Fix record** column (#447), the verification
//! workbook's Fix record sheet and the owner's **Export fix record** (#413) all print it, so
//! they cannot disagree.
//!
//! # The line
//!
//! Read from the finding's outcome in the hand-over ([`FindingWork`], from
//! [`crate::fix_work_counts`]) and the Unit of Work that holds its Fix:
//!
//! | Outcome | Line |
//! |---|---|
//! | In a merged Fix, verified fixed | Fixed in Fix 3, Unit of Work U-2, merged at `<commit>` |
//! | In a merged Fix, not verified | Fix 3 in Unit of Work U-2, merged at `<commit>`, not verified |
//! | In a delivered Fix, verified fixed | Fixed in Fix 3, Unit of Work U-2, delivered at `<commit>`, not merged |
//! | In a delivered Fix, not verified | Fix 3 in Unit of Work U-2, delivered at `<commit>`, not verified, not merged |
//! | In a verified Fix never delivered | Fixed in Fix 3, Unit of Work U-2, not delivered |
//! | In a Fix not requested | Not requested |
//! | In a Fix in any other state, in a Unit of Work not delivered | Fix 3 in Unit of Work U-2: `<state>` (Still open, Could not verify and so on) |
//! | Accepted at Fix time | Accepted by the client |
//! | Accepted in the sealed inspection | Accepted in the original inspection |
//! | Ruled out at Fix time | Ruled out by the client |
//! | Ruled out in the sealed inspection | Ruled out in the original inspection |
//! | Not attempted | Not attempted: information only, or Not attempted: awaiting a decision |
//!
//! The word "fixed" appears only on a finding that counts as fixed (#404, #413). `<commit>` is the
//! Unit of Work's delivered commit, shortened to seven characters. A line that cannot be written
//! (the Fix is not in the hand-over, or the outcome and the Unit of Work's delivery disagree) is a
//! [`RecordError`]: the record is refused, never guessed. A Unit of Work is as far as its least
//! advanced Fix, so a delivered or merged Unit of Work holding a Fix below Verified (To do,
//! Building, Awaiting approval, Could not verify or Still open) is such a disagreement.
//!
//! # The agreement check
//!
//! The verification re-inspects only merged work (#792), so the fix record makes a claim about
//! the merged code ([`RecordClaim`]) and the confirmed status of each original critical and
//! high problem ([`ReinspectionStatus`]) either agrees with it or not:
//!
//! | Fix record \ status | Fixed | Still open | Not re-inspected |
//! |---|---|---|---|
//! | Fixed and merged | agrees | held | held |
//! | Merged, not verified | agrees | agrees | held |
//! | Not in the merged code | held | agrees | agrees |
//!
//! "Merged, not verified" is a fix the re-inspection is the first to check, so either status
//! agrees with it; merged code that was not re-inspected leaves the record's claim unchecked,
//! so it is held. "Not in the merged code" covers every other outcome (delivered but not
//! merged, never delivered, not requested, still open, accepted, ruled out, not attempted): a
//! Fixed status there means the code changed by another route, and the owner decides.
//!
//! A held row carries one sentence naming both values ([`held_sentence`]) and holds the
//! verification's export ([`AgreementReport::export_refusal`]) until the owner settles it. A
//! [`Settlement`] names the row and the exact two values it settled; when either changes the
//! settlement no longer applies and the row is held again.
//!
//! When more than one Fix holds the finding ([`HandOver::shared`]), the sentence names each
//! of them with how far it got, in the hand-over's Fix order, in place of the one line:
//! `The fix record says "Fix 3: Merged; Fix 5: Delivered" but the re-inspection says
//! "Fixed".` (product owner ruling on #793). The row's Fix record line stays the line of the
//! Fix it is counted under, and a settlement names that line. A shared entry that does not
//! hold together with the finding (fewer than two Fixes, one named twice, the finding listed
//! twice or held by no Fix, the counted Fix missing at its state, a Fix not named or a state
//! that contradicts its Unit of Work) is a [`RecordError`] and refuses the check. One Fix reads as
//! before.
//!
//! # Not built here
//!
//! The Verification view and its confirmations (#447), the verification package and its
//! workbook (#394, #445) and the fix record export (#413) are other stories. They read their
//! lines and their held rows from here.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::fix_verification_start::{short_commit, UnitDelivery, HandOver, SharedFinding};
use crate::fix_work_counts::{
    DecidedBy, FindingOutcome, FindingWork, FixId, NotAttemptedReason, WorkState,
};

/// What the fix record claims about the merged code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordClaim {
    FixedAndMerged,
    MergedNotVerified,
    NotInMergedCode,
}

impl RecordClaim {
    /// The claim of a finding's outcome.
    #[must_use]
    pub fn of(outcome: &FindingOutcome) -> Self {
        match outcome {
            FindingOutcome::InFix {
                state: WorkState::Merged,
                fixed: true,
                ..
            } => Self::FixedAndMerged,
            FindingOutcome::InFix {
                state: WorkState::Merged,
                fixed: false,
                ..
            } => Self::MergedNotVerified,
            FindingOutcome::InFix { .. }
            | FindingOutcome::Accepted { .. }
            | FindingOutcome::RuledOut { .. }
            | FindingOutcome::NotAttempted { .. } => Self::NotInMergedCode,
        }
    }
}

/// The confirmed status of an original critical or high problem in the verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ReinspectionStatus {
    Fixed,
    StillOpen,
    NotReinspected,
}

impl ReinspectionStatus {
    /// The word the Verification view prints.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Fixed => "Fixed",
            Self::StillOpen => "Still open",
            Self::NotReinspected => "Not re-inspected",
        }
    }
}

/// Whether a status agrees with a fix record claim (the table in the module docs).
#[must_use]
pub fn agrees(claim: RecordClaim, status: ReinspectionStatus) -> bool {
    use ReinspectionStatus::{Fixed, NotReinspected};
    match claim {
        RecordClaim::FixedAndMerged => status == Fixed,
        RecordClaim::MergedNotVerified => status != NotReinspected,
        RecordClaim::NotInMergedCode => status != Fixed,
    }
}

/// The held line: one sentence naming both values.
#[must_use]
pub fn held_sentence(record_line: &str, status: ReinspectionStatus) -> String {
    format!(
        "The fix record says \"{record_line}\" but the re-inspection says \"{}\".",
        status.label()
    )
}

/// Why a fix record line cannot be written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum RecordError {
    /// `fix` is the Fix id the finding names (the hand-over gives it no printed name).
    FixNotNamed { fix: String },
    /// The outcome's state and the holding Unit of Work's delivery contradict each other. `unit` is
    /// empty for a Fix that was not requested; `unit_is` is the Unit of Work's delivery in words.
    DeliveryDisagrees {
        fix: String,
        unit: String,
        reads: &'static str,
        unit_is: &'static str,
    },
    /// A fixed mark on a state that never counts as fixed, or none on Verified.
    FixedMarkDisagrees { fix: String, marked_fixed: bool },
    /// The Fixes the hand-over lists for a shared finding do not hold together with the
    /// finding's outcome; `reason` finishes the sentence.
    HoldersDisagree {
        row_id: String,
        reason: &'static str,
    },
}

const CANNOT_WRITE: &str = "The fix record cannot be written:";
const NOT_IN_A_FIX: &str = "belong to no finding a Fix holds";

impl RecordError {
    /// The one sentence the refusal shows.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::FixNotNamed { fix } => {
                format!("{CANNOT_WRITE} the hand-over does not name Fix {fix}.")
            }
            Self::DeliveryDisagrees {
                fix, unit, reads, ..
            } if unit.is_empty() => {
                format!("{CANNOT_WRITE} {fix} reads {reads} but it was not requested.")
            }
            Self::DeliveryDisagrees {
                fix,
                unit,
                reads: "Not requested",
                ..
            } => format!("{CANNOT_WRITE} {fix} reads Not requested but Unit of Work {unit} holds it."),
            Self::DeliveryDisagrees {
                fix,
                unit,
                reads,
                unit_is,
            } => format!("{CANNOT_WRITE} {fix} reads {reads} but Unit of Work {unit} is {unit_is}."),
            Self::FixedMarkDisagrees {
                fix,
                marked_fixed: true,
            } => format!(
                "{CANNOT_WRITE} {fix} is marked fixed in a state that does not count as fixed."
            ),
            Self::FixedMarkDisagrees {
                fix,
                marked_fixed: false,
            } => format!("{CANNOT_WRITE} {fix} reads Verified but is not marked fixed."),
            Self::HoldersDisagree { row_id, reason } => {
                format!("{CANNOT_WRITE} the Fixes listed for finding {row_id} {reason}.")
            }
        }
    }
}

/// One Fix of the hand-over: its printed name and the Unit of Work that holds it (`None`: not
/// requested).
#[derive(Debug, Clone, Copy)]
struct FixEntry<'a> {
    label: &'a str,
    /// The Fix's place in the hand-over (its Units of Work in order, then the Fixes not requested):
    /// the Fix order a sentence naming several Fixes follows.
    order: usize,
    unit: Option<(&'a str, &'a UnitDelivery)>,
}

/// The fix record of one hand-over: every Fix with its printed name and its Unit of Work.
#[derive(Debug, Clone)]
pub struct FixRecord<'a> {
    fixes: HashMap<&'a FixId, FixEntry<'a>>,
}

fn delivery_words(delivery: &UnitDelivery) -> &'static str {
    match delivery {
        UnitDelivery::NotDelivered => "not delivered",
        UnitDelivery::Delivered { .. } => "delivered, not merged",
        UnitDelivery::Merged { .. } => "merged",
    }
}

impl<'a> FixRecord<'a> {
    /// Index the hand-over's Fixes once. A Fix listed twice is refused by the start reader
    /// ([`crate::fix_verification_start::read_hand_over`]); here the first listing wins.
    #[must_use]
    pub fn new(hand_over: &'a HandOver) -> Self {
        let mut fixes = HashMap::new();
        let mut order = 0..;
        for unit in hand_over.repositories.iter().flat_map(|r| &r.units) {
            for fix in &unit.fixes {
                fixes.entry(&fix.id).or_insert(FixEntry {
                    label: &fix.label,
                    order: order.next().unwrap_or(usize::MAX),
                    unit: Some((unit.id.as_str(), &unit.delivery)),
                });
            }
        }
        for fix in &hand_over.not_requested {
            fixes.entry(&fix.id).or_insert(FixEntry {
                label: &fix.label,
                order: order.next().unwrap_or(usize::MAX),
                unit: None,
            });
        }
        Self { fixes }
    }

    /// The fix record line of one finding (the table in the module docs).
    pub fn line(&self, work: &FindingWork) -> Result<String, RecordError> {
        match &work.outcome {
            FindingOutcome::InFix { fix, state, fixed } => self.fix_line(fix, *state, *fixed),
            FindingOutcome::Accepted { decided_by } => Ok(match decided_by {
                DecidedBy::AtFixTime { .. } => "Accepted by the client",
                DecidedBy::SealedInspection => "Accepted in the original inspection",
            }
            .to_string()),
            FindingOutcome::RuledOut { decided_by } => Ok(match decided_by {
                DecidedBy::AtFixTime { .. } => "Ruled out by the client",
                DecidedBy::SealedInspection => "Ruled out in the original inspection",
            }
            .to_string()),
            FindingOutcome::NotAttempted { reason } => Ok(match reason {
                NotAttemptedReason::InformationOnly => "Not attempted: information only",
                NotAttemptedReason::AwaitingDecision => "Not attempted: awaiting a decision",
            }
            .to_string()),
        }
    }

    /// What the held sentence quotes for a finding several Fixes hold: each Fix with how far it
    /// got, in Fix order ("Fix 3: Merged; Fix 5: Delivered"). The finding is `work`, and
    /// `shared` is its hand-over entry; both are checked to hold together first.
    fn shared_text(
        &self,
        work: &FindingWork,
        shared: &SharedFinding,
    ) -> Result<String, RecordError> {
        let disagree = |reason| RecordError::HoldersDisagree {
            row_id: shared.row_id.clone(),
            reason,
        };
        let FindingOutcome::InFix { fix, state, .. } = &work.outcome else {
            return Err(disagree(NOT_IN_A_FIX));
        };
        if shared.held_by.len() < 2 {
            return Err(disagree("name fewer than two Fixes"));
        }
        let mut seen = HashSet::with_capacity(shared.held_by.len());
        if !shared.held_by.iter().all(|h| seen.insert(&h.fix)) {
            return Err(disagree("name a Fix twice"));
        }
        if !shared
            .held_by
            .iter()
            .any(|h| h.fix == *fix && h.state == *state)
        {
            return Err(disagree(
                "do not include the Fix it is counted under at its state",
            ));
        }
        let mut named = Vec::with_capacity(shared.held_by.len());
        for h in &shared.held_by {
            // Each holder's state must fit its Unit of Work, as a line of its own would.
            self.fix_line(&h.fix, h.state, h.state == WorkState::Verified)?;
            let entry = self.fixes[&h.fix];
            named.push((entry.order, format!("{}: {}", entry.label, h.state.label())));
        }
        named.sort_by_key(|(order, _)| *order);
        Ok(named
            .into_iter()
            .map(|(_, text)| text)
            .collect::<Vec<_>>()
            .join("; "))
    }

    fn fix_line(&self, fix: &FixId, state: WorkState, fixed: bool) -> Result<String, RecordError> {
        let entry = self
            .fixes
            .get(fix)
            .ok_or_else(|| RecordError::FixNotNamed {
                fix: fix.as_str().to_string(),
            })?;
        let label = entry.label;
        let counts = matches!(
            state,
            WorkState::Verified | WorkState::Delivered | WorkState::Merged
        );
        if (fixed && !counts) || (state == WorkState::Verified && !fixed) {
            return Err(RecordError::FixedMarkDisagrees {
                fix: label.to_string(),
                marked_fixed: fixed,
            });
        }
        let disagrees = |unit: &str, unit_is: &'static str| RecordError::DeliveryDisagrees {
            fix: label.to_string(),
            unit: unit.to_string(),
            reads: state.label(),
            unit_is,
        };
        let Some((unit, delivery)) = entry.unit else {
            return if state == WorkState::NotRequested {
                Ok("Not requested".to_string())
            } else {
                Err(disagrees("", ""))
            };
        };
        let is = delivery_words(delivery);
        match (state, delivery) {
            (WorkState::NotRequested, _) => Err(disagrees(unit, is)),
            (WorkState::Merged, UnitDelivery::Merged { commit }) => {
                let at = short_commit(commit);
                Ok(if fixed {
                    format!("Fixed in {label}, Unit of Work {unit}, merged at {at}")
                } else {
                    format!("{label} in Unit of Work {unit}, merged at {at}, not verified")
                })
            }
            (WorkState::Delivered, UnitDelivery::Delivered { commit }) => {
                let at = short_commit(commit);
                Ok(if fixed {
                    format!("Fixed in {label}, Unit of Work {unit}, delivered at {at}, not merged")
                } else {
                    format!(
                        "{label} in Unit of Work {unit}, delivered at {at}, not verified, not merged"
                    )
                })
            }
            (WorkState::Verified, UnitDelivery::NotDelivered) => {
                Ok(format!("Fixed in {label}, Unit of Work {unit}, not delivered"))
            }
            (WorkState::Merged | WorkState::Delivered | WorkState::Verified, _) => {
                Err(disagrees(unit, is))
            }
            // A Unit of Work is as far as its least advanced Fix: a Fix below Verified is only ever
            // in a Unit of Work that is not delivered.
            (other, UnitDelivery::NotDelivered) => {
                Ok(format!("{label} in Unit of Work {unit}: {}", other.label()))
            }
            (_, UnitDelivery::Delivered { .. } | UnitDelivery::Merged { .. }) => {
                Err(disagrees(unit, is))
            }
        }
    }
}

/// One row of the Verification view: an original critical or high problem and its confirmed
/// status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationRow {
    pub row_id: String,
    pub status: ReinspectionStatus,
}

/// The owner settled a disagreement: this row, with exactly these two values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settlement {
    pub row_id: String,
    pub record_line: String,
    pub status: ReinspectionStatus,
}

/// One row of the agreement check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RowAgreement {
    pub row_id: String,
    pub severity: &'static str,
    /// The Fix record column.
    pub record_line: String,
    pub status: ReinspectionStatus,
    /// The held line, `None` when the two agree or the owner settled them.
    pub held: Option<String>,
    /// The owner settled a disagreement on this row.
    pub settled: bool,
}

/// Why the agreement check cannot run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "error", rename_all = "snake_case")]
pub enum AgreementError {
    Record(RecordError),
    NoStatus { row_id: String },
    StatusTwice { row_id: String },
    NotAnOriginalProblem { row_id: String },
}

impl AgreementError {
    /// The one sentence the refusal shows.
    #[must_use]
    pub fn sentence(&self) -> String {
        match self {
            Self::Record(e) => e.sentence(),
            Self::NoStatus { row_id } => {
                format!("Not checked: the verification has no status for {row_id}.")
            }
            Self::StatusTwice { row_id } => {
                format!("Not checked: the verification lists {row_id} twice.")
            }
            Self::NotAnOriginalProblem { row_id } => {
                format!("Not checked: {row_id} is not an original critical or high problem.")
            }
        }
    }
}

/// The agreement check over every original critical and high problem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AgreementReport {
    /// One row per original critical and high problem, in the hand-over's order.
    pub rows: Vec<RowAgreement>,
}

/// The gate panel's button that filters the view to the held rows.
pub const SHOW_THEM: &str = "Show them";

impl AgreementReport {
    /// The held rows.
    #[must_use]
    pub fn held(&self) -> Vec<&RowAgreement> {
        self.rows.iter().filter(|r| r.held.is_some()).collect()
    }

    /// "2 critical or high statuses disagree with their fix record.", or `None` when none is
    /// held. The gate panel shows it with [`SHOW_THEM`].
    #[must_use]
    pub fn gate_line(&self) -> Option<String> {
        match self.held().len() {
            0 => None,
            1 => Some("1 critical or high status disagrees with its fix record.".to_string()),
            n => Some(format!(
                "{n} critical or high statuses disagree with their fix record."
            )),
        }
    }

    /// The export refusal while any row is held.
    #[must_use]
    pub fn export_refusal(&self) -> Option<String> {
        self.gate_line().map(|line| format!("Not exported: {line}"))
    }
}

fn is_critical_or_high(work: &FindingWork) -> bool {
    matches!(work.severity, "critical" | "high")
}

/// Check every original critical and high problem's status against its fix record line.
pub fn check_agreement(
    hand_over: &HandOver,
    rows: &[VerificationRow],
    settlements: &[Settlement],
) -> Result<AgreementReport, AgreementError> {
    let originals: HashSet<&str> = hand_over
        .findings
        .iter()
        .filter(|w| is_critical_or_high(w))
        .map(|w| w.row_id.as_str())
        .collect();
    let mut statuses: HashMap<&str, ReinspectionStatus> = HashMap::with_capacity(rows.len());
    for row in rows {
        if !originals.contains(row.row_id.as_str()) {
            return Err(AgreementError::NotAnOriginalProblem {
                row_id: row.row_id.clone(),
            });
        }
        if statuses.insert(&row.row_id, row.status).is_some() {
            return Err(AgreementError::StatusTwice {
                row_id: row.row_id.clone(),
            });
        }
    }
    let settled: HashSet<(&str, &str, ReinspectionStatus)> = settlements
        .iter()
        .map(|s| (s.row_id.as_str(), s.record_line.as_str(), s.status))
        .collect();

    let record = FixRecord::new(hand_over);
    let shared = shared_texts(hand_over, &record)?;
    let mut out = Vec::with_capacity(originals.len());
    for work in hand_over.findings.iter().filter(|w| is_critical_or_high(w)) {
        let status =
            *statuses
                .get(work.row_id.as_str())
                .ok_or_else(|| AgreementError::NoStatus {
                    row_id: work.row_id.clone(),
                })?;
        let record_line = record.line(work).map_err(AgreementError::Record)?;
        let disagrees = !agrees(RecordClaim::of(&work.outcome), status);
        let settled =
            disagrees && settled.contains(&(work.row_id.as_str(), record_line.as_str(), status));
        out.push(RowAgreement {
            row_id: work.row_id.clone(),
            severity: work.severity,
            held: (disagrees && !settled).then(|| {
                let says = shared.get(work.row_id.as_str()).unwrap_or(&record_line);
                held_sentence(says, status)
            }),
            record_line,
            status,
            settled,
        });
    }
    Ok(AgreementReport { rows: out })
}

/// The held sentence's text for each finding several Fixes hold, by Row id. Every entry of
/// the hand-over is checked, whatever the finding's severity: one that does not hold together
/// refuses the check.
fn shared_texts<'h>(
    hand_over: &'h HandOver,
    record: &FixRecord<'h>,
) -> Result<HashMap<&'h str, String>, AgreementError> {
    let findings: HashMap<&str, &FindingWork> = hand_over
        .findings
        .iter()
        .map(|w| (w.row_id.as_str(), w))
        .collect();
    let mut texts = HashMap::with_capacity(hand_over.shared.len());
    for entry in &hand_over.shared {
        let refuse = |reason| {
            AgreementError::Record(RecordError::HoldersDisagree {
                row_id: entry.row_id.clone(),
                reason,
            })
        };
        let work = findings
            .get(entry.row_id.as_str())
            .ok_or_else(|| refuse(NOT_IN_A_FIX))?;
        let text = record
            .shared_text(work, entry)
            .map_err(AgreementError::Record)?;
        if texts.insert(entry.row_id.as_str(), text).is_some() {
            return Err(refuse("are listed twice"));
        }
    }
    Ok(texts)
}

#[cfg(test)]
#[path = "fix_record_agreement_tests.rs"]
mod tests;
