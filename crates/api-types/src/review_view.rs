//! The review read model: every typed view the review screens read from the server (review UI
//! spec `2026-11-02_review-ui-spec.md`, sections 4 to 10; work order WO9c).
//!
//! The server composes each view from the reviewed report (the sealed report with the reviewer's
//! overlay applied) and the project's stores, with no model call. The UI deserializes the same
//! structs, so a route's real JSON output is the UI's input by construction. Every struct here
//! denies unknown fields: a field the server adds without a home in this file fails the round-trip
//! test and the wire-shape snapshot, instead of being dropped on the way to the screen.
//!
//! Which spec section each struct serves is named on the struct.
//!
//! # What a view never does
//!
//! - [`TreeView`] carries nodes, counts and markers only. It never carries a site, so its size
//!   follows the number of nodes and not the number of findings (spec U1).
//! - A site is read one node at a time, [`SITES_PAGE_SIZE`] at a time ([`SitesPage`]).
//! - "Show below the line" is a view flag on the queue request and writes nothing (spec U5).
//!   Changing the rate or floor is a separate write ([`EscalationBudgetReq`]).

use serde::{Deserialize, Serialize};

use crate::audit::FindingKind;
use crate::decisions::{ClientAck, DecisionState, Scope, SeenMember};
use crate::edits::EditField;
use crate::review::{
    EscalationBudget, EscalationCandidate, EscalationReason, EscalationState, OutlierReason,
    ReviewLevel, Stage2Disagreement,
};

/// How many sites one [`SitesPage`] carries at most (spec U1).
pub const SITES_PAGE_SIZE: usize = 500;
/// How many candidates below the line one queue request returns at most (spec section 6).
pub const QUEUE_BELOW_PAGE_SIZE: usize = 100;

/// The largest escalation rate the settings accept, per 1,000 lines (spec section 9).
pub const ESCALATION_RATE_MAX: f32 = 10.0;
/// The largest escalation floor the settings accept.
pub const ESCALATION_FLOOR_MAX: usize = 1_000;
/// The largest Engine Check sample the settings accept.
pub const SAMPLE_SIZE_MAX: usize = 1_000;
/// The Engine Check sample the settings suggest for an early engagement (design A2b).
pub const SAMPLE_SIZE_SUGGESTED: usize = 50;
/// A category sampled fewer times than this has a rate that is indicative only (spec section 7).
pub const SMALL_CATEGORY_DRAWN: usize = 10;

/// The fewest cards the sample draws from each category that has that many unread rows (design
/// A2). The lane says so when this floor puts the sample above the setting.
pub const SAMPLE_CATEGORY_FLOOR: usize = 3;

/// What the review says of an earlier inspection opened by its id (#790), and the refusal the
/// server gives a write to one. The server and the screen share the one sentence.
pub const EARLIER_INSPECTION_READ_ONLY: &str = "This is an earlier inspection. It is read only.";

// ── Shared pieces ─────────────────────────────────────────────────────────────────────────

/// A chip on a site row (spec section 2). A row lists every marker it has, in the precedence the
/// screens draw them in: the first two show in the Markers column and the rest fold into "+N".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Marker {
    /// The release gate refuses the row until it is decided.
    Held,
    /// In the architect's queue, above the line.
    Escalated,
    /// A candidate below the line.
    Candidate,
    /// The severity depends on a check nobody has made yet ([`SiteRow::check`]).
    CheckOpen,
    /// Escalated past the budget.
    OverBudget,
    /// The group reviewer or the engine says it does not belong with its sub-group.
    Outlier,
    /// A member of a decided node that the node decision did not cover.
    NewSinceDecision,
    /// A decision or an edit made on an earlier run that no longer applies.
    Stale,
    /// The code moved; the row has a new key.
    Moved,
    /// Another row may describe the same thing: the engine linked it ([`SiteRow::possible_duplicate_of`])
    /// or another cause has a row at the same place ([`SiteRow::same_place_as`]).
    PossibleDuplicate,
    /// The engine itself has reasons to doubt the row ([`SiteRow::possible_false_positive`]). A
    /// review aid for the operator: it changes nothing about the row.
    PossibleFalsePositive,
    /// Another row at the same place carries this rule: it is decided there unless it is decided
    /// alone.
    Carried,
    /// The reviewer changed a field of the row.
    Edited,
}

impl Marker {
    /// Every marker, in precedence order (spec section 2, "noise rule").
    pub const PRECEDENCE: [Marker; 13] = [
        Self::Held,
        // An open check is a decided row's, so it never stands beside Held.
        Self::CheckOpen,
        // Among the first two, so the chip shows in the Markers column of every flagged row: the operator
        // opens these rows first.
        Self::PossibleFalsePositive,
        Self::Escalated,
        Self::Candidate,
        Self::OverBudget,
        Self::Outlier,
        Self::NewSinceDecision,
        Self::Stale,
        Self::Moved,
        Self::PossibleDuplicate,
        Self::Carried,
        Self::Edited,
    ];
}

/// Why the release gate refuses a row until the reviewer rules on it (spec section 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldReason {
    /// The quoted evidence was not found near the cited line.
    EvidenceUnverified,
    /// The row's text is junk (a placeholder, a refusal, an untranslated fragment).
    JunkContent,
    /// The engine threw the row out and the reviewer put it back; a restore is not a ruling.
    RestoredWithoutDecision,
    /// The Engine Check said No and no correction or decision has been recorded since.
    EngineCheckNoWithoutCorrection,
    /// The row exports as merged and no merge decision with a reason stands behind it.
    MergedWithoutDecision,
    /// The problem was split out of one a reviewer ruled out, and has no decision of its own.
    SplitOutWithoutDecision,
    /// A check the row depends on was saved only in part.
    CheckUnfinished,
    /// The problem is shown at critical severity and no reviewer decision is recorded for it.
    CriticalWithoutDecision,
    /// The problem is shown at high severity and no reviewer decision is recorded for it (#1133:
    /// a major problem is one rated critical or high).
    HighWithoutDecision,
    /// The finder was unsure the problem is real and no reviewer decision is recorded for it.
    UnsureWithoutDecision,
}

impl HoldReason {
    /// Every reason, in the order the release gate runs its checks.
    pub const ALL: [HoldReason; 10] = [
        Self::JunkContent,
        Self::EvidenceUnverified,
        Self::RestoredWithoutDecision,
        Self::SplitOutWithoutDecision,
        Self::CheckUnfinished,
        Self::MergedWithoutDecision,
        Self::EngineCheckNoWithoutCorrection,
        Self::CriticalWithoutDecision,
        Self::HighWithoutDecision,
        Self::UnsureWithoutDecision,
    ];

    /// The reason in words, for the export-blocked panel.
    pub fn phrase(self) -> &'static str {
        match self {
            Self::EvidenceUnverified => "evidence unverified",
            Self::JunkContent => "junk text",
            Self::RestoredWithoutDecision => "put back after the engine threw it out, no decision",
            Self::EngineCheckNoWithoutCorrection => "Engine Check said No, no correction yet",
            Self::MergedWithoutDecision => "merged with no decision record",
            Self::SplitOutWithoutDecision => "split out of a ruled-out problem, no decision",
            Self::CheckUnfinished => "a part of its check is missing",
            Self::CriticalWithoutDecision => "critical, no decision",
            Self::HighWithoutDecision => "high, no decision",
            Self::UnsureWithoutDecision => "the finder was unsure, no decision",
        }
    }

    /// Whether the gate holds the row only because it needs a decision of its own: a major
    /// problem (critical or high) or an unsure one with no decision. A decision on its Fix or rule
    /// group covers it (#611); a bulk action never decides it.
    pub fn needs_own_decision(self) -> bool {
        matches!(
            self,
            Self::CriticalWithoutDecision | Self::HighWithoutDecision | Self::UnsureWithoutDecision
        )
    }
}

/// Where a site stands against the escalation line (spec section 7, the Engine Check card).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationStatus {
    /// The group reviewer did not want to escalate it.
    NotCandidate,
    /// Wanted, past the budget, kept below the line.
    BelowLine { rank: u32 },
    /// In the queue.
    Escalated { reason: EscalationReason, rank: u32 },
    /// In the queue past the budget, for the reason that may exceed it.
    OverBudget { reason: EscalationReason, rank: u32 },
}

/// Stage 1's answer about a site (spec sections 5, 7 and 8: the Stage 1 column and line).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage1View {
    /// Stage 1's severity: the row's own severity, or the value a reviewer's severity edit
    /// replaced.
    pub severity: String,
    /// `yes`, `no` or `unclear`; blank when stage 1 did not read the site.
    pub real: String,
    pub effort: Option<String>,
    pub confidence: Option<String>,
    /// Stage 1's one-line reason; blank when stage 1 did not read the site.
    pub reason: String,
}

/// What the group reviewer said about a site (spec sections 5 and 8: the Stage 2 column and line).
/// Present only when the group reviewer has said something about the site.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stage2View {
    pub state: EscalationState,
    pub reason: Option<EscalationReason>,
    pub why: String,
    pub stage2_rank: Option<u32>,
    pub global_rank: Option<u32>,
    pub over_budget_reason: Option<EscalationReason>,
    pub outlier_reason: Option<OutlierReason>,
    pub outlier_why: String,
    pub subgroup_label: String,
    pub subgroup_cause: String,
    /// Written beside stage 1's answer and never over it.
    pub disagreements: Vec<Stage2Disagreement>,
}

/// A decision as a screen shows it (spec sections 5 and 8: the Decision column and line).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecisionView {
    pub id: String,
    pub state: DecisionState,
    pub reason: String,
    pub scope: Scope,
    /// The node decision this site's record came from ("inherited" in small text).
    pub inherited_from: Option<String>,
    pub decided_by: String,
    pub decided_at: String,
    pub needed_me: Option<bool>,
    /// The client's acknowledgement of an Ignored row, once delivered.
    pub confirmed_by_client: Option<ClientAck>,
    /// The earlier decision this one replaced (#798): a stale decision that was waiting on the
    /// moved row, or the row's own decision a group decision was applied over. The detail reads
    /// "Replaces the earlier ...". `None` when it replaced nothing.
    #[serde(default)]
    pub replaces: Option<ReplacedDecisionView>,
}

/// The decision a group gave a row that does not count for it any more, and why. The row needs a
/// decision again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoppedDecisionView {
    pub decision: DecisionView,
    pub why: crate::decisions::WhyStopped,
}

/// An earlier decision another one replaced, as the detail names it: its state, when, and the
/// reason in full (blank when none was given).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplacedDecisionView {
    pub id: String,
    pub state: DecisionState,
    pub reason: String,
    pub decided_at: String,
}

/// An edit as a screen shows it (spec section 8: edited fields, stale edits).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EditView {
    pub id: String,
    pub field: EditField,
    pub old: String,
    pub new: String,
    pub reason: String,
    pub by: String,
    pub at: String,
    /// The row changed since the edit was made, so the edit is shown and not applied.
    pub stale: bool,
    /// The field's text now, so a stale edit can be compared with `old` and `new`.
    pub current_value: String,
    pub reapplied_from: Option<String>,
}

/// A member of a decided node that the node decision did not cover (spec section 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewSinceDecisionView {
    pub decision_id: String,
    pub node_id: String,
    pub decided_at: String,
    /// How many sites the node decision covers ("12 others").
    pub covered: usize,
    /// The group decision's state, so a lane with no tree loaded (the queue) says the same verb
    /// the tree does ("new since you ignored this group"). Absent from an older server's reply.
    #[serde(default)]
    pub node_state: Option<DecisionState>,
}

/// Where a moved site was before (spec section 8: "moved, was line 212").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MovedFromView {
    pub key: String,
    /// The line in the earlier run, when that run is still stored.
    pub line: Option<usize>,
    /// For a row about all calls of its kind: what changed among them since then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub calls: Option<crate::site_key::CallsSince>,
}

/// A source collapsed into a row (spec section 8: "Also flagged by"). It keeps its own location.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlaggedByView {
    pub rule_id: String,
    pub tool: Option<String>,
    pub site_key: String,
    pub path: String,
    pub line: usize,
}

/// A possible duplicate and what it points at (spec section 2: the Possible duplicate chip).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DuplicateView {
    pub key: String,
    pub hint: String,
    pub rule_id: String,
    pub path: String,
    pub line: usize,
    /// The sub-group node id of the target row, so a jump to it opens it exactly (#1137). Empty
    /// from a server that does not send it, and when the target is not in the run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group_id: String,
}

/// Another cause with a row at the same place as this row (within a few lines of one file). An
/// operator review aid: opening it shows the other cause, and nothing about either is changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SamePlaceView {
    /// The other cause's Fix id.
    pub fix_id: String,
    /// The other cause's title.
    pub title: String,
    /// The site key of the other cause's row nearest this one: the row the link opens.
    pub key: String,
    pub rule_id: String,
    /// That row's line, in the same file as the row that lists it.
    pub line: usize,
    /// The sub-group node id of that row, for opening it.
    pub group_id: String,
    /// The model's one-line reason for calling the two write-ups the same flaw (the possible-
    /// duplicate check). Empty when none was given.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
}

impl SamePlaceView {
    /// The hint's name, everywhere a person reads it.
    pub const TERM: &'static str = "Possible duplicate";
}

/// A rule another row at the same place carries (D2: the "Also matches" list of the carrier). It
/// keeps its own severity, kind, hold and decision; being carried hides none of them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarriedRuleView {
    pub rule_id: String,
    pub site_key: String,
    /// The sub-group the carried row sits in, so a jump to it can open its node.
    pub node_id: String,
    pub severity: String,
    pub kind: Option<FindingKind>,
    /// Why the release gate holds the carried row, when it does.
    pub held: Option<HoldReason>,
    /// Stage 1's answer about the carried row (`yes`, `no`, `unclear`, or blank).
    pub stage1_real: String,
    /// Why the carried row is an escalation candidate, when it is one.
    pub escalation_reason: Option<EscalationReason>,
    /// Its place among every candidate of the run, when it is one.
    pub escalation_rank: Option<u32>,
    /// The decision the carried row stands under now: its own, or the place's inherited one.
    pub decision: Option<DecisionView>,
    /// The release gate needs a decision on this row by name or with its Fix: critical or marked
    /// unsure as the gate reads it (export-time bounds included), decided or not.
    #[serde(default)]
    pub needs_own_decision: bool,
    /// The reviewer decided this row on the row itself (their own record, or a severity edit).
    #[serde(default)]
    pub decided_alone: bool,
    /// The group the row's severity was set on together with others, when that severity is the only
    /// decision of its own the row has. A decision on this same group covers the row, although it is
    /// [`Self::decided_alone`]; every other one leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity_set_on: Option<String>,
    /// The decision a group gave the row, when it does not count for the row any more
    /// ([`SiteRow::stopped_decision`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_decision: Option<StoppedDecisionView>,
}

/// The row that carries this one (D2): where its decision is made unless it is decided alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CarriedByView {
    pub site_key: String,
    /// The sub-group the carrier sits in, so a jump to it can open its node.
    pub node_id: String,
    pub rule_id: String,
    pub path: String,
    pub line: usize,
    /// The carrier already holds a decision (so a carried row with none of its own was left out
    /// of it on purpose, or came after it).
    #[serde(default)]
    pub decided: bool,
}

/// A row merged into another (spec section 8: "Merged into web/env.ts:3").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergedIntoView {
    pub key: String,
    /// `path:line` of the target, as the Decision column prints it.
    pub label: String,
    /// The rule of the target row, so a jump to it can find it (#1137). Empty from a server that
    /// does not send it, and when the target is not in the run.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rule_id: String,
    /// The sub-group node id of the target row (#1137). Empty as `rule_id` is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group_id: String,
}

/// Which of the rule's authored bounds moved a row's shown severity away from stage 1's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppliedBound {
    /// The rule's floor (`min_severity`) raised the row.
    Floor,
    /// The rule's ceiling (`max_severity`) lowered the row.
    Ceiling,
    /// The deviation ceiling lowered the row.
    DeviationCeiling,
    /// The row has no file and line, so the null-location net set it to `info`.
    NoLocation,
}

/// One bound's move of a row's severity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppliedStep {
    pub bound: AppliedBound,
    /// The severity the bound moved the row from.
    pub from: String,
}

/// The rule's own say in a row's severity, for the operator's row detail. Operator only: no
/// client export carries it. Absent on a row whose rule sets no bound and whose severity no bound
/// moved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeverityBoundsView {
    /// The rule's `min_severity`: at least this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub floor: Option<String>,
    /// The rule's `max_severity`: at most this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<String>,
    /// The deviation ceiling (the rule's own, or the default when it is the one that applied).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deviation_ceiling: Option<String>,
    /// The bounds that moved the shown severity to what it is, oldest first, each with the
    /// severity it moved the row from. Empty when none did (or something later changed the
    /// severity, so the bounds no longer explain it).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub applied: Vec<AppliedStep>,
}

/// One site row (spec section 5, "Columns of a site row", and section 8, the site detail). The
/// same row serves the tree, the queue, the Engine Check card and the detail pane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SiteRow {
    pub site_key: String,
    pub repo: String,
    pub path: String,
    pub line: usize,
    /// The other place this row's own was compared with: the server's side of a call (#1776).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compared_with: Option<crate::app_server::ComparedWith>,
    pub rule_id: String,
    pub severity: String,
    /// What the row is; `None` only for a report older than the field (shown as unspecified).
    pub kind: Option<FindingKind>,
    pub category: Option<String>,
    pub headline: String,
    pub detail: String,
    /// The row's own business reason, as the All problems sheet reads it. Empty when it has none.
    #[serde(default)]
    pub why_business: String,
    /// The fix text for this site.
    pub fix: String,
    /// `Tailored fix` or `Standard fix`.
    pub fix_type: String,
    /// The code the row is about, as [`crate::snippet::code_shown`] gives it: never a linter's
    /// message. Empty when no code is known.
    pub snippet: String,
    /// `[category node id, rule node id, sub-group node id]`.
    pub group_path: Vec<String>,
    /// The sub-group's primary row (the one that orders the sub-group).
    pub group_primary: bool,
    /// The Fix the sub-group is in: the rule groups whose places are one change. Deciding the Fix
    /// (node id `fix:<id>`) writes a record for every site of all of them. Empty when the report's
    /// tree has no Fixes.
    #[serde(default)]
    pub fix_id: String,
    /// Every rule id of the Fix, so a reviewer sees what a decision on it covers.
    #[serde(default)]
    pub fix_rules: Vec<String>,
    /// The other Fixes split from the same Fix: the same change in another repository (#612). A
    /// Fix lists places in one repository, so a change found in several repositories is one Fix
    /// for each, linked here. Empty when the Fix was not split.
    #[serde(default)]
    pub fix_siblings: Vec<String>,
    /// The place this row heads or is carried at (node id `place:<id>`); empty when the row is
    /// alone at its place. Deciding the place writes a record for every rule it covers.
    #[serde(default)]
    pub place_id: String,
    /// Every member at this place, as the server counts them when a place decision arrives, with
    /// its site key and whether the screen shows it held (empty when the row is alone at its
    /// place). The screen sends them back with the decision so the server can tell a row added
    /// or a hold changed since the screen was drawn (#1215).
    #[serde(default)]
    pub place_members: Vec<SeenMember>,
    /// The rules of the other rows at this place, when this row is the one that carries them.
    #[serde(default)]
    pub carries: Vec<CarriedRuleView>,
    /// The row that carries this one, when another row at the same place does.
    #[serde(default)]
    pub carried_by: Option<CarriedByView>,
    /// The package and version the carrying row is about (`lodash 4.17.20`), when it is a
    /// dependency: its rule and its file are the same for every package, so only this says what is
    /// decided along with it. Empty for any other carrier and for a row nothing carries.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub carried_by_package: String,
    pub stage1: Stage1View,
    pub stage2: Option<Stage2View>,
    /// Every marker the row has, in [`Marker::PRECEDENCE`] order.
    pub markers: Vec<Marker>,
    pub decision: Option<DecisionView>,
    /// The edits made to this row, applied or stale, oldest first.
    pub edits: Vec<EditView>,
    /// An earlier decision that no longer applies. The row is Unresolved beside it.
    pub stale_decision: Option<DecisionView>,
    /// The check that waits with it: using the decision again brings both back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_check: Option<crate::checks::wire::StaleCheckView>,
    /// The check the row's severity depends on, or depended on until somebody checked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<crate::checks::wire::RowCheckView>,
    /// The decision its group gave the row, when it does not count for the row any more. The row is
    /// Unresolved beside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped_decision: Option<StoppedDecisionView>,
    pub new_since_decision: Option<NewSinceDecisionView>,
    pub moved_from: Option<MovedFromView>,
    pub flagged_by: Vec<FlaggedByView>,
    pub possible_duplicate_of: Option<DuplicateView>,
    pub merged_into: Option<MergedIntoView>,
    /// Why the release gate holds the row, when it does.
    pub held: Option<HoldReason>,
    /// The release gate needs a decision on this row made on the row itself or with its Fix: it is
    /// critical or marked unsure, as the gate reads it (export-time bounds included), decided or
    /// not. A batch decision never overwrites such a row the reviewer decided alone.
    #[serde(default)]
    pub needs_own_decision: bool,
    /// The reviewer decided this row on the row itself: their own record or a severity edit, not a
    /// record a group decision wrote. A Fix or rule group decision never overwrites such a row
    /// that needs its own decision.
    #[serde(default)]
    pub decided_alone: bool,
    /// The group the row's severity was set on together with others, when that severity is the only
    /// decision of its own the row has. A decision on this same group covers the row, although it is
    /// [`Self::decided_alone`]; every other one leaves it as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity_set_on: Option<String>,
    /// How closely the row was reviewed; `None` for a row held for a ruling.
    pub review_level: Option<ReviewLevel>,
    /// Who found the row, as a person reads it after "found by": `a fixed check`, `eslint`,
    /// `the AI reviewer` or `the reviewer`. From the same producer as the workbook's Source column.
    /// The review level says only how closely a person read the row.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub found_by: String,
    /// The reviewer added this finding.
    pub added_by_reviewer: bool,
    /// Why the engine threw the row out, when it is a thrown-out row.
    pub thrown_out_reason: Option<String>,
    /// Review flags on the row's wording (spec A8), in words ([`crate::flag_words`]); internal.
    pub review_flags: Vec<String>,
    /// The engine's own reasons to doubt the row, for the operator to look at first. `None` for a
    /// row with no reason. Operator only: no client export carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub possible_false_positive: Option<crate::review::PossibleFalsePositive>,
    /// The other causes with a row at the same place as this row, nearest first, each once. Empty
    /// for a row with none. Operator only: no client export carries it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub same_place_as: Vec<SamePlaceView>,
    /// The rule's floor and ceilings, and which one changed the shown severity. `None` for a row
    /// with neither. Operator only: no client export carries it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity_bounds: Option<SeverityBoundsView>,
    /// The framework items the row relates to (#762): the `[[frameworks]]` mappings of the rule it
    /// counts under, read from the rule snapshot the inspection ran with, never the current
    /// library. The same references, in the same order, as the row's Framework references cell in
    /// the exported workbook. `None` for a row whose rule maps to nothing, so an unmapped row
    /// reads exactly as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework_references: Option<FrameworkReferencesView>,
}

/// The record in force on a row: its decision, or the one its group gave it that does not count any
/// more. It is what the next decision takes the place of.
fn in_force<'a>(
    decision: &'a Option<DecisionView>,
    stopped: &'a Option<StoppedDecisionView>,
) -> Option<&'a DecisionView> {
    let stopped = stopped.as_ref().map(|s| &s.decision);
    decision.as_ref().or(stopped)
}

impl SiteRow {
    /// The record in force on the row, whether or not it still counts.
    pub fn decision_in_force(&self) -> Option<&DecisionView> {
        in_force(&self.decision, &self.stopped_decision)
    }
}

impl CarriedRuleView {
    /// The record in force on the row, whether or not it still counts.
    pub fn decision_in_force(&self) -> Option<&DecisionView> {
        in_force(&self.decision, &self.stopped_decision)
    }
}

/// One framework item a finding relates to, as the client package writes it (#488).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameworkReferenceView {
    /// The registry id, e.g. `eu-ai-act`.
    pub framework: String,
    /// The registry's display name, e.g. `EU AI Act`.
    pub framework_name: String,
    /// The item as the framework publishes it, e.g. `Article 50`.
    pub reference: String,
    /// The item's published title.
    pub title: String,
    /// The page of the item's published text.
    pub url: String,
    /// `evidence for` or `relates to`.
    pub relation: String,
    /// The fixed text form the workbook cell and the CSV print:
    /// `<framework name>, <reference> (<relation>)`.
    pub label: String,
}

/// The references of one finding or one rule, with the fixed disclaimer that goes with them
/// wherever they appear (#487). Only ever sent with at least one reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FrameworkReferencesView {
    /// In the order every surface lists them: framework in registry order, then reference in
    /// natural order.
    pub references: Vec<FrameworkReferenceView>,
    /// The fixed disclaimer, word for word.
    pub note: String,
}

/// `GET /api/projects/:id/review/framework-references`: the references the rule snapshot of the
/// served inspection holds, for the screens that read the scan's own rows (the Queue's detail
/// pane, its full detail modal and the Rule Hub, #762). Only mapped rules and mapped rows are
/// listed.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SnapshotFrameworkReferences {
    /// The inspection these are read for.
    pub run_id: String,
    /// The fixed disclaimer, word for word.
    pub note: String,
    /// Each rule of the snapshot that maps to a framework item, by rule id, with its references.
    pub rules: std::collections::BTreeMap<String, Vec<FrameworkReferenceView>>,
    /// Each row of the inspection whose rule maps to an item, by site key, with the id of the rule
    /// it counts under (the library rule a rule fit moved it to, else its own): a key of `rules`.
    pub sites: std::collections::BTreeMap<String, String>,
    /// Set when the rules the inspection ran with could not be used (not kept, not verifying
    /// against the run's pin, holding no rules or short of rules that did not load), in plain
    /// words. The maps are then empty and say nothing: the screen shows this sentence, never a
    /// missing block that would read as an unmapped finding.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

impl SnapshotFrameworkReferences {
    /// The references of the row `site_key`, with the note; `None` for an unmapped row.
    pub fn for_site(&self, site_key: &str) -> Option<FrameworkReferencesView> {
        self.sites
            .get(site_key)
            .and_then(|rule_id| self.for_rule(rule_id))
    }

    /// The references of the rule `rule_id`, with the note; `None` for an unmapped rule.
    pub fn for_rule(&self, rule_id: &str) -> Option<FrameworkReferencesView> {
        self.rules
            .get(rule_id)
            .filter(|refs| !refs.is_empty())
            .map(|refs| FrameworkReferencesView {
                references: refs.clone(),
                note: self.note.clone(),
            })
    }
}

// ── Section 4: the shell ──────────────────────────────────────────────────────────────────

/// The counts in the progress strip (spec section 4): the triage tally plus the held rows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewCounts {
    /// Every site of the run, thrown-out rows excluded.
    pub total: usize,
    pub unresolved: usize,
    pub confirmed: usize,
    pub ignored: usize,
    /// Of those, the rows whose risk the client has not confirmed. They are open: the client's
    /// package counts them as open too.
    #[serde(default)]
    pub awaiting_client: usize,
    pub false_positive: usize,
    pub tech_debt: usize,
    pub merged: usize,
    /// Rows the release gate refuses without a decision.
    pub held: usize,
}

/// The Fixes of the run as the client report counts them (#626): the Fixes to do by the severity
/// the Fix plan prints (a Fix that waits for a decision is one of them), and the Fixes with nothing
/// left to do. A package upgrade that covers 2,500 advisories is
/// one Fix, so one critical. From the report's own counts object, so the app and the report agree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FixHeadline {
    /// The Fixes on the Fix plan.
    pub to_do: usize,
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    /// Fixes with nothing left to do: every problem accepted as risk or covered by a waiver or a
    /// baseline record.
    pub accepted: usize,
}

/// The Tasks of the run as the client report counts them (#703, #690): every Task to do by the
/// severity the report prints for it (once, at the highest severity among its Fixes). A Task is one
/// thing a developer needs to do and covers one or more Fixes, so the app's headline states the
/// same top level as the PDF, the Start here sheet and `csv/tickets.csv`. From the report's own
/// counts object, so the app and the report agree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TaskHeadline {
    /// Every Task: the tickets.
    pub total: usize,
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

/// The numbers on the lane switcher (spec section 4).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaneCounts {
    /// "Tree 1,204 undecided".
    pub tree_undecided: usize,
    /// "Escalations 347".
    pub escalations: usize,
    /// "Engine Check 50": the cards drawn for the run.
    pub engine_check: usize,
    /// The sample size setting is 0 ("Engine Check off").
    pub engine_check_off: bool,
    /// "Flat view": the rows of the flat queue.
    pub flat_rows: usize,
}

/// Decisions and edits that no longer sit well on this run (spec section 8: stale, moved, new).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StaleSummary {
    pub stale_decisions: usize,
    pub stale_edits: usize,
    pub moved: usize,
    pub new_since_decision: usize,
}

/// `GET /api/projects/:id/review`: the review shell (spec section 4). Loaded once by the shell host
/// and refreshed after every write.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewShellView {
    pub run_id: String,
    pub engine_version: String,
    pub counts: ReviewCounts,
    /// The Fixes by severity, as the report states them. The headline counts Tasks; it states
    /// the Fixes they cover from here.
    #[serde(default)]
    pub fixes: FixHeadline,
    /// The Tasks by severity, as the report's headline states them (#703).
    #[serde(default)]
    pub tasks: TaskHeadline,
    pub budget: EscalationBudget,
    pub lanes: LaneCounts,
    pub export_gate: ExportGateView,
    pub stale: StaleSummary,
    /// False for an old inspection no group reviewer has read (spec section 5: "Not reviewed by
    /// the group reviewer").
    pub group_reviewed: bool,
    /// The commit each repo of the run was inspected at (repo to full sha), from the inspection's
    /// own record. A repo with no recorded commit is left out. The code viewer and the stacked
    /// view read the files at these commits and say which one the reviewer is judging.
    #[serde(default)]
    pub audited_shas: std::collections::BTreeMap<String, String>,
    /// True when this is an earlier inspection of the project, opened by its id (#790): the
    /// screen shows [`EARLIER_INSPECTION_READ_ONLY`] and the server refuses every write to it.
    #[serde(default)]
    pub read_only: bool,
}

// ── Section 5: the tree and its sites ─────────────────────────────────────────────────────

/// Which level of the tree a node is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TreeLevel {
    Category,
    Rule,
    Subgroup,
}

/// Whether a node is read site by site or decided as a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TreeNodeKind {
    Escalation,
    Bulk,
}

/// Who wrote a node's summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SummarySource {
    Model,
    Reviewer,
}

/// The counts on a node's header (spec section 2, "Counts line"). Every one is read from the tree
/// and the rows, never from the group reviewer's prose (design A9).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeCountsView {
    pub sites: usize,
    pub escalated: usize,
    pub below_the_line: usize,
    pub outliers: usize,
    pub new_since_decision: usize,
    pub stale: usize,
    pub held: usize,
    pub decided: usize,
    /// Sites that still need a decision, as the review table's Unresolved tab counts them: a row the
    /// engine threw out and somebody put back is decided to be there, and still open.
    #[serde(default)]
    pub open: usize,
    /// Sites the group reviewer did not place in a sub-group.
    pub unplaced: usize,
    /// Changes whenever what a reviewer put on a site under the node changes: an edit, a decision, a
    /// hold, a text written for the client. Not a number of anything and never shown. A table that
    /// keeps its rows reads a group again only when something on its node changed, and an edit or a
    /// decision put in place of another moves no count. 0 when nothing stands on any site.
    #[serde(default, skip_serializing_if = "is_unmarked")]
    pub shown_mark: u32,
}

fn is_unmarked(mark: &u32) -> bool {
    *mark == 0
}

/// A group decision standing on a node (spec section 5: the node head's decided state).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDecisionSummary {
    pub id: String,
    pub state: DecisionState,
    pub reason: String,
    pub decided_at: String,
    /// How many sites the decision covers.
    pub covered: usize,
    /// How many members it deliberately left out (unticked outliers, held rows).
    pub left_out: usize,
    /// How many rows kept their own decision: the reviewer had decided them on the row itself, and
    /// a group decision never changes such a row. The reviewer can apply the decision to them
    /// with an explicit action.
    #[serde(default)]
    pub kept_own: usize,
}

/// One node of the tree (spec section 5, `TreeNodeView`). Never lists its sites.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeNodeView {
    /// `cat:sign-in` (an area), `rule:SEC-RLS-1`, `sub:SEC-RLS-1/3`.
    pub id: String,
    pub level: TreeLevel,
    pub parent: Option<String>,
    pub label: String,
    pub kind: TreeNodeKind,
    /// Why the sites of a sub-group belong together.
    pub cause: Option<String>,
    /// What the reviewer reads at this node.
    pub summary: Option<String>,
    pub summary_source: SummarySource,
    /// Why the node matters to the client's business, written for the client (a sub-group's
    /// text; the Fix plan and the PDF read it). The reviewer's edit replaces it.
    #[serde(default)]
    pub why_business: Option<String>,
    /// Why the node matters technically, written for the client. The reviewer's edit replaces it.
    #[serde(default)]
    pub why_technical: Option<String>,
    /// Review flags on the texts of the node (a count the data contradicts, a differing member not
    /// named), in words ([`crate::flag_words`]).
    pub flags: Vec<String>,
    /// A node of rows the engine threw out (spec design A12).
    pub thrown_out: bool,
    pub counts: NodeCountsView,
    pub decision: Option<NodeDecisionSummary>,
    /// The reviewer's edit of the summary (spec U4); the engine's summary is replaced by it.
    pub summary_edit: Option<EditView>,
    /// The reviewer's edit of the business reason, applied or stale.
    #[serde(default)]
    pub why_business_edit: Option<EditView>,
    /// The reviewer's edit of the technical reason, applied or stale.
    #[serde(default)]
    pub why_technical_edit: Option<EditView>,
    /// The severity that was set on the rows of this node together, while it counts on some.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity_together: Option<SeverityTogetherView>,
}

/// One severity a person set on the rows of a group together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeverityTogetherView {
    /// What takes it back ([`crate::edits::Edit::group`]).
    pub group: String,
    pub severity: String,
    /// The rows whose severity it is now.
    pub rows: usize,
}

/// `GET /api/projects/:id/review/tree`: nodes, counts and markers only; never sites (spec U1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TreeView {
    pub run_id: String,
    pub group_reviewed: bool,
    /// Every level, parents before children.
    pub nodes: Vec<TreeNodeView>,
    /// What each Fix (`fix:<id>`) is about, in words: the name of its first rule group in the
    /// tree, the name the inspection data gives it. A screen shows it with the code beside it.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fix_names: std::collections::BTreeMap<String, String>,
}

/// `GET /api/projects/:id/review/sites?node=&cursor=&limit=`: one node's sites, at most
/// [`SITES_PAGE_SIZE`] at a time (spec U1). The order is fixed (severity, then path, line and key),
/// and the cursor names the last row returned, so a decision or an edit made between two pages
/// never moves a row from one page to another.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SitesPage {
    pub run_id: String,
    pub node: String,
    /// Sites under the node in all.
    pub total: usize,
    /// Where this page starts, counted in sites.
    pub offset: usize,
    pub rows: Vec<SiteRow>,
    /// Pass back as `cursor` for the next page; `None` on the last page.
    pub next_cursor: Option<String>,
}

// ── Section 6: the escalation queue ───────────────────────────────────────────────────────

/// One step of a breadcrumb (a node id and its label).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BreadcrumbItem {
    pub id: String,
    pub label: String,
}

/// One row of the queue (spec section 6, "Columns").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueRow {
    pub candidate: EscalationCandidate,
    /// Category, rule and sub-group, for the Node column and its jump to the tree.
    pub node_path: Vec<BreadcrumbItem>,
    pub site: SiteRow,
}

/// "Needed me: 120 of 140 decided (86%)" (spec section 6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NeededMeSummary {
    /// Escalated rows the reviewer has decided.
    pub decided: usize,
    /// Of those, how many the reviewer marked as needing them.
    pub needed_me: usize,
    /// `needed_me` as a whole percent of `decided`; 0 when nothing is decided.
    pub percent: u8,
}

/// `GET /api/projects/:id/review/queue?show_below=&below_offset=&below_limit=` (spec section 6).
///
/// `show_below` is a VIEW flag (spec U5): it asks for candidates below the line to be listed and
/// writes nothing. The rate and floor change only through [`EscalationBudgetReq`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueView {
    pub run_id: String,
    pub budget: EscalationBudget,
    /// The reasons that may exceed the budget, for the over-budget sentence.
    pub over_budget_reasons: Vec<EscalationReason>,
    /// Escalated candidates: the budgeted ones then the ones over budget, in rank order.
    pub escalated: Vec<QueueRow>,
    pub show_below: bool,
    /// Candidates below the line, [`QUEUE_BELOW_PAGE_SIZE`] at a time; empty unless `show_below`.
    pub below: Vec<QueueRow>,
    pub below_total: usize,
    pub below_offset: usize,
    pub needed_me: NeededMeSummary,
    /// False when no group reviewer has read the run (the empty state explains why).
    pub group_reviewed: bool,
}

// ── Section 7: the Engine Check lane ──────────────────────────────────────────────────────

/// The closed list of what was wrong (design A2b and A9 item 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineCheckError {
    NotARealIssue,
    WrongSeverity,
    DuplicateOfAnotherRow,
    ShouldHaveBeenEscalated,
    ShouldNotHaveBeenEscalated,
    WrongGrouping,
    WordingOrFixWrong,
    /// Design A9 item 3.
    GroupSummaryDoesNotDescribe,
    /// A No on a row the engine THREW OUT (design A10 item 2): it was a real problem. Not in
    /// [`Self::ALL`], the list the reviewer picks from on a kept row; the thrown-out card has
    /// this one answer, and it puts the row back (a restore decision) as its correction.
    ThrownOutRealProblem,
    /// A No on a row the reviewer RULED OUT while the engine flagged it (the second look): ruling
    /// it out was wrong, it is a real problem. Not in [`Self::ALL`]; the second-look card has this
    /// one answer. Only un-ruling the row corrects it (a later ruling that keeps it, or the ruling
    /// undone), never another ruling out, an edit or a group rule-out.
    RuledOutRealProblem,
}

impl EngineCheckError {
    /// Every choice, in the order the list offers them.
    pub const ALL: [EngineCheckError; 8] = [
        Self::NotARealIssue,
        Self::WrongSeverity,
        Self::DuplicateOfAnotherRow,
        Self::ShouldHaveBeenEscalated,
        Self::ShouldNotHaveBeenEscalated,
        Self::WrongGrouping,
        Self::WordingOrFixWrong,
        Self::GroupSummaryDoesNotDescribe,
    ];
}

/// The decision or edit that corrects a row an Engine Check No named.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CorrectionRef {
    Decision(String),
    Edit(String),
}

/// Which stratum a sampled row was drawn from (design A10 item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SampleStratum {
    /// An unread kept row.
    Kept,
    /// A row the engine threw out; sampled apart and its rate never pooled with the kept rows.
    ThrownOut,
    /// A row the engine flagged "possible false positive" that the reviewer then ruled out: a
    /// second look at the reviewer's own ruling, drawn from the decisions and kept apart from the
    /// first sample (its rate is never pooled with it either).
    RuledOutFlagged,
}

/// One Yes or No on one sampled row, as stored (spec section 7). Internal: it never appears in
/// any client output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCheckVerdict {
    /// The site key.
    pub key: String,
    pub run_id: String,
    /// "Did the engine get this right?" Yes is `true`.
    pub right: bool,
    /// What was wrong; required when `right` is false.
    pub wrong: Option<EngineCheckError>,
    /// The correction, once the reviewer has made one. A No with `None` here holds the row from
    /// the client export.
    pub correction: Option<CorrectionRef>,
    pub by: String,
    pub at: String,
    /// Set on a No that was given on an EARLIER run and stands for this one because nothing on
    /// this run has answered it: the id of the run it was given on. The lane shows such a card as
    /// "No from an earlier run, still uncorrected", not as a fresh unanswered card. Never
    /// stored: only the read model sets it, when it carries a No forward.
    #[serde(default)]
    pub carried_from: Option<String>,
}

/// `POST /api/projects/:id/review/engine-check/:key` (spec section 7).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCheckVerdictReq {
    pub right: bool,
    #[serde(default)]
    pub wrong: Option<EngineCheckError>,
    #[serde(default)]
    pub correction: Option<CorrectionRef>,
    #[serde(default)]
    pub by: String,
}

/// Where the engine placed a sampled row (spec section 7: "Placed").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacementView {
    pub node_path: Vec<BreadcrumbItem>,
    pub subgroup_label: String,
    pub cause: String,
    /// The group summary the row sits under.
    pub summary: Option<String>,
}

/// An outlier mark on a sampled row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutlierView {
    pub reason: OutlierReason,
    pub why: String,
}

/// One Engine Check card: the row as the client would see it, and everything the engine did with
/// it (spec section 7; design A2b "engine_check_card_shows_every_engine_decision_for_the_row").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCheckCard {
    pub site: SiteRow,
    pub stratum: SampleStratum,
    pub stage1: Stage1View,
    pub placement: PlacementView,
    pub escalation: EscalationStatus,
    pub flagged_by: Vec<FlaggedByView>,
    pub duplicate_link: Option<DuplicateView>,
    pub outliers: Vec<OutlierView>,
    pub review_flags: Vec<String>,
    pub verdict: Option<EngineCheckVerdict>,
}

/// One row of the allocation line and the rates (spec section 7, "Authorization 22 ...").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoryAllocation {
    pub category: String,
    /// Cards drawn from this category.
    pub drawn: usize,
    /// Unread rows the category had to draw from.
    pub unread: usize,
    pub verdicts: usize,
    pub wrong: usize,
    /// Wrong as a percent of verdicts; `None` before the first verdict.
    pub rate_percent: Option<f64>,
    /// The 95 percent margin of that rate, in percentage points.
    pub margin_percent: Option<f64>,
    /// Drawn fewer than [`SMALL_CATEGORY_DRAWN`]: the rate is indicative only.
    pub indicative_only: bool,
}

/// The rate over one stratum (design A10 item 2: the thrown-out stratum apart from the kept rows).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StratumRate {
    pub stratum: SampleStratum,
    pub drawn: usize,
    pub verdicts: usize,
    pub wrong: usize,
    pub rate_percent: Option<f64>,
    pub margin_percent: Option<f64>,
}

/// `GET /api/projects/:id/review/engine-check` (spec section 7). Absent from every client export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCheckLane {
    pub run_id: String,
    /// The `sample_size_per_run` setting.
    pub setting: usize,
    /// The setting is 0 and no second-look card is drawn: the lane is off and has no cards.
    pub off: bool,
    pub drawn: usize,
    /// Unread kept rows in the run.
    pub unread_total: usize,
    /// Thrown-out rows in the run.
    pub thrown_out_total: usize,
    /// Rows the reviewer has ruled out while they carried the possible false positive flag: the
    /// pool the second look draws from. Zero when none, and in older stored lanes.
    #[serde(default)]
    pub ruled_out_flagged_total: usize,
    pub allocation: Vec<CategoryAllocation>,
    /// The kept stratum then the thrown-out stratum; never pooled.
    pub strata: Vec<StratumRate>,
    /// Cards in category order, then thrown-out; the order is fixed by the run.
    pub cards: Vec<EngineCheckCard>,
}

// ── Section 10: the export-blocked state ──────────────────────────────────────────────────

/// A row the release gate refuses (spec section 10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldRow {
    pub key: String,
    pub path: String,
    pub line: usize,
    pub rule_id: String,
    pub reason: HoldReason,
    /// Extra words for the panel line (the merge target, for a merge).
    pub detail: String,
    /// The sub-group node the row sits in (the row's own place in the tree, `group_path[2]`).
    /// The finding's `rule_id` does not name its rule node: a model-named row lives under
    /// `rule:ai/<category>` and a tool row under its native rule or `rule:<tool>/<id>`. Blank
    /// when the row was never placed.
    #[serde(default)]
    pub node_id: String,
    /// The row has a decision of its group that does not count for it any more, and why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stopped: Option<crate::decisions::WhyStopped>,
}

/// A group decision that has no record of its own for some site it covers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeDecisionGap {
    pub decision_id: String,
    pub node_id: String,
    /// The site keys the decision covers that hold no record.
    pub missing: Vec<String>,
}

/// `GET /api/projects/:id/review/export-gate`, and the shell's `export_gate` (spec section 10).
/// Derived from the release gate's own refusal functions, so it lists exactly what the gate
/// refuses for the same reviewed report.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportGateView {
    pub held: Vec<HeldRow>,
    pub merged_without_decision: Vec<HeldRow>,
    pub node_decisions_missing_members: Vec<NodeDecisionGap>,
    /// Rules split between options with no convention and no ruling: the reviewer accepts an
    /// option or leaves the rule to the client before a client package can be built.
    #[serde(default)]
    pub split_rules: Vec<SplitRuleHold>,
    /// The site keys of every row the gate needs a decision on, critical or unsure as the gate
    /// reads it (export-time bounds included), decided or not. A group action on a screen leaves
    /// each of them for a decision of its own, so the screen never has to work the set out.
    #[serde(default)]
    pub needs_own_decision: Vec<String>,
    /// Set when the rule corpus could not be read in full (missing, a rule file that does not parse,
    /// or no rules): `needs_own_decision` may then lack the rows a rule raises to critical at
    /// export. A screen's group action waits instead of writing.
    #[serde(default)]
    pub corpus_problem: Option<String>,
    /// The Fix (`fix:<id>`) of each held row, by site key, so the panel lists held work Fix by Fix
    /// (#613). By row, not by rule group: a rule group with rows in two repositories is in one Fix
    /// for each (#612). A row in no Fix is absent.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fixes: std::collections::BTreeMap<String, String>,
    /// The library rule each held row was fitted to (#616, #696), by site key: the counted rule
    /// every surface names and counts such a row by. A row with no fit is absent.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fitted_rules: std::collections::BTreeMap<String, String>,
    /// Why the run did not complete, when it did not (#582): a client package is refused whatever
    /// the rows say. Empty for a complete run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub incomplete_run: Vec<String>,
    /// The Area (review tree node id) of the first place of each Fix in `fixes`, among ALL its
    /// places (repository, then file, then line), held or not: the panel lists a Fix there, so it
    /// stays put as its rows are ruled (#613).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fix_homes: std::collections::BTreeMap<String, String>,
    /// How many rows have a check nobody has made yet. It holds nothing: they go out at the severity
    /// they show, and the panel says so.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub open_checks: usize,
}

/// Which text a [`WordToChange`] is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WordToChangeField {
    #[default]
    Headline,
    Detail,
    Fix,
    /// Why one finding matters to the client's business.
    Business,
    /// Why a finding has the severity it has.
    SeverityReason,
    GroupName,
    GroupCause,
    /// Why a place differs from the rest of its rule group.
    GroupDifference,
    GroupSummary,
    /// Why a rule group matters to the client's business.
    WhyBusiness,
    /// Why a rule group matters technically.
    WhyTechnical,
    /// The reason the reviewer gave for a decision.
    DecisionReason,
}

impl WordToChangeField {
    /// The text's name on the screen.
    pub fn label(self) -> &'static str {
        match self {
            Self::Headline => "Headline",
            Self::Detail => "Detail",
            Self::Fix => "Fix",
            Self::Business | Self::WhyBusiness => "Why it matters to the business",
            Self::SeverityReason => "Why this severity",
            Self::GroupName => "Name of the rule group",
            Self::GroupCause => "Cause of the rule group",
            Self::GroupDifference => "Why this place differs from its rule group",
            Self::GroupSummary => "Summary of the rule group",
            Self::WhyTechnical => "Why it matters technically",
            Self::DecisionReason => "Reason of a decision",
        }
    }
}

/// One text with a word that would make a client's file sound like a certificate. The same text in
/// several places is one entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordToChange {
    /// The site key of the row; empty when the text belongs to a rule group or a decision.
    #[serde(default)]
    pub key: String,
    /// The rule group: the one the text belongs to, or the one the row is in.
    #[serde(default)]
    pub node_id: String,
    #[serde(default)]
    pub rule_id: String,
    /// What a reader knows it by: `src/a.ts:12`, or the rule group's name.
    pub place: String,
    /// How many more places hold the same text.
    #[serde(default)]
    pub more_places: usize,
    pub field: WordToChangeField,
    /// The word as the text writes it.
    pub word: String,
    /// The whole text, as the client's files print it.
    pub text: String,
}

/// `POST /api/projects/:id/client-texts`: what the reviewer decided about texts of
/// [`ClientTextsRecorded::words_to_change`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientTextsReq {
    pub texts: Vec<ClientTextChoice>,
    /// Who decided; blank is recorded as `reviewer`.
    #[serde(default)]
    pub by: String,
}

/// What the reviewer decided about one text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientTextChoice {
    /// The text as the list shows it ([`WordToChange::text`]).
    pub shown: String,
    /// The text to print in its place; `None` accepts it as it is.
    #[serde(default)]
    pub new: Option<String>,
}

/// The reply to `GET` and `POST /api/projects/:id/client-texts`: the texts still waiting. They never
/// block an export: it warns, and the reviewer changes, accepts or leaves them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientTextsRecorded {
    pub words_to_change: Vec<WordToChange>,
}

/// One place of a finished package with such a word that nobody changed or accepted, as the export
/// answers it beside the package ([`WORDS_LEFT_HEADER`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordLeft {
    pub file: String,
    pub location: String,
    /// The words around it.
    pub around: String,
}

/// The response header of an exported package that holds [`WordsLeft`], as JSON in plain ASCII.
pub const WORDS_LEFT_HEADER: &str = "x-camerata-words-left";

/// What [`WORDS_LEFT_HEADER`] says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordsLeft {
    /// How many places there are; `first` names only the first few.
    pub total: usize,
    pub first: Vec<WordLeft>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

/// A rule the release gate holds because it is split with no decision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRuleHold {
    pub repo: String,
    pub rule_id: String,
}

impl ExportGateView {
    /// The gate refuses the package.
    pub fn is_blocked(&self) -> bool {
        !self.held.is_empty()
            || !self.merged_without_decision.is_empty()
            || !self.node_decisions_missing_members.is_empty()
            || !self.split_rules.is_empty()
    }

    /// How many rows need a decision ("3 rows need a decision before the package can be built").
    /// A row two checks refuse (a restored row the Engine Check also said No to) is one row.
    pub fn rows_needing_a_decision(&self) -> usize {
        self.held
            .iter()
            .chain(&self.merged_without_decision)
            .map(|h| h.key.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len()
    }

    /// The site keys of the rows whose group decision does not count any more
    /// ([`HeldRow::stopped`]).
    pub fn stopped_rows(&self) -> std::collections::BTreeSet<String> {
        let rows = self.held.iter().chain(&self.merged_without_decision);
        rows.filter(|r| r.stopped.is_some())
            .map(|r| r.key.clone())
            .collect()
    }
}

// ── Section 9: settings ───────────────────────────────────────────────────────────────────

/// The model per stage, as the settings lane shows them (spec section 9). An empty model means
/// not set: the run uses that stage's default.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StageModelsView {
    /// The scan model.
    pub scan: String,
    /// Calibration, stage 1.
    pub calibration: String,
    /// The group review, stage 2.
    pub group_review: String,
    pub fix: String,
    /// The agent finder's model. Empty: not set, the run uses its built-in default.
    #[serde(default)]
    pub finder_model: String,
    /// The rule fit judge's model. Empty: not set.
    #[serde(default)]
    pub rule_fit: String,
    /// The possible-duplicate check's model. Empty: not set.
    #[serde(default)]
    pub duplicate_check: String,
    /// The clone judge's model. Empty: not set.
    #[serde(default)]
    pub clone_judge: String,
    /// The project's finder, `agent` or `engine` (not a model: it sits here beside the stage
    /// models because it is the same lane's setting, sent through the same route).
    #[serde(default)]
    pub finder: String,
}

/// The escalation formula (spec section 9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EscalationSettingsView {
    pub rate_per_kloc: f32,
    pub floor: usize,
    /// Lines the latest run counted; the formula's input.
    pub counted_lines: usize,
    /// The budget those settings give for the latest run.
    pub budget: EscalationBudget,
    pub over_budget_reasons: Vec<EscalationReason>,
}

/// The Engine Check setting (spec section 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineCheckSettingsView {
    pub sample_size_per_run: usize,
    pub suggested: usize,
}

/// The bounds the settings validate against (spec section 9: "Validation").
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingsLimits {
    pub rate_max: f32,
    pub floor_max: usize,
    pub sample_max: usize,
}

/// `GET /api/projects/:id/review/settings` (spec section 9).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewSettingsView {
    pub stage_models: StageModelsView,
    pub escalation: EscalationSettingsView,
    pub engine_check: EngineCheckSettingsView,
    pub limits: SettingsLimits,
}

/// `POST /api/projects/:id/escalation-budget` (applies) and
/// `POST /api/projects/:id/escalation-budget/preview` (writes nothing).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EscalationBudgetReq {
    pub rate_per_kloc: f32,
    pub floor: usize,
    pub over_budget_reasons: Vec<EscalationReason>,
}

/// The reply to both budget routes: the line before and after, and how many candidates crossed it
/// (spec section 6, "Rate changed": "103 candidates moved above the line. No model call was
/// made.").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EscalationBudgetOutcome {
    /// False for a preview.
    pub applied: bool,
    pub before: EscalationBudget,
    pub after: EscalationBudget,
    /// Candidates below the line that the new line escalates.
    pub moved_above: usize,
    /// Escalated candidates the new line puts below it.
    pub moved_below: usize,
}

/// `POST /api/projects/:id/sample-size`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleSizeReq {
    pub sample_size_per_run: usize,
}

/// The reply to a sample size write.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleSizeResp {
    pub sample_size_per_run: usize,
    /// The new size is 0.
    pub lane_off: bool,
}

/// The body of every refusal from the review routes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewViewError {
    pub ok: bool,
    /// A short machine-readable reason (`no_inspection`, `unknown_node`, `run_changed`,
    /// `invalid_setting`, ...).
    pub code: String,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marker_precedence_lists_every_marker_once() {
        let mut seen = std::collections::HashSet::new();
        for m in Marker::PRECEDENCE {
            assert!(seen.insert(m), "{m:?} is listed twice");
        }
        assert_eq!(seen.len(), 13);
    }

    #[test]
    fn the_engine_check_list_is_closed_and_ends_with_the_summary_choice() {
        assert_eq!(EngineCheckError::ALL.len(), 8);
        assert_eq!(
            EngineCheckError::ALL[7],
            EngineCheckError::GroupSummaryDoesNotDescribe
        );
    }

    #[test]
    fn an_empty_gate_view_is_not_blocked() {
        let view = ExportGateView::default();
        assert!(!view.is_blocked());
        assert_eq!(view.rows_needing_a_decision(), 0);
    }

    #[test]
    fn a_row_two_checks_refuse_is_one_row_needing_a_decision() {
        let row = |key: &str, reason| HeldRow {
            key: key.to_string(),
            path: "a.rs".to_string(),
            line: 1,
            rule_id: "R".to_string(),
            reason,
            detail: String::new(),
            node_id: String::new(),
            stopped: None,
        };
        let view = ExportGateView {
            held: vec![
                row("k1", HoldReason::RestoredWithoutDecision),
                row("k1", HoldReason::EngineCheckNoWithoutCorrection),
                row("k2", HoldReason::JunkContent),
            ],
            merged_without_decision: vec![row("k2", HoldReason::MergedWithoutDecision)],
            node_decisions_missing_members: Vec::new(),
            split_rules: Vec::new(),
            needs_own_decision: Vec::new(),
            corpus_problem: None,
            fixes: Default::default(),
            fitted_rules: Default::default(),
            incomplete_run: Vec::new(),
            fix_homes: Default::default(),
            open_checks: 0,
        };
        assert_eq!(view.rows_needing_a_decision(), 2);
        assert!(view.stopped_rows().is_empty());
        let mut view = view;
        view.held[2].stopped = Some(crate::decisions::WhyStopped::SeverityWentUp);
        view.merged_without_decision[0].key = "k3".to_string();
        view.merged_without_decision[0].stopped = view.held[2].stopped;
        let stopped: Vec<String> = view.stopped_rows().into_iter().collect();
        assert_eq!(stopped, ["k2", "k3"]);
    }

    #[test]
    fn a_correction_ref_names_a_decision_or_an_edit() {
        let d = serde_json::to_value(CorrectionRef::Decision("dec-1".into())).unwrap();
        assert_eq!(d, serde_json::json!({ "decision": "dec-1" }));
        let e: CorrectionRef =
            serde_json::from_value(serde_json::json!({ "edit": "e-1" })).unwrap();
        assert_eq!(e, CorrectionRef::Edit("e-1".into()));
    }
}
