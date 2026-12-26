//! The closed reason sets and the escalation arithmetic of the review tree (design 4.3 and 4.4).
//!
//! The group reviewer (stage 2) picks every reason from a closed list, so the review UI sorts by
//! the enum and never matches on text. The arithmetic here is pure and deterministic: how many
//! escalations a run may put in the architect's queue ([`EscalationBudget::compute`]), and which
//! candidates fall inside that number ([`re_mark`]). Moving the line later runs [`re_mark`] over
//! the stored candidates; no model call is involved.

use serde::{Deserialize, Serialize};

// ── Reasons ───────────────────────────────────────────────────────────────────────────────

/// Why the group reviewer put a site in the architect's queue. Ranked (D4): the order of the
/// variants IS the priority order, a constant and never a prompt. Severe reach first, then
/// disagreement between the stages, then a likely false alarm at high severity, then outliers,
/// rule misfit, unverified evidence and "needs more code".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationReason {
    UnauthenticatedReach,
    SecretExposure,
    DataLoss,
    CrossTenant,
    /// A caller can do what the code never lets them do: a missing or wrong ownership or role
    /// check, a trusted client-supplied identity (R-3).
    AuthorizationBypass,
    /// Input reaches an interpreter: SQL, a shell, a template, markup that runs (stored XSS)
    /// (R-3).
    Injection,
    ConflictingVerdicts,
    LikelyFalseAlarmAtHighSeverity,
    OutlierInGroup,
    RuleMisfit,
    EvidenceUnverified,
    NeedsMoreCode,
}

impl EscalationReason {
    /// Every reason, in priority order.
    pub const ALL: [EscalationReason; 12] = [
        Self::UnauthenticatedReach,
        Self::SecretExposure,
        Self::DataLoss,
        Self::CrossTenant,
        Self::AuthorizationBypass,
        Self::Injection,
        Self::ConflictingVerdicts,
        Self::LikelyFalseAlarmAtHighSeverity,
        Self::OutlierInGroup,
        Self::RuleMisfit,
        Self::EvidenceUnverified,
        Self::NeedsMoreCode,
    ];

    /// The wire name (`unauthenticated_reach`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnauthenticatedReach => "unauthenticated_reach",
            Self::SecretExposure => "secret_exposure",
            Self::DataLoss => "data_loss",
            Self::CrossTenant => "cross_tenant",
            Self::AuthorizationBypass => "authorization_bypass",
            Self::Injection => "injection",
            Self::ConflictingVerdicts => "conflicting_verdicts",
            Self::LikelyFalseAlarmAtHighSeverity => "likely_false_alarm_at_high_severity",
            Self::OutlierInGroup => "outlier_in_group",
            Self::RuleMisfit => "rule_misfit",
            Self::EvidenceUnverified => "evidence_unverified",
            Self::NeedsMoreCode => "needs_more_code",
        }
    }

    /// The reason named `name`, when it is one of the closed list.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == name.trim())
    }

    /// The reason in words, for a sentence (`unauthenticated reach`).
    pub fn phrase(self) -> &'static str {
        match self {
            Self::UnauthenticatedReach => "unauthenticated reach",
            Self::SecretExposure => "secret exposure",
            Self::DataLoss => "data loss",
            Self::CrossTenant => "cross-tenant access",
            Self::AuthorizationBypass => "authorization bypass",
            Self::Injection => "injection",
            Self::ConflictingVerdicts => "conflicting verdicts",
            Self::LikelyFalseAlarmAtHighSeverity => "a likely false alarm at high severity",
            Self::OutlierInGroup => "an outlier in its group",
            Self::RuleMisfit => "a rule misfit",
            Self::EvidenceUnverified => "unverified evidence",
            Self::NeedsMoreCode => "a need for more code",
        }
    }

    /// The priority rank: 0 is the first reason. A lower rank is looked at first.
    pub fn rank(self) -> u8 {
        // The variants are declared in priority order and `ALL` lists them in that order.
        Self::ALL.iter().position(|r| *r == self).unwrap_or(0) as u8
    }

    /// The four severe-reach reasons (unauthenticated reach, secret exposure, data loss,
    /// cross-tenant).
    pub fn is_severe_reach(self) -> bool {
        matches!(
            self,
            Self::UnauthenticatedReach | Self::SecretExposure | Self::DataLoss | Self::CrossTenant
        )
    }

    /// The reasons that say a security flaw is at the site, which a row of a convention rule
    /// (style, layering, error shape) never carries: the group reviewer's view of a defect near
    /// the row is a row of that defect's own rule.
    pub fn is_security_flaw(self) -> bool {
        matches!(
            self,
            Self::UnauthenticatedReach
                | Self::SecretExposure
                | Self::CrossTenant
                | Self::AuthorizationBypass
                | Self::Injection
        )
    }

    /// The six reasons that say the site is dangerous: unauthenticated reach, authorization
    /// bypass, injection, secret exposure, cross-tenant access and data loss. A slot with a row
    /// of one of them is urgent ([`EscalationLane::Urgent`]) and takes the budget first, and a
    /// row held for a decision at high or critical with one of them always goes above the line
    /// ([`EscalationCandidate::rises_when_held`]). Every other reason is a doubt about the
    /// finding, not a danger.
    pub fn is_security_reason(self) -> bool {
        matches!(
            self,
            Self::UnauthenticatedReach
                | Self::AuthorizationBypass
                | Self::Injection
                | Self::SecretExposure
                | Self::CrossTenant
                | Self::DataLoss
        )
    }

    /// The reasons that may exceed the budget by default (D5): the severe reasons (unauthenticated
    /// reach, secret exposure, data loss, cross-tenant access, authorization bypass and
    /// injection, each at critical or high) and `evidence_unverified`, because the release gate
    /// refuses that row without a decision anyway.
    pub fn default_over_budget_set() -> Vec<EscalationReason> {
        vec![
            Self::UnauthenticatedReach,
            Self::SecretExposure,
            Self::DataLoss,
            Self::CrossTenant,
            Self::AuthorizationBypass,
            Self::Injection,
            Self::EvidenceUnverified,
        ]
    }

    /// Whether a candidate with this reason and severity may go over the budget under the
    /// project's `allowed` set: the reason must be in the set and the severity critical or high, a
    /// major problem (#1133: a high goes past the budget the way a critical does; R-3 once held
    /// unauthenticated reach at high inside the budget).
    /// `evidence_unverified` is always allowed, at any severity, whatever the stored set says: the
    /// release gate refuses that row without a decision, and a project file written before the
    /// settings route refused such a set can still hold one.
    pub fn may_exceed_budget(self, severity: &str, allowed: &[EscalationReason]) -> bool {
        if self == Self::EvidenceUnverified {
            return true;
        }
        let major =
            severity.eq_ignore_ascii_case("critical") || severity.eq_ignore_ascii_case("high");
        allowed.contains(&self) && major
    }
}

/// Why a site does not belong with the rest of its sub-group (design 4.3 and 8). The grouping
/// pass writes `different_object`; stage 1 writes `severity_raise_held`; the wording stages'
/// review flags map onto `precondition_added`, `unverified_name`, `fix_ungrounded`,
/// `contradiction` and `methodology_leak` (a flag only, never a hold); the group reviewer may
/// write any of them. An outlier never escalates a site on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutlierReason {
    SeverityRaiseHeld,
    DifferentObject,
    DifferentConstruct,
    OnlySiteInFile,
    Stage2Outlier,
    PreconditionAdded,
    UnverifiedName,
    FixUngrounded,
    Contradiction,
    EvidenceUnverified,
    InTestCode,
    CouldBeIntentional,
    /// The tool's own name or process shows in client text. Wording, a flag only (A8).
    MethodologyLeak,
}

impl OutlierReason {
    /// Every reason.
    pub const ALL: [OutlierReason; 13] = [
        Self::SeverityRaiseHeld,
        Self::DifferentObject,
        Self::DifferentConstruct,
        Self::OnlySiteInFile,
        Self::Stage2Outlier,
        Self::PreconditionAdded,
        Self::UnverifiedName,
        Self::FixUngrounded,
        Self::Contradiction,
        Self::EvidenceUnverified,
        Self::InTestCode,
        Self::CouldBeIntentional,
        Self::MethodologyLeak,
    ];

    /// The wire name (`severity_raise_held`).
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SeverityRaiseHeld => "severity_raise_held",
            Self::DifferentObject => "different_object",
            Self::DifferentConstruct => "different_construct",
            Self::OnlySiteInFile => "only_site_in_file",
            Self::Stage2Outlier => "stage2_outlier",
            Self::PreconditionAdded => "precondition_added",
            Self::UnverifiedName => "unverified_name",
            Self::FixUngrounded => "fix_ungrounded",
            Self::Contradiction => "contradiction",
            Self::EvidenceUnverified => "evidence_unverified",
            Self::InTestCode => "in_test_code",
            Self::CouldBeIntentional => "could_be_intentional",
            Self::MethodologyLeak => "methodology_leak",
        }
    }

    /// The reason in words, as the review screens say it (`different construct`).
    pub fn phrase(self) -> &'static str {
        match self {
            Self::SeverityRaiseHeld => "severity raise held",
            Self::DifferentObject => "different object",
            Self::DifferentConstruct => "different construct",
            Self::OnlySiteInFile => "only site in file",
            Self::Stage2Outlier => "outlier in group",
            Self::PreconditionAdded => "precondition added",
            Self::UnverifiedName => "unverified name",
            Self::FixUngrounded => "fix not grounded",
            Self::Contradiction => "contradiction",
            Self::EvidenceUnverified => "evidence unverified",
            Self::InTestCode => "in test code",
            Self::CouldBeIntentional => "could be intentional",
            Self::MethodologyLeak => "wording flag",
        }
    }

    /// The reason named `name`, when it is one of the closed list.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == name.trim())
    }

    /// Whether the reason says the site's CAUSE differs from the rest of its group (as opposed to
    /// a wording or evidence flag on a site that shares the cause). A summary has to name the
    /// sites of these reasons (A9).
    pub fn differs_in_cause(self) -> bool {
        matches!(
            self,
            Self::DifferentObject
                | Self::DifferentConstruct
                | Self::OnlySiteInFile
                | Self::Stage2Outlier
        )
    }
}

// ── The budget ────────────────────────────────────────────────────────────────────────────

/// How many escalations a run may put in the architect's queue, and what came of it (4.4).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EscalationBudget {
    /// Escalations per 1,000 counted lines. Project setting, default 1.0.
    pub rate_per_kloc: f32,
    /// The fewest escalations a run may carry, so a small fixture still escalates something.
    pub floor: usize,
    /// The lines of code the scan counted (`ScanReport::code_lines`).
    pub counted_lines: usize,
    /// `max(floor, ceil(counted_lines / 1000 * rate_per_kloc))`.
    pub budget: usize,
    /// Candidates marked escalated: the first `budget` plus the ones over budget.
    pub escalated: usize,
    /// `escalated - budget` when positive.
    pub over_budget: usize,
    /// Candidates in all, above and below the line.
    pub candidates: usize,
}

/// The default `escalation_rate_per_kloc`.
pub const DEFAULT_ESCALATION_RATE_PER_KLOC: f32 = 1.0;
/// The default `escalation_floor`.
pub const DEFAULT_ESCALATION_FLOOR: usize = 20;

impl Default for EscalationBudget {
    fn default() -> Self {
        Self::compute(
            DEFAULT_ESCALATION_RATE_PER_KLOC,
            DEFAULT_ESCALATION_FLOOR,
            0,
        )
    }
}

impl EscalationBudget {
    /// `max(floor, ceil(counted_lines / 1000 * rate))`, with no escalations placed yet. The rate
    /// is taken to three decimal places and the arithmetic is on whole numbers, so 0.3 per 1,000
    /// lines of 10,000 lines is exactly 3 and never 4.
    pub fn compute(rate_per_kloc: f32, floor: usize, counted_lines: usize) -> Self {
        let rate_milli = (f64::from(rate_per_kloc.max(0.0)) * 1000.0).round() as u128;
        let by_rate = (counted_lines as u128 * rate_milli).div_ceil(1_000_000) as usize;
        Self {
            rate_per_kloc,
            floor,
            counted_lines,
            budget: floor.max(by_rate),
            escalated: 0,
            over_budget: 0,
            candidates: 0,
        }
    }
}

/// The two lists a slot of the escalation line can be on (danger before doubt). Both are the
/// operator's: the review screens draw them apart, and no client file names the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationLane {
    /// A danger: at least one row at the site carries a security reason
    /// ([`EscalationReason::is_security_reason`]). These slots take the budget first.
    #[default]
    Urgent,
    /// Only a doubt: every row at the site was escalated for a doubt about the finding
    /// (conflicting verdicts, unverified evidence, a rule misfit and the like). Such a slot takes
    /// what the urgent slots leave of the budget, and goes past it only for a reason that may.
    /// The review screens list it under [`PossibleFalsePositive::TERM`].
    Doubt,
}

impl EscalationLane {
    /// True for [`Self::Urgent`] (serde leaves the default off the wire).
    pub fn is_urgent(&self) -> bool {
        *self == Self::Urgent
    }

    /// The list of one slot (the rows at one site): urgent when any row carries a security
    /// reason, the doubt list when none does.
    pub fn of_slot<'a>(members: impl IntoIterator<Item = &'a EscalationCandidate>) -> Self {
        if members.into_iter().any(|c| c.reason.is_security_reason()) {
            Self::Urgent
        } else {
            Self::Doubt
        }
    }
}

/// Where a site stands against the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EscalationState {
    /// The group reviewer did not want to escalate this site.
    #[default]
    NotACandidate,
    /// Wanted, but past the budget: kept below the line, visible, one click to raise.
    BelowTheLine,
    /// In the architect's queue.
    Escalated,
}

/// One site the group reviewer (or the engine, for unverified evidence) wanted to escalate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EscalationCandidate {
    /// The site key.
    pub key: String,
    /// The node the site was reviewed under (a rule node).
    pub node_id: String,
    pub reason: EscalationReason,
    /// The row's own severity (stage 1's, as the row shows it) when it was ranked.
    pub severity: String,
    /// The group reviewer's severity for the row when it disagreed with stage 1 (capped by the
    /// convention-rule rule). It orders the candidate and decides over-budget eligibility, and
    /// is shown as the disagreement; it never replaces the row's displayed or exported severity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage2_severity: Option<String>,
    /// The group reviewer's own rank inside its node (1 is first).
    pub stage2_rank: u32,
    /// The position over every node, 1-based; the order [`re_mark`] reads the line in.
    pub global_rank: u32,
    /// The slot of the budget this candidate sits in, 1-based (R-1). Rows at one site (the same
    /// repo, path and line) share one slot whatever their rules, so the budget counts sites and
    /// not rows. 0 is a candidate stored before slots existed: it is a slot of its own.
    #[serde(default)]
    pub slot: u32,
    pub escalated: bool,
    /// Set when the candidate is escalated past the budget: the reason it may be.
    pub over_budget_reason: Option<EscalationReason>,
    /// The group reviewer's one-line reason in the architect's words.
    pub why: String,
    /// The row is held for a decision as the line is marked: the report's held bucket holds it at
    /// the seal (the engine doubted its severity, evidence or text, the reviewer put it back, it
    /// is an AI finding no rule grounds at medium or higher, or it is an action row missing a
    /// fix). Written from the row each time the line is marked, never by a model. A candidate saved before the field existed reads false until its line is marked
    /// again, which every load does.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub held: bool,
    /// The list the candidate's slot is on ([`EscalationLane`]), the same for every row of the
    /// slot. Written with the line. A candidate saved before the field existed reads urgent until
    /// its line is marked again.
    #[serde(default, skip_serializing_if = "EscalationLane::is_urgent")]
    pub lane: EscalationLane,
}

/// 3 critical, 2 high, 1 medium, 0 anything else.
fn severity_weight(severity: &str) -> u8 {
    match severity.to_ascii_lowercase().as_str() {
        "critical" => 3,
        "high" => 2,
        "medium" => 1,
        _ => 0,
    }
}

impl EscalationCandidate {
    /// The severity this candidate is ordered and budgeted by: the higher of the row's own and
    /// the group reviewer's (R-4). The displayed severity is never this value.
    pub fn ordering_severity(&self) -> &str {
        match &self.stage2_severity {
            Some(s2) if severity_weight(s2) > severity_weight(&self.severity) => s2,
            _ => &self.severity,
        }
    }

    /// The security reason this candidate goes above the line for whatever the budget and the
    /// project's over-budget set say: the row is held for a decision, its ordering severity is
    /// high or critical, and its reason is one of [`EscalationReason::is_security_reason`]. A
    /// held row that serious cannot wait below the line: the reviewer has to see it to decide
    /// it. Unauthenticated access is high by default, so high is enough for all six.
    pub fn rises_when_held(&self) -> Option<EscalationReason> {
        let serious = severity_weight(self.ordering_severity()) >= severity_weight("high");
        (self.held && serious && self.reason.is_security_reason()).then_some(self.reason)
    }

    /// The reason this candidate may go past the budget under `allowed`, when it may: its reason
    /// at its severity ([`EscalationReason::may_exceed_budget`]), or a serious held row
    /// ([`Self::rises_when_held`]).
    pub fn over_budget_reason_under(
        &self,
        allowed: &[EscalationReason],
    ) -> Option<EscalationReason> {
        if self
            .reason
            .may_exceed_budget(self.ordering_severity(), allowed)
        {
            return Some(self.reason);
        }
        self.rises_when_held()
    }

    /// Where this candidate stands against the line.
    pub fn state(&self) -> EscalationState {
        if self.escalated {
            EscalationState::Escalated
        } else {
            EscalationState::BelowTheLine
        }
    }
}

/// The slot a candidate at list position `position` sits in: its stored slot, or, for a candidate
/// stored before slots existed (slot 0), one of its own. The flag tells the two apart so a legacy
/// position can never collide with a stored slot number.
fn slot_id(c: &EscalationCandidate, position: usize) -> (bool, u32) {
    if c.slot == 0 {
        (false, position as u32)
    } else {
        (true, c.slot)
    }
}

/// How many slots (sites) `candidates` fill, and how many of those are escalated.
pub fn count_slots<'a>(
    candidates: impl IntoIterator<Item = &'a EscalationCandidate>,
) -> (usize, usize) {
    let mut seen: std::collections::HashMap<(bool, u32), bool> = std::collections::HashMap::new();
    for (position, c) in candidates.into_iter().enumerate() {
        let escalated = seen.entry(slot_id(c, position)).or_insert(false);
        *escalated |= c.escalated;
    }
    (seen.len(), seen.values().filter(|e| **e).count())
}

/// Mark the line again over stored candidates, with no model call. `candidates` are in
/// `global_rank` order. Danger before doubt: each slot (rows at one site share one, R-1) is on a
/// list ([`EscalationLane::of_slot`]), and the budget's slots go to the urgent slots first, then
/// to the doubt slots, each list in rank order, so a doubt never takes a slot a danger wants.
/// Past the budget only a slot with a candidate that may go over is escalated
/// ([`EscalationCandidate::over_budget_reason_under`]: its reason at its severity under
/// `allowed`, or a serious held row whatever `allowed` says), with its `over_budget_reason`
/// recorded on every row of the slot. Every candidate stays, in order, above or below the line.
/// The budget is recomputed from `rate_per_kloc`, `floor` and `counted_lines`, and its counts (in
/// slots) are rewritten.
pub fn re_mark(
    candidates: &mut [EscalationCandidate],
    budget: &mut EscalationBudget,
    allowed: &[EscalationReason],
) {
    let fresh = EscalationBudget::compute(budget.rate_per_kloc, budget.floor, budget.counted_lines);
    budget.budget = fresh.budget;
    // The slots in the order they first appear, each with its rows.
    let mut ordinal: std::collections::HashMap<(bool, u32), usize> =
        std::collections::HashMap::new();
    let mut slots: Vec<Vec<usize>> = Vec::new();
    for (position, c) in candidates.iter().enumerate() {
        let at = *ordinal.entry(slot_id(c, position)).or_insert_with(|| {
            slots.push(Vec::new());
            slots.len() - 1
        });
        slots[at].push(position);
    }
    let lanes: Vec<EscalationLane> = slots
        .iter()
        .map(|members| EscalationLane::of_slot(members.iter().map(|&m| &candidates[m])))
        .collect();
    let mut escalated = 0usize;
    let mut in_budget = 0usize;
    for lane in [EscalationLane::Urgent, EscalationLane::Doubt] {
        for (members, _) in slots.iter().zip(&lanes).filter(|(_, l)| **l == lane) {
            let (is_escalated, over) = if in_budget < budget.budget {
                in_budget += 1;
                (true, None)
            } else {
                let allowed_by = members
                    .iter()
                    .find_map(|&m| candidates[m].over_budget_reason_under(allowed));
                (allowed_by.is_some(), allowed_by)
            };
            for &m in members {
                candidates[m].escalated = is_escalated;
                candidates[m].over_budget_reason = over;
                candidates[m].lane = lane;
            }
            escalated += usize::from(is_escalated);
        }
    }
    budget.escalated = escalated;
    budget.over_budget = escalated.saturating_sub(budget.budget);
    budget.candidates = slots.len();
}

// ── The columns stage 2 writes on a site row (design A5) ─────────────────────────────────

/// Which of stage 1's answers the group reviewer disagrees with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DisagreementField {
    Severity,
    Real,
}

impl DisagreementField {
    /// The wire name.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Severity => "severity",
            Self::Real => "real",
        }
    }

    /// The field named `name`.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim() {
            "severity" => Some(Self::Severity),
            "real" => Some(Self::Real),
            _ => None,
        }
    }
}

/// The group reviewer's recorded disagreement with stage 1 about one site. Stored beside stage 1's
/// answer and never over it: `stage1` is read from the row, `mine` is what the group reviewer said.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stage2Disagreement {
    pub field: DisagreementField,
    /// Stage 1's value, taken from the row.
    pub stage1: String,
    /// The group reviewer's value.
    pub mine: String,
    /// Why, in the architect's words.
    pub why: String,
}

/// Everything the group reviewer says about one site, as columns on the site's row (A5). Each
/// field of the stage 2 reply has its home here or in the node's summary; a field with no home
/// is not in the reply schema.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SiteReview {
    /// Why the site is a candidate for the architect's queue, when it is one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escalation_reason: Option<EscalationReason>,
    /// The group reviewer's one-line reason for the escalation.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub escalation_why: String,
    /// The group reviewer's own rank inside its node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stage2_rank: Option<u32>,
    /// The position among every candidate of the run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub global_rank: Option<u32>,
    /// Escalated, below the line, or not a candidate.
    #[serde(default)]
    pub escalation_state: EscalationState,
    /// Set when the site is escalated past the budget: the reason it may be.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over_budget_reason: Option<EscalationReason>,
    /// The reason the group reviewer gave for the site not belonging with the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outlier_reason: Option<OutlierReason>,
    /// The group reviewer's one-line reason for the outlier mark.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub outlier_why: String,
    /// The label of the sub-group the group reviewer placed the site in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subgroup_label: String,
    /// The shared cause of that sub-group.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub subgroup_cause: String,
    /// The group reviewer's disagreements with stage 1 about this site: at most one per field
    /// (`severity`, `real`). Stage 1's own answers on the row are never changed by them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stage2_disagreement: Vec<Stage2Disagreement>,
}

impl SiteReview {
    /// True for a row the group reviewer has said nothing about. Serde leaves such a column off.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Write the escalation columns from a ranked candidate.
    pub fn set_escalation(&mut self, c: &EscalationCandidate) {
        self.escalation_reason = Some(c.reason);
        self.escalation_why.clone_from(&c.why);
        self.stage2_rank = Some(c.stage2_rank);
        self.global_rank = Some(c.global_rank);
        self.escalation_state = c.state();
        self.over_budget_reason = c.over_budget_reason;
    }

    /// Clear the escalation columns (the site is not a candidate).
    pub fn clear_escalation(&mut self) {
        self.escalation_reason = None;
        self.escalation_why.clear();
        self.stage2_rank = None;
        self.global_rank = None;
        self.escalation_state = EscalationState::NotACandidate;
        self.over_budget_reason = None;
    }
}

// ── Possible false positive (an operator review aid) ──────────────────────────────────────

/// Why the engine itself doubts a row. A closed set: the server works each reason out from data
/// the run already holds, with no model call, and the review UI and the internal exports read the
/// enum, never text.
///
/// A reason is a flag for the operator and nothing else. It never hides, drops, merges or lowers
/// a row, and it changes no severity, kind, escalation or decision: a flagged row stays a problem
/// until the operator rules it out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FpReason {
    /// The group reviewer marked the row an outlier for being a different object or an intended
    /// pattern, or disagreed with it downward (a lower severity, or not real).
    GroupReviewerDoubt,
    /// Calibration left the row waiting for a reviewer, or its confidence is not high.
    CalibrationDoubt,
    /// The row is in test code only, and its rule is not a secret rule (a real secret committed in
    /// a test is still a real secret).
    TestCodeOnly,
    /// The model judged the row a departure from a convention the codebase follows (a
    /// `Deviation`) and rated it medium or higher. A deterministic check's Defect never carries it.
    ConventionRuleAtMediumOrHigher,
    /// The quoted code was not found near the cited line of the file.
    EvidenceNotFound,
    /// The severity comes only from the rule's minimum, above what both reviewers rated.
    SeverityFromRuleMinimum,
    /// Only the model reported the row, no deterministic row is at the same place, and its
    /// confidence is not high.
    ModelOnly,
    /// The agent finder that reported the row marked it unsure: the model's own doubt.
    FinderUnsure,
}

impl FpReason {
    /// Every reason, in the order a row lists them.
    pub const ALL: [FpReason; 8] = [
        Self::GroupReviewerDoubt,
        Self::CalibrationDoubt,
        Self::TestCodeOnly,
        Self::ConventionRuleAtMediumOrHigher,
        Self::EvidenceNotFound,
        Self::SeverityFromRuleMinimum,
        Self::ModelOnly,
        Self::FinderUnsure,
    ];

    /// The wire name (`group_reviewer_doubt`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GroupReviewerDoubt => "group_reviewer_doubt",
            Self::CalibrationDoubt => "calibration_doubt",
            Self::TestCodeOnly => "test_code_only",
            Self::ConventionRuleAtMediumOrHigher => "convention_rule_at_medium_or_higher",
            Self::EvidenceNotFound => "evidence_not_found",
            Self::SeverityFromRuleMinimum => "severity_from_rule_minimum",
            Self::ModelOnly => "model_only",
            Self::FinderUnsure => "finder_unsure",
        }
    }

    /// The reason named `name`, when it is one of the closed list.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|r| r.as_str() == name.trim())
    }

    /// The reason's short name: its Glossary term, and its label in the review UI.
    pub const fn label(self) -> &'static str {
        match self {
            Self::GroupReviewerDoubt => "Group reviewer doubts it",
            Self::CalibrationDoubt => "Calibration unsure",
            Self::TestCodeOnly => "Test code only",
            Self::ConventionRuleAtMediumOrHigher => "Convention rule at medium or higher",
            Self::EvidenceNotFound => "Evidence not found",
            Self::SeverityFromRuleMinimum => "Severity from the rule minimum",
            Self::ModelOnly => "Model only",
            Self::FinderUnsure => "Finder unsure",
        }
    }

    /// The reason as one plain sentence: its Glossary meaning, and the review UI's hover text.
    pub const fn sentence(self) -> &'static str {
        match self {
            Self::GroupReviewerDoubt => {
                "The group reviewer marked it a different object or an intended pattern, or \
                 rated it lower than the row shows."
            }
            Self::CalibrationDoubt => {
                "Calibration was not sure it is real: it left the row waiting for a reviewer or \
                 gave it low confidence."
            }
            Self::TestCodeOnly => {
                "It is in test code only. A secret committed in a test and a fault of a rule \
                 about tests are never flagged for this."
            }
            Self::ConventionRuleAtMediumOrHigher => {
                "The model judged that it departs from a convention the codebase follows, and \
                 rated it medium or higher. A row from a deterministic check never carries this \
                 reason."
            }
            Self::EvidenceNotFound => {
                "The quoted code could not be found near the cited line of the file."
            }
            Self::SeverityFromRuleMinimum => {
                "Its severity comes only from the rule's minimum, above what both reviewers rated."
            }
            Self::ModelOnly => {
                "Only the model reported it and no deterministic check found the same place. Its \
                 confidence is low."
            }
            Self::FinderUnsure => {
                "The model that found it said it was not sure the problem is real."
            }
        }
    }
}

/// The engine's reasons to doubt one row, for the operator to look at first. Present on a row
/// only when it has at least one reason; the reasons are sorted and without repeats, so the same
/// row always carries the same value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PossibleFalsePositive {
    pub reasons: Vec<FpReason>,
    /// The row's own sentence for a reason, where one exists (the finder's `unsure_why`, the
    /// group reviewer's own `why`). Operator only, like the flag. Empty for a row with none.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub specifics: std::collections::BTreeMap<FpReason, String>,
}

impl PossibleFalsePositive {
    /// The flag's name, everywhere a person reads it.
    pub const TERM: &'static str = "Possible false positive";

    /// The flag for `reasons`, or `None` when there are none.
    pub fn from_reasons(mut reasons: Vec<FpReason>) -> Option<Self> {
        reasons.sort();
        reasons.dedup();
        (!reasons.is_empty()).then_some(Self {
            reasons,
            specifics: std::collections::BTreeMap::new(),
        })
    }

    /// The flag with the row's own sentences; a blank one is left out.
    #[must_use]
    pub fn with_specifics(
        mut self,
        specifics: impl IntoIterator<Item = (FpReason, String)>,
    ) -> Self {
        for (reason, text) in specifics {
            let text = text.trim();
            if !text.is_empty() && self.reasons.contains(&reason) {
                self.specifics.insert(reason, text.to_string());
            }
        }
        self
    }

    /// A reason's standard sentence, then the row's own sentence when it has one.
    pub fn sentence_of(&self, reason: FpReason) -> String {
        match self.specifics.get(&reason) {
            Some(own) => format!("{} {own}", reason.sentence()),
            None => reason.sentence().to_string(),
        }
    }

    /// Every reason as its sentence, one after another.
    pub fn sentences(&self) -> String {
        self.reasons
            .iter()
            .map(|r| self.sentence_of(*r))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

// ── How a row was reviewed (design 3B item 3) ─────────────────────────────────────────────

/// How closely a row was reviewed. A closed set, written on every row of every export, so the
/// claim "this row was reviewed" is true row by row and never a rate.
///
/// The server computes it in ONE place, the reviewer overlay (`apply_overlay`), and nowhere else.
/// Every exporter reads it from the reviewed report; none works it out itself.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ReviewLevel {
    /// The reviewer looked at this site: a site-scope decision, an edit, or a decision on an
    /// escalated site.
    PersonallyReviewed,
    /// The reviewer decided the pattern (the tree node with this id) and the site inherited the
    /// decision.
    ReviewedAsPattern(String),
    /// Nobody has decided it; the engine's evidence check passed.
    EngineVerified,
}

/// The wire name of [`ReviewLevel::PersonallyReviewed`].
pub const PERSONALLY_REVIEWED: &str = "personally_reviewed";
/// The wire prefix of [`ReviewLevel::ReviewedAsPattern`]; the node id follows the colon.
pub const REVIEWED_AS_PATTERN_PREFIX: &str = "reviewed_as_pattern:";
/// The wire name of [`ReviewLevel::EngineVerified`].
pub const ENGINE_VERIFIED: &str = "engine_verified";

impl ReviewLevel {
    /// The wire form: `personally_reviewed`, `reviewed_as_pattern:<node_id>` or
    /// `engine_verified`.
    pub fn as_wire(&self) -> String {
        match self {
            Self::PersonallyReviewed => PERSONALLY_REVIEWED.to_string(),
            Self::ReviewedAsPattern(node) => format!("{REVIEWED_AS_PATTERN_PREFIX}{node}"),
            Self::EngineVerified => ENGINE_VERIFIED.to_string(),
        }
    }

    /// The level named by `wire`, or `None` for anything else.
    pub fn parse(wire: &str) -> Option<Self> {
        match wire {
            PERSONALLY_REVIEWED => Some(Self::PersonallyReviewed),
            ENGINE_VERIFIED => Some(Self::EngineVerified),
            other => other
                .strip_prefix(REVIEWED_AS_PATTERN_PREFIX)
                .filter(|node| !node.is_empty())
                .map(|node| Self::ReviewedAsPattern(node.to_string())),
        }
    }
}

impl Serialize for ReviewLevel {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.as_wire())
    }
}

impl<'de> Deserialize<'de> for ReviewLevel {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = String::deserialize(deserializer)?;
        Self::parse(&wire)
            .ok_or_else(|| serde::de::Error::custom(format!("not a review level: {wire}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cand(key: &str, reason: EscalationReason, severity: &str, rank: u32) -> EscalationCandidate {
        EscalationCandidate {
            key: key.to_string(),
            node_id: "rule:R".to_string(),
            reason,
            severity: severity.to_string(),
            stage2_severity: None,
            stage2_rank: 1,
            global_rank: rank,
            slot: 0,
            escalated: false,
            over_budget_reason: None,
            why: String::new(),
            held: false,
            lane: EscalationLane::Urgent,
        }
    }

    #[test]
    fn budget_is_ceil_lines_over_1000_times_rate_with_a_floor() {
        // 300,000 lines at 1.0 per 1,000 is 300.
        assert_eq!(EscalationBudget::compute(1.0, 20, 300_000).budget, 300);
        // A partial thousand rounds up.
        assert_eq!(EscalationBudget::compute(1.0, 20, 300_001).budget, 301);
        // The floor holds a small repo up.
        assert_eq!(EscalationBudget::compute(1.0, 20, 4_000).budget, 20);
        // The rate scales it, and 0.3 of 10 thousand is 3 and not 4 (no float drift).
        assert_eq!(EscalationBudget::compute(0.3, 0, 10_000).budget, 3);
        assert_eq!(EscalationBudget::compute(2.5, 20, 100_000).budget, 250);
        // The floor wins over a rate of zero.
        assert_eq!(EscalationBudget::compute(0.0, 7, 100_000).budget, 7);
    }

    #[test]
    fn the_false_positive_reasons_are_closed_and_round_trip() {
        let mut names = std::collections::HashSet::new();
        for r in FpReason::ALL {
            assert_eq!(FpReason::parse(r.as_str()), Some(r));
            let wire = serde_json::to_value(r).expect("serialises");
            assert_eq!(wire, serde_json::Value::String(r.as_str().to_string()));
            assert!(names.insert(r.as_str()), "{r:?} shares a wire name");
        }
        assert_eq!(FpReason::parse("outlier"), None);
        // ALL is in the derived order, so a sorted flag lists reasons in ALL's order.
        let mut sorted = FpReason::ALL;
        sorted.sort();
        assert_eq!(sorted, FpReason::ALL);
    }

    #[test]
    fn every_false_positive_reason_has_a_plain_label_and_sentence() {
        let mut labels = std::collections::HashSet::new();
        for r in FpReason::ALL {
            let (label, sentence) = (r.label(), r.sentence());
            assert!(labels.insert(label), "{label:?} is used twice");
            assert!(sentence.ends_with('.'), "{sentence:?}");
            for text in [label, sentence] {
                assert!(
                    !text.contains(['\u{2014}', '\u{2013}']),
                    "{text:?} carries a dash"
                );
                // A serial comma: a list of three or more whose last item follows ", and" or
                // ", or", so another comma comes earlier in the same clause.
                for clause in text.split(['.', ':']) {
                    for joint in [", and ", ", or "] {
                        if let Some(at) = clause.find(joint) {
                            assert!(!clause[..at].contains(','), "{text:?} has a serial comma");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_flag_needs_a_reason_and_keeps_each_once_in_order() {
        assert_eq!(PossibleFalsePositive::from_reasons(Vec::new()), None);
        let flag = PossibleFalsePositive::from_reasons(vec![
            FpReason::ModelOnly,
            FpReason::GroupReviewerDoubt,
            FpReason::ModelOnly,
        ])
        .expect("a flag");
        assert_eq!(
            flag.reasons,
            vec![FpReason::GroupReviewerDoubt, FpReason::ModelOnly]
        );
        let wire = serde_json::to_string(&flag).expect("serialises");
        assert_eq!(wire, r#"{"reasons":["group_reviewer_doubt","model_only"]}"#);
        assert_eq!(
            flag.sentences(),
            format!(
                "{} {}",
                FpReason::GroupReviewerDoubt.sentence(),
                FpReason::ModelOnly.sentence()
            )
        );
    }

    #[test]
    fn the_reason_list_is_closed_and_ranked() {
        assert_eq!(EscalationReason::ALL.len(), 12);
        for (i, r) in EscalationReason::ALL.iter().enumerate() {
            assert_eq!(r.rank() as usize, i);
            assert_eq!(EscalationReason::parse(r.as_str()), Some(*r));
            assert_eq!(
                serde_json::to_value(r).unwrap(),
                serde_json::Value::String(r.as_str().to_string())
            );
        }
        assert_eq!(EscalationReason::parse("because_i_said_so"), None);
        assert!(
            EscalationReason::UnauthenticatedReach.rank() < EscalationReason::NeedsMoreCode.rank()
        );
        // R-3: the two severe reasons added to the list sit with the severe ones, ahead of the
        // reasons about the reviewers and the rule.
        for added in [
            EscalationReason::AuthorizationBypass,
            EscalationReason::Injection,
        ] {
            assert!(added.rank() > EscalationReason::CrossTenant.rank());
            assert!(added.rank() < EscalationReason::ConflictingVerdicts.rank());
        }
        assert_eq!(
            EscalationReason::parse("authorization_bypass"),
            Some(EscalationReason::AuthorizationBypass)
        );
        assert_eq!(
            EscalationReason::parse("injection"),
            Some(EscalationReason::Injection)
        );
    }

    #[test]
    fn the_outlier_list_includes_the_methodology_leak() {
        assert_eq!(OutlierReason::ALL.len(), 13);
        assert_eq!(
            OutlierReason::parse("methodology_leak"),
            Some(OutlierReason::MethodologyLeak)
        );
        for r in OutlierReason::ALL {
            assert_eq!(OutlierReason::parse(r.as_str()), Some(r));
            assert_eq!(
                serde_json::to_value(r).unwrap(),
                serde_json::Value::String(r.as_str().to_string())
            );
        }
    }

    #[test]
    fn only_the_severe_reasons_and_unverified_evidence_may_exceed_the_budget() {
        let set = EscalationReason::default_over_budget_set();
        // Secret exposure, data loss, cross-tenant access, authorization bypass and injection go
        // past the budget at high as well as critical.
        for reason in [
            EscalationReason::SecretExposure,
            EscalationReason::DataLoss,
            EscalationReason::CrossTenant,
            EscalationReason::AuthorizationBypass,
            EscalationReason::Injection,
        ] {
            assert!(reason.may_exceed_budget("critical", &set), "{reason:?}");
            assert!(reason.may_exceed_budget("high", &set), "{reason:?}");
            assert!(!reason.may_exceed_budget("medium", &set), "{reason:?}");
            assert!(!reason.may_exceed_budget("critical", &[]), "{reason:?}");
        }
        // #1133: a high goes past the budget the way a critical does, so unauthenticated reach
        // does at high too.
        assert!(EscalationReason::UnauthenticatedReach.may_exceed_budget("critical", &set));
        assert!(EscalationReason::UnauthenticatedReach.may_exceed_budget("high", &set));
        assert!(EscalationReason::EvidenceUnverified.may_exceed_budget("low", &set));
        assert!(!EscalationReason::ConflictingVerdicts.may_exceed_budget("critical", &set));
        // A project can narrow the set.
        assert!(!EscalationReason::SecretExposure.may_exceed_budget("critical", &[]));
    }

    #[test]
    fn unverified_evidence_may_exceed_the_budget_whatever_the_stored_set_says() {
        // A project file written before the settings route refused such a set can hold an
        // over-budget set without it (serde fills a default only for a missing key). The release
        // gate refuses the row without a decision, so it is escalated all the same.
        for stored in [vec![], vec![EscalationReason::SecretExposure]] {
            assert!(EscalationReason::EvidenceUnverified.may_exceed_budget("low", &stored));
            assert!(
                !EscalationReason::SecretExposure.may_exceed_budget("medium", &stored),
                "the other reasons still obey the set and their severity"
            );
            assert!(
                !EscalationReason::SecretExposure.may_exceed_budget("critical", &[]),
                "and a set that leaves a reason out keeps it inside the budget"
            );
        }
        let mut line = EscalationBudget::compute(1.0, 1, 1000);
        let candidate = |reason| EscalationCandidate {
            key: String::new(),
            node_id: String::new(),
            reason,
            severity: "low".to_string(),
            stage2_severity: None,
            stage2_rank: 1,
            global_rank: 1,
            slot: 0,
            escalated: false,
            over_budget_reason: None,
            why: String::new(),
            held: false,
            lane: EscalationLane::Urgent,
        };
        let mut candidates = vec![
            candidate(EscalationReason::OutlierInGroup),
            candidate(EscalationReason::EvidenceUnverified),
        ];
        re_mark(&mut candidates, &mut line, &[]);
        assert!(candidates[0].escalated, "inside the budget");
        assert!(
            candidates[1].escalated,
            "over the budget, kept by unverified evidence"
        );
        assert_eq!(
            candidates[1].over_budget_reason,
            Some(EscalationReason::EvidenceUnverified)
        );
    }

    /// #1133: a major problem is one rated critical or high, and a high goes past the budget for
    /// every reason a critical does. A reason that keeps a critical inside the budget keeps a high
    /// there too, and a medium still has to win a slot.
    #[test]
    fn a_high_goes_past_the_budget_for_every_reason_a_critical_does() {
        let set = EscalationReason::default_over_budget_set();
        for reason in EscalationReason::ALL {
            assert_eq!(
                reason.may_exceed_budget("high", &set),
                reason.may_exceed_budget("critical", &set),
                "{reason:?}"
            );
        }
        // A high with unauthenticated reach, the one reason that is not severe at high, takes no
        // slot of the budget and still goes past it.
        let mut candidates = vec![
            cand("a", EscalationReason::SecretExposure, "critical", 1),
            cand("b", EscalationReason::UnauthenticatedReach, "high", 2),
            cand("c", EscalationReason::UnauthenticatedReach, "medium", 3),
        ];
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(&mut candidates, &mut budget, &set);
        assert!(candidates[0].escalated, "inside the budget");
        assert!(candidates[1].escalated, "a high goes past the budget");
        assert_eq!(
            candidates[1].over_budget_reason,
            Some(EscalationReason::UnauthenticatedReach)
        );
        assert!(!candidates[2].escalated, "a medium stays below the line");
    }

    #[test]
    fn re_mark_escalates_the_first_budget_and_the_d5_reasons_past_it() {
        let mut candidates = vec![
            cand("a", EscalationReason::UnauthenticatedReach, "critical", 1),
            cand("b", EscalationReason::SecretExposure, "high", 2),
            cand("c", EscalationReason::SecretExposure, "critical", 3),
            cand("d", EscalationReason::ConflictingVerdicts, "critical", 4),
            cand("e", EscalationReason::EvidenceUnverified, "low", 5),
            cand("f", EscalationReason::RuleMisfit, "low", 6),
        ];
        let mut budget = EscalationBudget::compute(1.0, 2, 0);
        re_mark(
            &mut candidates,
            &mut budget,
            &EscalationReason::default_over_budget_set(),
        );
        let escalated: Vec<&str> = candidates
            .iter()
            .filter(|c| c.escalated)
            .map(|c| c.key.as_str())
            .collect();
        // a and b inside the budget of 2; c (critical secret) and e (unverified) over it.
        assert_eq!(escalated, vec!["a", "b", "c", "e"]);
        assert_eq!(candidates[0].over_budget_reason, None);
        assert_eq!(candidates[1].over_budget_reason, None);
        assert_eq!(
            candidates[2].over_budget_reason,
            Some(EscalationReason::SecretExposure)
        );
        assert_eq!(
            candidates[4].over_budget_reason,
            Some(EscalationReason::EvidenceUnverified)
        );
        // d (a critical disagreement) and f stay below the line, visible.
        assert!(!candidates[3].escalated && !candidates[5].escalated);
        assert_eq!(budget.budget, 2);
        assert_eq!(budget.escalated, 4);
        assert_eq!(budget.over_budget, 2);
        assert_eq!(budget.candidates, 6);
    }

    #[test]
    fn re_mark_counts_slots_and_lets_a_site_share_one() {
        // Two rows at slot 1, one at slot 2, one at slot 3. A budget of 2 slots escalates the
        // three rows of slots 1 and 2; slot 3 is past it, and one of its rows may exceed.
        let mut candidates = vec![
            cand("a", EscalationReason::UnauthenticatedReach, "high", 1),
            cand("b", EscalationReason::SecretExposure, "high", 2),
            cand("c", EscalationReason::DataLoss, "high", 3),
            cand("d", EscalationReason::RuleMisfit, "high", 4),
            cand("e", EscalationReason::OutlierInGroup, "critical", 5),
        ];
        for (c, slot) in candidates.iter_mut().zip([1, 1, 2, 3, 3]) {
            c.slot = slot;
        }
        let mut budget = EscalationBudget::compute(1.0, 2, 0);
        re_mark(&mut candidates, &mut budget, &[]);
        let escalated: Vec<&str> = candidates
            .iter()
            .filter(|c| c.escalated)
            .map(|c| c.key.as_str())
            .collect();
        assert_eq!(escalated, vec!["a", "b", "c"]);
        assert_eq!(
            (budget.budget, budget.escalated, budget.candidates),
            (2, 2, 3)
        );
        assert_eq!(budget.over_budget, 0);
        // Move the data-loss row into slot 3 at critical: the whole slot goes over the budget,
        // every row of it marked.
        candidates[2].slot = 3;
        candidates[2].severity = "critical".to_string();
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(
            &mut candidates,
            &mut budget,
            &EscalationReason::default_over_budget_set(),
        );
        let over: Vec<(&str, Option<EscalationReason>)> = candidates
            .iter()
            .filter(|c| c.escalated && c.over_budget_reason.is_some())
            .map(|c| (c.key.as_str(), c.over_budget_reason))
            .collect();
        assert_eq!(
            over,
            vec![
                ("c", Some(EscalationReason::DataLoss)),
                ("d", Some(EscalationReason::DataLoss)),
                ("e", Some(EscalationReason::DataLoss)),
            ],
            "the slot is over budget as a whole and every row says why"
        );
        assert_eq!((budget.escalated, budget.over_budget), (2, 1));
    }

    #[test]
    fn re_mark_with_a_new_rate_moves_the_line_and_clears_the_old_marks() {
        let mut candidates = vec![
            cand("a", EscalationReason::ConflictingVerdicts, "high", 1),
            cand("b", EscalationReason::OutlierInGroup, "high", 2),
            cand("c", EscalationReason::RuleMisfit, "high", 3),
        ];
        let set = EscalationReason::default_over_budget_set();
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(&mut candidates, &mut budget, &set);
        assert_eq!(budget.escalated, 1);
        // Raise the line: the floor of 3 takes all three; lower it again and only one stays.
        let mut budget = EscalationBudget::compute(1.0, 3, 0);
        re_mark(&mut candidates, &mut budget, &set);
        assert!(candidates.iter().all(|c| c.escalated));
        assert_eq!(budget.over_budget, 0);
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(&mut candidates, &mut budget, &set);
        assert_eq!(candidates.iter().filter(|c| c.escalated).count(), 1);
        assert!(candidates[1..]
            .iter()
            .all(|c| c.over_budget_reason.is_none()));
    }

    /// The six reasons that say the site is dangerous, the closed list a held row rises on.
    const SECURITY_REASONS: [EscalationReason; 6] = [
        EscalationReason::UnauthenticatedReach,
        EscalationReason::AuthorizationBypass,
        EscalationReason::Injection,
        EscalationReason::SecretExposure,
        EscalationReason::CrossTenant,
        EscalationReason::DataLoss,
    ];

    #[test]
    fn the_security_reasons_are_the_six_dangers_and_every_other_reason_is_a_doubt() {
        for reason in EscalationReason::ALL {
            assert_eq!(
                reason.is_security_reason(),
                SECURITY_REASONS.contains(&reason),
                "{reason:?}"
            );
        }
    }

    /// A budget of one slot, taken by a critical secret exposure, then `row` in the next slot.
    fn full_budget_then(
        row: EscalationCandidate,
        allowed: &[EscalationReason],
    ) -> EscalationCandidate {
        let mut candidates = vec![
            cand("first", EscalationReason::SecretExposure, "critical", 1),
            row,
        ];
        candidates[1].global_rank = 2;
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(&mut candidates, &mut budget, allowed);
        assert!(
            candidates[0].escalated,
            "the first slot is inside the budget"
        );
        candidates.remove(1)
    }

    #[test]
    fn a_held_high_row_with_each_security_reason_rises_past_a_full_budget() {
        for reason in SECURITY_REASONS {
            for severity in ["high", "critical", "HIGH"] {
                // Whatever the project's over-budget set says: the empty set allows nothing else.
                for allowed in [EscalationReason::default_over_budget_set(), vec![]] {
                    let mut row = cand("held", reason, severity, 2);
                    row.held = true;
                    let row = full_budget_then(row, &allowed);
                    assert!(
                        row.escalated,
                        "a held {severity} row with {reason:?} rises (allowed {allowed:?})"
                    );
                    assert_eq!(
                        row.over_budget_reason,
                        Some(reason),
                        "{reason:?} {severity}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_held_row_rises_on_the_group_reviewers_higher_severity_too() {
        let mut row = cand("held", EscalationReason::UnauthenticatedReach, "medium", 2);
        row.held = true;
        row.stage2_severity = Some("high".to_string());
        assert!(full_budget_then(row, &[]).escalated);
    }

    #[test]
    fn a_held_row_without_a_security_reason_or_below_high_stays_below_the_line() {
        let set = EscalationReason::default_over_budget_set();
        for reason in EscalationReason::ALL {
            if SECURITY_REASONS.contains(&reason) || reason == EscalationReason::EvidenceUnverified
            {
                continue;
            }
            for severity in ["high", "critical"] {
                let mut row = cand("held", reason, severity, 2);
                row.held = true;
                let row = full_budget_then(row, &set);
                assert!(
                    !row.escalated,
                    "a held {severity} {reason:?} row does not rise"
                );
                assert_eq!(row.over_budget_reason, None);
            }
        }
        for severity in ["medium", "low", "info"] {
            let mut row = cand("held", EscalationReason::UnauthenticatedReach, severity, 2);
            row.held = true;
            assert!(
                !full_budget_then(row, &set).escalated,
                "a held {severity} row does not rise"
            );
        }
        // Not held, a high unauthenticated reach the operator took out of the set still has to win
        // a slot: only the set lets an open row past the budget. (In the set, a high goes past it
        // as a critical does, #1133:
        // `a_high_goes_past_the_budget_for_every_reason_a_critical_does`.)
        let row = cand("open", EscalationReason::UnauthenticatedReach, "high", 2);
        let without_reach: Vec<EscalationReason> = set
            .iter()
            .copied()
            .filter(|r| *r != EscalationReason::UnauthenticatedReach)
            .collect();
        assert!(!full_budget_then(row, &without_reach).escalated);
    }

    #[test]
    fn a_held_row_lifts_its_whole_slot_and_the_counts_say_so() {
        let mut candidates = vec![
            cand("a", EscalationReason::SecretExposure, "critical", 1),
            cand("b", EscalationReason::RuleMisfit, "low", 2),
            cand("c", EscalationReason::UnauthenticatedReach, "high", 3),
            cand("d", EscalationReason::OutlierInGroup, "low", 4),
        ];
        for (c, slot) in candidates.iter_mut().zip([1, 2, 2, 3]) {
            c.slot = slot;
        }
        candidates[2].held = true;
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(&mut candidates, &mut budget, &[]);
        let marks: Vec<(&str, bool, Option<EscalationReason>)> = candidates
            .iter()
            .map(|c| (c.key.as_str(), c.escalated, c.over_budget_reason))
            .collect();
        assert_eq!(
            marks,
            vec![
                ("a", true, None),
                ("b", true, Some(EscalationReason::UnauthenticatedReach)),
                ("c", true, Some(EscalationReason::UnauthenticatedReach)),
                ("d", false, None),
            ]
        );
        assert_eq!(
            (budget.candidates, budget.escalated, budget.over_budget),
            (3, 2, 1)
        );
    }

    /// The marks of `candidates` as (key, escalated, lane).
    fn lanes(candidates: &[EscalationCandidate]) -> Vec<(&str, bool, EscalationLane)> {
        candidates
            .iter()
            .map(|c| (c.key.as_str(), c.escalated, c.lane))
            .collect()
    }

    #[test]
    fn urgent_slots_fill_the_budget_before_any_doubt() {
        // Two doubts rank first (critical), two dangers behind them (medium, so neither may go
        // past the budget). A budget of two goes to the dangers.
        let mut candidates = vec![
            cand(
                "doubt-1",
                EscalationReason::ConflictingVerdicts,
                "critical",
                1,
            ),
            cand("doubt-2", EscalationReason::OutlierInGroup, "critical", 2),
            cand("danger-1", EscalationReason::SecretExposure, "medium", 3),
            cand("danger-2", EscalationReason::Injection, "medium", 4),
        ];
        let mut budget = EscalationBudget::compute(1.0, 2, 0);
        re_mark(
            &mut candidates,
            &mut budget,
            &EscalationReason::default_over_budget_set(),
        );
        use EscalationLane::{Doubt, Urgent};
        assert_eq!(
            lanes(&candidates),
            vec![
                ("doubt-1", false, Doubt),
                ("doubt-2", false, Doubt),
                ("danger-1", true, Urgent),
                ("danger-2", true, Urgent),
            ]
        );
        assert_eq!((budget.escalated, budget.candidates), (2, 4));
    }

    #[test]
    fn doubts_take_what_the_urgent_slots_leave_of_the_budget() {
        let mut candidates = vec![
            cand(
                "doubt-1",
                EscalationReason::ConflictingVerdicts,
                "critical",
                1,
            ),
            cand("doubt-2", EscalationReason::OutlierInGroup, "critical", 2),
            cand("danger-1", EscalationReason::SecretExposure, "medium", 3),
            cand("doubt-3", EscalationReason::EvidenceUnverified, "low", 4),
        ];
        let mut budget = EscalationBudget::compute(1.0, 2, 0);
        re_mark(&mut candidates, &mut budget, &[]);
        use EscalationLane::{Doubt, Urgent};
        assert_eq!(
            lanes(&candidates),
            vec![
                ("doubt-1", true, Doubt),
                ("doubt-2", false, Doubt),
                ("danger-1", true, Urgent),
                ("doubt-3", true, Doubt),
            ],
            "one slot is left for the first doubt; unverified evidence still goes past the budget"
        );
        assert_eq!(candidates[0].over_budget_reason, None);
        assert_eq!(
            candidates[3].over_budget_reason,
            Some(EscalationReason::EvidenceUnverified)
        );
        assert_eq!((budget.escalated, budget.over_budget), (3, 1));
    }

    #[test]
    fn a_site_with_a_danger_row_and_a_doubt_row_is_urgent_as_a_whole() {
        let mut candidates = vec![
            cand("doubt", EscalationReason::RuleMisfit, "high", 1),
            cand("danger", EscalationReason::CrossTenant, "high", 2),
            cand("other", EscalationReason::NeedsMoreCode, "high", 3),
        ];
        for (c, slot) in candidates.iter_mut().zip([1, 1, 2]) {
            c.slot = slot;
        }
        let mut budget = EscalationBudget::compute(1.0, 1, 0);
        re_mark(&mut candidates, &mut budget, &[]);
        use EscalationLane::{Doubt, Urgent};
        assert_eq!(
            lanes(&candidates),
            vec![
                ("doubt", true, Urgent),
                ("danger", true, Urgent),
                ("other", false, Doubt)
            ]
        );
    }

    #[test]
    fn danger_before_doubt_drops_and_moves_nothing_and_the_counts_reconcile() {
        let reasons = EscalationReason::ALL;
        let severities = ["critical", "high", "medium", "low"];
        for floor in 0..12 {
            let mut candidates: Vec<EscalationCandidate> = (0..24)
                .map(|i| {
                    let mut c = cand(
                        &format!("k{i}"),
                        reasons[(i * 5) % reasons.len()],
                        severities[(i * 3) % severities.len()],
                        i as u32 + 1,
                    );
                    c.slot = (i / 2) as u32 + 1;
                    c.held = i % 7 == 0;
                    c
                })
                .collect();
            let keys: Vec<String> = candidates.iter().map(|c| c.key.clone()).collect();
            let mut budget = EscalationBudget::compute(1.0, floor, 0);
            re_mark(
                &mut candidates,
                &mut budget,
                &EscalationReason::default_over_budget_set(),
            );
            let after: Vec<String> = candidates.iter().map(|c| c.key.clone()).collect();
            assert_eq!(after, keys, "nothing is dropped or moved");
            let (slots, escalated) = count_slots(&candidates);
            assert_eq!((budget.candidates, budget.escalated), (slots, escalated));
            assert_eq!(budget.over_budget, escalated.saturating_sub(budget.budget));
            // A doubt slot inside the budget means every urgent slot is inside it too.
            let in_budget = |lane| {
                candidates
                    .iter()
                    .any(|c| c.lane == lane && c.escalated && c.over_budget_reason.is_none())
            };
            let urgent_left_out = candidates.iter().any(|c| {
                c.lane == EscalationLane::Urgent && c.over_budget_reason.is_none() && !c.escalated
            });
            assert!(
                !(in_budget(EscalationLane::Doubt) && urgent_left_out),
                "floor {floor}: a doubt took a slot a danger wanted"
            );
        }
    }

    #[test]
    fn a_candidate_saved_before_the_hold_and_the_lists_still_reads() {
        let mut saved = serde_json::to_value(cand(
            "old",
            EscalationReason::UnauthenticatedReach,
            "high",
            1,
        ))
        .expect("serialises");
        let fields = saved.as_object_mut().expect("an object");
        assert!(
            !fields.contains_key("held") && !fields.contains_key("lane"),
            "an open urgent candidate writes neither field"
        );
        let read: EscalationCandidate = serde_json::from_value(saved).expect("reads");
        assert!(!read.held);
        assert_eq!(read.lane, EscalationLane::Urgent);
    }

    #[test]
    fn a_review_level_round_trips_through_its_wire_form() {
        for level in [
            ReviewLevel::PersonallyReviewed,
            ReviewLevel::ReviewedAsPattern("sub:SEC-RLS-1/3".to_string()),
            ReviewLevel::EngineVerified,
        ] {
            let json = serde_json::to_string(&level).unwrap();
            assert_eq!(json, format!("\"{}\"", level.as_wire()));
            assert_eq!(serde_json::from_str::<ReviewLevel>(&json).unwrap(), level);
        }
        assert_eq!(ReviewLevel::parse("reviewed_as_pattern:"), None);
        assert_eq!(ReviewLevel::parse("reviewed"), None);
    }

    /// The convention reason says what it now means (#184, #983): a model-judged departure from
    /// the codebase's own convention. A row from a deterministic check never carries it.
    #[test]
    fn the_convention_reason_says_it_is_a_model_judged_departure() {
        assert_eq!(
            FpReason::ConventionRuleAtMediumOrHigher.sentence(),
            "The model judged that it departs from a convention the codebase follows, and rated \
             it medium or higher. A row from a deterministic check never carries this reason."
        );
        assert_eq!(
            FpReason::ConventionRuleAtMediumOrHigher.label(),
            "Convention rule at medium or higher"
        );
    }
}
