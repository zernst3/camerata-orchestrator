//! A batch decision at a node, and the summary edit (spec section 5; design U3 and U4).
//!
//! A batch decision writes one decision with node scope. The server writes the node record and
//! one per-site record for each member it covers. What the decision leaves out is decided here,
//! from the sites of the node: held rows are always left out (U3), outliers are left out unless
//! the reviewer ticked them, and a member that already holds this decision is left as it is.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::decisions::{DecisionState, NewDecisionReq, Scope, SeenMember};
use camerata_api_types::edits::{EditField, NewEditReq};
use camerata_api_types::review_view::{
    DecisionView, HoldReason, NodeDecisionSummary, SiteRow, TreeNodeView,
};

use crate::triage::{TriageState, UNDO_WINDOW_MS};

use super::{is_outlier, thousands};

/// The decision a triage state stands for at a node. Tech debt at a node is the "later" bucket,
/// the Queue's default.
pub fn decision_state_for(state: TriageState) -> Option<DecisionState> {
    match state {
        TriageState::Confirmed => Some(DecisionState::Confirmed),
        TriageState::Ignored => Some(DecisionState::Ignored),
        TriageState::FalsePositive => Some(DecisionState::FalsePositive),
        TriageState::TechDebt => Some(DecisionState::TechDebtLater),
        // A merge needs a second site and has no node form; Unresolved is not a decision.
        TriageState::MergedInto | TriageState::Unresolved => None,
    }
}

/// What a batch decision on a node will do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchPlan {
    pub node: String,
    pub state: DecisionState,
    /// The sites the decision will write a record for.
    pub keys: Vec<String>,
    /// Outliers the reviewer did not tick: left out.
    pub excluded_outliers: Vec<String>,
    /// Held rows: always left out, because the gate needs a ruling on each by name.
    pub excluded_held: Vec<String>,
    /// Rows merged into another site: a batch never overwrites a merge (the server leaves them
    /// out), so they are not written to and are named by count.
    pub excluded_merged: Vec<String>,
    /// Members that already hold this decision: left as they are.
    pub already_recorded: Vec<String>,
    /// Outliers the reviewer ticked, so they are in `keys`.
    pub ticked_included: usize,
    /// A place decision only: the rules it writes, with their severity and kind, carrier first.
    pub written: Vec<PlanRule>,
    /// A place decision only: the rules it leaves out, and why.
    pub left_out: Vec<(PlanRule, LeftOutWhy)>,
    /// A place decision only: carried rules the reviewer unticked.
    pub excluded_unticked: Vec<String>,
    /// A node decision only: rows of the node that another row at their place carries. The
    /// batch still covers them; the sentence says so.
    pub carried_elsewhere: usize,
    /// A place decision only, for a closing state: what the ruling is about. The request carries
    /// it, and the server refuses a closing place ruling over several rules without
    /// `whole_place`.
    pub ruling_scope: Option<camerata_api_types::decisions::RulingScope>,
    /// A Fix or rule group decision only: how many of the rows it writes are critical or unsure
    /// rows with no decision of their own yet. The decision covers them (#611), and the sentence
    /// says so, because the reviewer is deciding them with the group.
    pub covers_needing_decision: usize,
    /// Rows the reviewer decided on the row itself with a record of their own: a group decision
    /// leaves them as they are and offers to apply the decision to them, as the server does.
    pub decided_alone: Vec<String>,
    /// Rows decided alone only by a severity edit: left out of the batch and not offered the
    /// apply.
    pub excluded_decided_alone: Vec<String>,
    /// Of the rows it writes, the ones whose severity was set on this same node, by severity. They
    /// keep it, with its reason.
    pub severity_set_here: BTreeMap<String, Vec<String>>,
    /// A node decision only: rows it writes whose earlier group decision does not count any more
    /// ([`SiteRow::stopped_decision`]). The record stays; the new one names it.
    pub asked_again: Vec<String>,
    /// A place ruling about one rule only (#333): the site key of the row that heads the place
    /// when that row is one a place decision leaves out (held, needing a decision of its own, or
    /// decided on the row itself). The ruling is then written on that row by name, as a site
    /// decision, which is the ruling its hold needs; a place record would write nothing.
    pub by_name: Option<String>,
    /// How many of the rows it writes the reviewer's view (tab, chip or search) hides. The
    /// decision covers them anyway, and the sentence says so (#1137).
    pub hidden_by_view: usize,
    /// A place decision on a held head that also writes other rules (#1200, #1207): the head's
    /// site key and rule, ruled on by name in a second record beside the place record, so the row
    /// the reviewer pressed the button on does not stay held.
    pub head_by_name: Option<(String, PlanRule)>,
    /// Every member of the node the screen read when the plan was made, with its key and held
    /// flag (#1215). The request sends it, so the server refuses a decision over a member the
    /// screen never showed or a hold that changed since.
    pub seen: Vec<SeenMember>,
    /// How severe the screen showed each member, by site key: an apply to kept rows says it.
    pub severities: BTreeMap<String, String>,
    /// A node decision only: the critical, high and unsure rows it writes, in the group's order.
    /// The prompt names each of them ([`super::unshown`]).
    pub major: Vec<super::unshown::MajorRow>,
    /// The same for the rows that keep the reviewer's own decision: what "Apply to them too"
    /// would replace.
    pub major_kept: Vec<super::unshown::MajorRow>,
    /// Rows of the node that belong under another button of the page (a convention, a rule the
    /// code is split on): a triage decision made in the Queue never writes on them (#1624).
    pub on_another_list: Vec<String>,
    /// The review timer's group (`review_timer::group_key`: repo and rule) of every member the
    /// plan read, by site key, so the rows a commit writes can be told to the timer (#1544).
    /// INTERNAL ONLY: never part of a request.
    pub groups: BTreeMap<String, String>,
}

/// Whether a Fix or rule group decision covers a row the gate needs a decision on: not one the
/// reviewer decided alone, and not an outlier (the server leaves a critical or unsure outlier out
/// whatever the request lists). The one predicate for the plan and the table.
pub fn row_is_covered(row: &SiteRow, node: &str) -> bool {
    !keeps_its_own(row, node) && !is_outlier(row)
}

/// Whether a decision on `node` leaves the row as it is because the reviewer decided it on the row
/// itself. A severity set on this same node for several rows is not that: the decision goes on top
/// of it (the server's rule, `release_gate::holds::kept_out_for_node`).
fn keeps_its_own(row: &SiteRow, node: &str) -> bool {
    row.decided_alone && row.severity_set_on.as_deref() != Some(node)
}

/// Whether a row decided alone is one the app offers to apply the group decision to later: the
/// server's rule (`kept_own`). A row the gate needs a decision on is offered only for a Fix or rule
/// group decision and not when it is an outlier; under a rule, an area or a place decision it is
/// left out for good (the gate does not count such a decision for it), so applying would only undo
/// the reviewer's own decision.
pub fn offers_apply(row: &SiteRow, covers: bool) -> bool {
    !row.needs_own_decision || (covers && !is_outlier(row))
}

/// Whether `decision` is the reviewer's own decision record on the row (not a group's record, not
/// a merge and not a restore): the record an apply-to-kept replaces. A severity edit has no
/// record to replace, so the server's offer leaves it out.
pub(super) fn has_own_record(decision: Option<&DecisionView>) -> bool {
    decision.is_some_and(|d| {
        d.inherited_from.is_none()
            && !matches!(
                d.state,
                DecisionState::MergedInto(_) | DecisionState::EngineRestored
            )
    })
}

/// Whether the bar after a group decision offers **Apply to them too** for the rows that kept
/// their own decision: when the record names some, and never for a closing ruling on a place
/// (#333): that ruling is about the rules it names, so the server applies it to none of them.
pub fn offers_apply_after(decision: &camerata_api_types::decisions::Decision) -> bool {
    !decision.kept_own.is_empty() && !decision.is_closing_place_ruling()
}

/// The rows that kept their own decision, as the bar offers to apply to. Empty when the record
/// lists the held head the same commit ruled on by name (#1200): the server's apply action takes
/// no row list and would write a record on that head too, replacing the ruling just typed, so no
/// offer is made. The other kept rows stay decidable by name.
pub fn kept_own_to_offer(
    decision: &camerata_api_types::decisions::Decision,
    plan: &BatchPlan,
) -> Vec<String> {
    let head_is_kept = plan
        .head_by_name
        .as_ref()
        .is_some_and(|(key, _)| decision.kept_own.contains(key));
    if head_is_kept {
        return Vec::new();
    }
    decision.kept_own.clone()
}

/// The rows of `offered` with the decision and the severity the plan's screen showed on each: what the reviewer
/// saw when the action was offered to them. A row that was decided elsewhere while the group
/// decision was made shows here as it was, so the apply over it is refused until the screen has
/// shown it (#1713).
pub fn kept_as_seen(
    plan: &BatchPlan,
    offered: &[String],
) -> Vec<camerata_api_types::decisions::KeptRow> {
    offered
        .iter()
        .map(|key| camerata_api_types::decisions::KeptRow {
            key: key.clone(),
            decision: seen_in_plan(plan, key).decision,
            severity: plan.severities.get(key).cloned().unwrap_or_default(),
        })
        .collect()
}

/// Whether a decision on `node` is made on a Fix or a rule group, the nodes whose critical and
/// unsure rows the reviewer is shown and a decision covers (#611). The server applies the same
/// rule (the server's `release_gate::holds::kept_out_for_node`).
pub fn covers_needing_decision(node: &str) -> bool {
    node.starts_with("fix:") || node.starts_with("sub:")
}

fn needs_own_decision(reason: HoldReason) -> bool {
    reason.needs_own_decision()
}

/// One rule of a place decision as the prompt names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanRule {
    pub rule_id: String,
    pub severity: String,
    /// The row's kind tag (`defect`, `deviation`, ...).
    pub kind: &'static str,
}

/// Why a place decision leaves a rule out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeftOutWhy {
    /// The release gate holds the row; it needs a ruling by name. Carries the hold in words.
    Held(String),
    /// The reviewer unticked it.
    Unticked,
    /// The reviewer merged the row into another; a place decision never overwrites a merge.
    Merged,
    /// It already holds this decision.
    Already,
    /// The reviewer decided it on the row itself; a group decision never changes it.
    KeptOwn,
    /// The reviewer decided it on the row itself by a severity edit only; a group decision never
    /// changes it.
    SeverityEdit,
}

impl BatchPlan {
    /// The keys the request lists as left out.
    pub fn except(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .excluded_outliers
            .iter()
            .chain(&self.excluded_held)
            .chain(&self.excluded_merged)
            .chain(&self.excluded_unticked)
            .chain(&self.already_recorded)
            .chain(&self.decided_alone)
            .chain(&self.excluded_decided_alone)
            .chain(&self.on_another_list)
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub(super) fn note_severity_set_here(&mut self, severity: &str, key: &str) {
        let rows = self.severity_set_here.entry(severity.to_string());
        rows.or_default().push(key.to_string());
    }

    /// Nothing would be written.
    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The plan is a place decision (`place:<id>`): it names the rules it writes and leaves out.
    pub fn is_place_plan(&self) -> bool {
        !self.written.is_empty() || !self.left_out.is_empty()
    }
}

/// The critical, high and unsure rows among `kept`, the rows the server says kept their own
/// decision, each by name.
pub fn major_among(plan: &BatchPlan, kept: &[String]) -> Vec<super::unshown::MajorRow> {
    let named = plan.major.iter().chain(&plan.major_kept);
    named
        .filter(|r| kept.contains(&r.site_key))
        .cloned()
        .collect()
}

/// What the screen showed on `row`, for a decision made there: the server refuses it when the row
/// has another decision by now (#1713).
pub fn seen_member(row: &SiteRow) -> SeenMember {
    SeenMember {
        key: row.site_key.clone(),
        held: row.held.is_some(),
        // What stands on the row, also when it does not count any more: the new one takes its place.
        decision: row
            .decision_in_force()
            .map(|d| d.id.clone())
            .unwrap_or_default(),
        stale: crate::edits::replaces::pending_stale_id(row).unwrap_or_default(),
        severity: row.severity.clone(),
    }
}

/// What the plan's screen showed on one of its rows, for a decision made on that row by name.
fn seen_in_plan(plan: &BatchPlan, key: &str) -> SeenMember {
    plan.seen
        .iter()
        .find(|m| m.key == key)
        .cloned()
        .unwrap_or_else(|| SeenMember::undecided(key, false))
}

/// The plan for deciding `state` at `node` over `rows` (every site of the node, not only the
/// ones on screen), with the outliers the reviewer ticked.
pub fn batch_plan(
    node: &str,
    state: &DecisionState,
    rows: &[SiteRow],
    ticked: &BTreeSet<String>,
) -> BatchPlan {
    let mut plan = BatchPlan {
        node: node.to_string(),
        state: state.clone(),
        keys: Vec::new(),
        excluded_outliers: Vec::new(),
        excluded_held: Vec::new(),
        excluded_merged: Vec::new(),
        already_recorded: Vec::new(),
        ticked_included: 0,
        written: Vec::new(),
        left_out: Vec::new(),
        excluded_unticked: Vec::new(),
        carried_elsewhere: rows.iter().filter(|r| r.carried_by.is_some()).count(),
        ruling_scope: None,
        covers_needing_decision: 0,
        decided_alone: Vec::new(),
        excluded_decided_alone: Vec::new(),
        severity_set_here: BTreeMap::new(),
        asked_again: Vec::new(),
        by_name: None,
        hidden_by_view: 0,
        head_by_name: None,
        major: Vec::new(),
        major_kept: Vec::new(),
        on_another_list: Vec::new(),
        seen: rows.iter().map(seen_member).collect(),
        severities: rows
            .iter()
            .map(|r| (r.site_key.clone(), r.severity.clone()))
            .collect(),
        groups: rows
            .iter()
            .map(|r| {
                (
                    r.site_key.clone(),
                    crate::review_timer::group_key(&r.repo, &r.rule_id),
                )
            })
            .collect(),
    };
    let covers = covers_needing_decision(node);
    for row in rows {
        if row.held.is_some_and(|h| !(covers && needs_own_decision(h))) {
            plan.excluded_held.push(row.site_key.clone());
        } else if row
            .decision
            .as_ref()
            .is_some_and(|d| matches!(d.state, DecisionState::MergedInto(_)))
        {
            plan.excluded_merged.push(row.site_key.clone());
        } else if keeps_its_own(row, node) && offers_apply(row, covers) {
            // The reviewer decided this row on the row itself: a group decision never changes it,
            // whatever its severity. A row with a record of its own is named as kept own and
            // offered the explicit apply; one decided only by a severity edit is left out.
            if has_own_record(row.decision.as_ref()) {
                plan.decided_alone.push(row.site_key.clone());
                if row.needs_own_decision {
                    plan.major_kept.push(super::unshown::MajorRow::of(row));
                }
            } else {
                plan.excluded_decided_alone.push(row.site_key.clone());
            }
        } else if row.needs_own_decision && !(covers && row_is_covered(row, node)) {
            // The gate needs a decision on this row. The server leaves it alone for a rule, an
            // area or a place decision. For a Fix or rule group decision it leaves it as it is
            // when the reviewer already decided it on the row itself (own record or a severity
            // edit), and out when it is an outlier, whatever the request lists; otherwise the
            // decision covers it.
            plan.excluded_held.push(row.site_key.clone());
        } else if is_outlier(row) && !ticked.contains(&row.site_key) {
            plan.excluded_outliers.push(row.site_key.clone());
        } else if row.decision.as_ref().is_some_and(|d| d.state == *state) {
            plan.already_recorded.push(row.site_key.clone());
        } else {
            if is_outlier(row) {
                plan.ticked_included += 1;
            }
            if row.held.is_some() {
                plan.covers_needing_decision += 1;
            }
            if row.needs_own_decision {
                plan.major.push(super::unshown::MajorRow::of(row));
            }
            if row.severity_set_on.as_deref() == Some(node) {
                plan.note_severity_set_here(&row.severity, &row.site_key);
            }
            if row.stopped_decision.is_some() {
                plan.asked_again.push(row.site_key.clone());
            }
            plan.keys.push(row.site_key.clone());
        }
    }
    plan
}

/// Take the rows of another button's list out of the plan: the table the decision was made in
/// does not show them, whatever its filters say, and a decision there is of another kind.
pub fn leave_out_other_lists(
    plan: &mut BatchPlan,
    rows: &[SiteRow],
    view: &super::views::ViewState,
) {
    let elsewhere: BTreeMap<&String, &SiteRow> = rows
        .iter()
        .filter(|r| !view.is_over(r))
        .map(|r| (&r.site_key, r))
        .collect();
    let (out, keys) = std::mem::take(&mut plan.keys)
        .into_iter()
        .partition(|k| elsewhere.contains_key(k));
    plan.keys = keys;
    plan.on_another_list = out;
    plan.major.retain(|m| !elsewhere.contains_key(&m.site_key));
    plan.asked_again.retain(|key| !elsewhere.contains_key(key));
    for rows in plan.severity_set_here.values_mut() {
        rows.retain(|key| !elsewhere.contains_key(key));
    }
    for key in &plan.on_another_list {
        let row = elsewhere[key];
        plan.covers_needing_decision -= usize::from(row.held.is_some());
        plan.ticked_included -= usize::from(is_outlier(row));
    }
}

fn plural(n: usize, one: &'static str, many: &'static str) -> &'static str {
    if n == 1 {
        one
    } else {
        many
    }
}

/// Count the rows the plan writes that `view` hides, and set the plan's `hidden_by_view`. A batch
/// decides every site of the node, not only the rows the table shows (#1137).
pub fn note_hidden_by_view(plan: &mut BatchPlan, rows: &[SiteRow], view: &super::views::ViewState) {
    let keys: BTreeSet<&String> = plan.keys.iter().collect();
    plan.hidden_by_view = rows
        .iter()
        .filter(|r| keys.contains(&r.site_key) && !super::views::visible_in(view, r))
        .count();
}

/// The sentence the prompt shows: `This writes 12 site records. 2 outliers are excluded unless
/// you tick them. 1 held row is excluded. 1 merged row is excluded.` Clauses with nothing to say are left out.
/// `12 rows, their severity was set together: medium.`, with the number of each severity when
/// they have several. `None` when the plan writes no such row.
pub(super) fn severity_set_sentence(plan: &BatchPlan) -> Option<String> {
    let mut by_severity: Vec<(&str, usize)> = (plan.severity_set_here.iter())
        .map(|(severity, rows)| (severity.as_str(), rows.len()))
        .filter(|(_, n)| *n > 0)
        .collect();
    let worst_first = |s: &str| {
        crate::edits::SEVERITIES
            .iter()
            .position(|known| *known == s)
    };
    by_severity.sort_by_key(|(s, _)| worst_first(s).unwrap_or(usize::MAX));
    let n: usize = by_severity.iter().map(|(_, n)| n).sum();
    let what = match by_severity.as_slice() {
        [] => return None,
        [(severity, _)] => (*severity).to_string(),
        several => {
            let each = several
                .iter()
                .map(|(s, n)| format!("{} {s}", thousands(*n)));
            each.collect::<Vec<_>>().join(", ")
        }
    };
    let whose = plural(
        n,
        "row, its severity was set with the group",
        "rows, their severity was set together",
    );
    Some(format!("{} {whose}: {what}.", thousands(n)))
}

pub fn plan_sentence(plan: &BatchPlan) -> String {
    if plan.is_place_plan() {
        return super::place::place_sentence(plan);
    }
    let n = plan.keys.len();
    let mut s = format!(
        "This writes {} site {}",
        thousands(n),
        plural(n, "record", "records")
    );
    if plan.hidden_by_view > 0 {
        s.push_str(&format!(
            ", including {} the view hides.",
            thousands(plan.hidden_by_view)
        ));
    } else {
        s.push('.');
    }
    if let Some(set) = severity_set_sentence(plan) {
        s.push(' ');
        s.push_str(&set);
    }
    let again = plan.asked_again.len();
    if again > 0 {
        s.push_str(&format!(
            " {} {} decided again: the earlier decision of {} group does not count any more.",
            thousands(again),
            plural(again, "row is", "rows are"),
            plural(again, "its", "their")
        ));
    }
    let o = plan.excluded_outliers.len();
    if o > 0 {
        s.push_str(&format!(
            " {} {} excluded unless you tick {}.",
            thousands(o),
            plural(o, "outlier is", "outliers are"),
            plural(o, "it", "them")
        ));
    }
    if plan.ticked_included > 0 {
        s.push_str(&format!(
            " {} ticked {} included.",
            thousands(plan.ticked_included),
            plural(plan.ticked_included, "outlier is", "outliers are")
        ));
    }
    let h = plan.excluded_held.len();
    if h > 0 {
        s.push_str(&format!(
            " {} held {} excluded.",
            thousands(h),
            plural(h, "row is", "rows are")
        ));
    }
    let m = plan.excluded_merged.len();
    if m > 0 {
        s.push_str(&format!(
            " {} merged {} excluded.",
            thousands(m),
            plural(m, "row is", "rows are")
        ));
    }
    let a = plan.already_recorded.len();
    if a > 0 {
        s.push_str(&format!(
            " {} already {} this decision and {} left as {}.",
            thousands(a),
            plural(a, "holds", "hold"),
            plural(a, "is", "are"),
            plural(a, "it is", "they are")
        ));
    }
    let d = plan.decided_alone.len();
    if d > 0 {
        s.push_str(&format!(
            " {} {} kept {} own decision.",
            thousands(d),
            plural(d, "row", "rows"),
            plural(d, "its", "their")
        ));
    }
    let e = plan.excluded_decided_alone.len();
    if e > 0 {
        s.push_str(&format!(
            " {} {} decided by a severity edit and {} left as {}.",
            thousands(e),
            plural(e, "row is", "rows are"),
            plural(e, "is", "are"),
            plural(e, "it is", "they are")
        ));
    }
    let n_cov = plan.covers_needing_decision;
    if n_cov > 0 {
        s.push_str(&format!(
            " {} major or unsure {} covered by this decision.",
            thousands(n_cov),
            plural(n_cov, "row is", "rows are")
        ));
    }
    let l = plan.on_another_list.len();
    if l > 0 {
        s.push_str(&format!(
            " {} {} on another list and {} left as {}.",
            thousands(l),
            plural(l, "row is", "rows are"),
            plural(l, "is", "are"),
            plural(l, "it is", "they are")
        ));
    }
    let c = plan.carried_elsewhere;
    if c > 0 {
        s.push_str(&format!(
            " {} {} carried by another row at {} place.",
            thousands(c),
            plural(c, "row here is", "rows here are"),
            plural(c, "its", "their")
        ));
    }
    s
}

/// The heading above the reason field: `Reason for "Ignored" on 3 of 8 sites (required)`.
pub fn batch_heading(state: TriageState, plan: &BatchPlan, node_label: &str) -> String {
    crate::triage::group_reason_heading(state, &node_label_or(node_label, plan))
}

fn node_label_or(label: &str, plan: &BatchPlan) -> String {
    if label.is_empty() {
        plan.node.clone()
    } else {
        label.to_string()
    }
}

/// What a batch decision cannot be made on: a node of rows the engine threw out (putting one
/// back is a different act) and a node with no sites.
pub fn batch_allowed(node: &TreeNodeView) -> bool {
    !node.thrown_out && node.counts.sites > 0
}

/// Why a batch decision cannot be made, in words, for the buttons' tooltip.
pub fn batch_blocked_reason(node: &TreeNodeView) -> Option<&'static str> {
    if node.thrown_out {
        Some("These rows were thrown out by the engine. Put one back from the Engine Check; a batch decision does not apply.")
    } else if node.counts.sites == 0 {
        Some("This node has no sites.")
    } else {
        None
    }
}

/// The request that records the batch decision. `reason` may be blank for a Confirm only: the
/// server refuses every other group decision without one.
pub fn decision_request(
    plan: &BatchPlan,
    reason: &str,
    run_id: &str,
) -> Result<NewDecisionReq, BatchError> {
    if plan.state.group_needs_reason() && reason.trim().is_empty() {
        return Err(BatchError::ReasonRequired);
    }
    if plan.is_empty() {
        return Err(BatchError::NothingToWrite);
    }
    // A ruling about one rule whose row a place decision would leave out: the ruling by name.
    if let Some(key) = &plan.by_name {
        return Ok(NewDecisionReq {
            ruling_scope: plan.ruling_scope,
            ..site_decision_request(&seen_in_plan(plan, key), plan.state.clone(), reason, run_id)
        });
    }
    Ok(NewDecisionReq {
        seen_severity: None,
        replaces: None,
        ruling_scope: plan.ruling_scope,
        scope: Scope::Node(plan.node.clone()),
        key: String::new(),
        state: plan.state.clone(),
        reason: reason.trim().to_string(),
        decided_by: String::new(),
        needed_me: None,
        sample_verdict: None,
        except: plan.except(),
        run_id: run_id.to_string(),
        decided_at: String::new(),
        seen_decision: None,
        seen_members: Some(plan.seen.clone()),
    })
}

/// The second request of a place decision on a held head that also writes other rules (#1200,
/// #1207): the head's own decision, by name, with the same reason. `None` for any other plan.
pub fn head_by_name_request(
    plan: &BatchPlan,
    reason: &str,
    run_id: &str,
) -> Result<Option<NewDecisionReq>, BatchError> {
    let Some((key, _)) = &plan.head_by_name else {
        return Ok(None);
    };
    if plan.state.group_needs_reason() && reason.trim().is_empty() {
        return Err(BatchError::ReasonRequired);
    }
    Ok(Some(site_decision_request(
        &seen_in_plan(plan, key),
        plan.state.clone(),
        reason,
        run_id,
    )))
}

/// How many rows a committed plan changed, for the undo bar: the rows the place record writes
/// plus every other record the commit wrote (#1200: the held head ruled on by name).
pub fn committed_row_count(plan: &BatchPlan, other_records: &[String]) -> usize {
    plan.keys.len() + other_records.len()
}

/// The rule of the held head a place decision also rules on by name, or a plain phrase.
pub fn head_rule_name(plan: &BatchPlan) -> String {
    plan.head_by_name
        .as_ref()
        .map(|(_, r)| r.rule_id.clone())
        .unwrap_or_else(|| "the held row".to_string())
}

/// The request that records one site's decision from the keyboard or the pane, over what the
/// screen showed on the site.
pub fn site_decision_request(
    seen: &SeenMember,
    state: DecisionState,
    reason: &str,
    run_id: &str,
) -> NewDecisionReq {
    NewDecisionReq {
        seen_severity: Some(seen.severity.clone()).filter(|s| !s.is_empty()),
        seen_decision: Some(seen.decision.clone()),
        seen_members: None,
        replaces: Some(seen.stale.clone()).filter(|id| !id.is_empty()),
        ruling_scope: None,
        scope: Scope::Site,
        key: seen.key.clone(),
        state,
        reason: reason.trim().to_string(),
        decided_by: String::new(),
        needed_me: None,
        sample_verdict: None,
        except: Vec::new(),
        run_id: run_id.to_string(),
        decided_at: String::new(),
    }
}

/// Why a request was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatchError {
    ReasonRequired,
    NothingToWrite,
}

impl BatchError {
    pub fn message(self) -> &'static str {
        match self {
            Self::ReasonRequired => "This decision needs a reason. Only Confirm can be left without one.",
            Self::NothingToWrite => {
                "Nothing to write: every site here is held, an outlier you did not tick, already recorded or kept its own decision."
            }
        }
    }
}

// ── The undo bar ──────────────────────────────────────────────────────────────────────────

/// A decision the reviewer can still take back: the record to revoke and the words on the bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeUndo {
    /// The decision record to revoke (the node record revokes its per-site records too).
    pub decision_id: String,
    /// Further records the same commit wrote, revoked after `decision_id` (#1200: the head's own
    /// decision beside a place record). Empty for every other decision.
    pub also_revoke: Vec<String>,
    /// The rule of the row `also_revoke` holds the record of, for the words of a half-done undo.
    pub also_rule: String,
    pub message: String,
    pub armed_at_ms: u64,
    /// Set once the undo was pressed: the dock stays in place, spent (#779).
    pub used: bool,
    /// Set once the undo's write succeeded: only then do the words say "Undone.".
    pub done: bool,
    /// The review timer's rows `decision_id` decided (#1544): an undo that revokes it takes them
    /// out of the timer's log. INTERNAL ONLY.
    pub timed_rows: Vec<String>,
    /// The review timer's rows the `also_revoke` records decided.
    pub also_timed_rows: Vec<String>,
    /// Set when the bar stands for edits that were written together and for no decision: what
    /// takes all of them back.
    pub edit_group: Option<String>,
    /// The checks written with the decision, for a group that depends on one: they and everything
    /// written with them are taken back in one step instead of `decision_id` alone.
    pub checks: Vec<String>,
}

impl TreeUndo {
    /// The bar after its undo was pressed: no live window, nothing left to press. The words stay
    /// as they were until the write succeeds (`mark_undone`): a failed undo must not claim one.
    pub fn spend(&mut self) {
        self.used = true;
    }

    /// The undo's write succeeded: the words become "Undone.".
    pub fn mark_undone(&mut self) {
        self.done = true;
        self.message = crate::edits::UNDONE_MESSAGE.to_string();
    }

    /// The bar after a batch decision: `12 rows confirmed. Undo`.
    pub fn for_batch(decision_id: &str, count: usize, state: TriageState, now_ms: u64) -> Self {
        Self {
            decision_id: decision_id.to_string(),
            also_revoke: Vec::new(),
            also_rule: String::new(),
            message: format!(
                "{} {} {}.",
                thousands(count),
                plural(count, "row", "rows"),
                past_tense(state)
            ),
            armed_at_ms: now_ms,
            used: false,
            done: false,
            timed_rows: Vec::new(),
            also_timed_rows: Vec::new(),
            edit_group: None,
            checks: Vec::new(),
        }
    }

    /// The bar after one site's decision.
    pub fn for_site(decision_id: &str, state: TriageState, now_ms: u64) -> Self {
        Self {
            decision_id: decision_id.to_string(),
            also_revoke: Vec::new(),
            also_rule: String::new(),
            message: format!("1 row {}.", past_tense(state)),
            armed_at_ms: now_ms,
            used: false,
            done: false,
            timed_rows: Vec::new(),
            also_timed_rows: Vec::new(),
            edit_group: None,
            checks: Vec::new(),
        }
    }

    /// The bar after edits that were written together (`Edit::group`).
    pub fn for_edits(group: &str, message: String, now_ms: u64) -> Self {
        Self {
            message,
            edit_group: Some(group.to_string()),
            ..Self::for_site("", TriageState::Unresolved, now_ms)
        }
    }

    /// The bar knows which rows its records decided, for the review timer (#1544): `rows` for
    /// its own record, `also` for the `also_revoke` records.
    pub fn with_timed_rows(mut self, rows: Vec<String>, also: Vec<String>) -> Self {
        self.timed_rows = rows;
        self.also_timed_rows = also;
        self
    }

    /// The bar of a group's check: `message`, over the decision and the checks written with it.
    pub fn for_checks(decision_id: &str, checks: Vec<String>, message: &str, now_ms: u64) -> Self {
        Self {
            message: message.to_string(),
            checks,
            ..Self::for_site(decision_id, TriageState::Confirmed, now_ms)
        }
    }

    /// Every row the undo takes back once all of its records are revoked.
    pub fn all_timed_rows(&self) -> Vec<String> {
        self.timed_rows
            .iter()
            .chain(&self.also_timed_rows)
            .cloned()
            .collect()
    }

    /// The bar also revokes `ids`, the other records the same commit wrote, after its own. `rule`
    /// names the row they belong to.
    pub fn with_also_revoke(mut self, ids: Vec<String>, rule: &str) -> Self {
        self.also_revoke = ids;
        self.also_rule = rule.to_string();
        self
    }

    /// The bar for what is left after a half-done undo: the records in `left` (the first is
    /// revoked, the rest after it), armed again at `now_ms` so Undo can be pressed once more.
    pub fn left_after_partial_undo(&self, left: &[String], now_ms: u64) -> Option<Self> {
        let (first, rest) = left.split_first()?;
        Some(Self {
            decision_id: first.clone(),
            also_revoke: rest.to_vec(),
            also_rule: self.also_rule.clone(),
            message: format!("The ruling on {} is still in place.", self.also_rule),
            armed_at_ms: now_ms,
            used: false,
            done: false,
            // The first record is revoked: what is left decided the `also` rows.
            timed_rows: self.also_timed_rows.clone(),
            also_timed_rows: Vec::new(),
            edit_group: None,
            checks: Vec::new(),
        })
    }

    /// The bar with `note` after its words, when there is one: what the decision replaced
    /// (#798), said at the moment it was recorded.
    pub fn with_note(mut self, note: Option<String>) -> Self {
        if let Some(note) = note {
            self.message = format!("{} {note}", self.message);
        }
        self
    }

    /// Whole seconds left in the five second window at `now_ms`, or `None` once it has closed.
    pub fn seconds_left(&self, now_ms: u64) -> Option<u64> {
        if self.used {
            return None;
        }
        let spent = now_ms.saturating_sub(self.armed_at_ms);
        (spent < UNDO_WINDOW_MS).then(|| (UNDO_WINDOW_MS - spent).div_ceil(1000))
    }
}

fn past_tense(state: TriageState) -> &'static str {
    match state {
        TriageState::Confirmed => "confirmed",
        TriageState::Ignored => "ignored",
        TriageState::FalsePositive => "marked false positive",
        TriageState::TechDebt => "saved as tech debt",
        TriageState::MergedInto => "merged",
        TriageState::Unresolved => "left unresolved",
    }
}

// ── The summary edit (U4) ─────────────────────────────────────────────────────────────────

/// Why a summary edit was not made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SummaryEditError {
    ReasonRequired,
    Empty,
    Unchanged,
}

impl SummaryEditError {
    pub fn message(self) -> &'static str {
        match self {
            Self::ReasonRequired => {
                "An edit needs a reason: say why the model's summary was wrong."
            }
            Self::Empty => "The summary cannot be empty.",
            Self::Unchanged => "That is the summary already.",
        }
    }
}

/// The summary a node shows now: the reviewer's edit when it applies, else the model's.
pub fn summary_text(node: &TreeNodeView) -> &str {
    node.summary.as_deref().unwrap_or_default()
}

/// The edit that replaces a node's summary: keyed by the node id (the server works out the old
/// value and the fingerprint), with a required reason (spec U4).
pub fn summary_edit_request(
    node: &TreeNodeView,
    new_text: &str,
    reason: &str,
    run_id: &str,
) -> Result<NewEditReq, SummaryEditError> {
    let new_text = new_text.trim();
    if new_text.is_empty() {
        return Err(SummaryEditError::Empty);
    }
    if new_text == summary_text(node).trim() {
        return Err(SummaryEditError::Unchanged);
    }
    if reason.trim().is_empty() {
        return Err(SummaryEditError::ReasonRequired);
    }
    Ok(NewEditReq {
        key: node.id.clone(),
        field: EditField::Summary,
        new: new_text.to_string(),
        reason: reason.trim().to_string(),
        by: String::new(),
        run_id: run_id.to_string(),
    })
}

/// The text of a node that `field` edits, as the node shows it now.
pub fn why_text(node: &TreeNodeView, field: EditField) -> &str {
    match field {
        EditField::WhyBusiness => node.why_business.as_deref(),
        EditField::WhyTechnical => node.why_technical.as_deref(),
        _ => node.summary.as_deref(),
    }
    .unwrap_or_default()
}

/// The edit that replaces one of a node's two client reasons (`why_business`, `why_technical`):
/// keyed by the node id, with a required reason, like the summary's.
pub fn why_edit_request(
    node: &TreeNodeView,
    field: EditField,
    new_text: &str,
    reason: &str,
    run_id: &str,
) -> Result<NewEditReq, SummaryEditError> {
    let new_text = new_text.trim();
    if new_text.is_empty() {
        return Err(SummaryEditError::Empty);
    }
    if new_text == why_text(node, field).trim() {
        return Err(SummaryEditError::Unchanged);
    }
    if reason.trim().is_empty() {
        return Err(SummaryEditError::ReasonRequired);
    }
    Ok(NewEditReq {
        key: node.id.clone(),
        field,
        new: new_text.to_string(),
        reason: reason.trim().to_string(),
        by: String::new(),
        run_id: run_id.to_string(),
    })
}

/// What a group's pane says of the decision on it. A Confirm may carry no reason, and then no
/// empty quotes stand for one.
pub fn group_decision_note(d: &NodeDecisionSummary) -> String {
    let mut note = format!(
        "{} on {}: {} sites covered, {} left out.",
        super::decision_label(&d.state),
        super::short_date(&d.decided_at),
        thousands(d.covered),
        thousands(d.left_out),
    );
    if !d.reason.trim().is_empty() {
        note.push_str(&format!(" \u{201c}{}\u{201d}", d.reason));
    }
    note
}

/// A stale summary edit's line under the node's summary: the reviewer's text is shown and not
/// applied (design 5.2).
pub fn stale_summary_note(node: &TreeNodeView) -> Option<String> {
    let edit = node.summary_edit.as_ref().filter(|e| e.stale)?;
    Some(format!(
        "Your edit (stale, the model's summary changed): {}",
        edit.new
    ))
}

/// The name of the pane button that makes `state`, for the words that tell a reviewer to press it
/// again.
pub fn decision_button_label(state: &DecisionState) -> &'static str {
    match state {
        DecisionState::Confirmed => "Confirmed",
        DecisionState::TechDebtNow | DecisionState::TechDebtLater => "Tech debt",
        DecisionState::Ignored => "Ignored",
        DecisionState::FalsePositive => "False positive",
        _ => "the decision",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::tests::data;
    use camerata_api_types::review::OutlierReason;
    use camerata_api_types::review_view::{DecisionView, HoldReason, Marker};

    /// A plain row, copied from the fixture and given a distinct key.
    #[test]
    fn a_batch_under_a_view_says_how_many_of_its_rows_the_view_hides() {
        use super::super::views::{StateTab, ViewState};
        let mut rows: Vec<SiteRow> = (0..5).map(plain).collect();
        // Two of the five are already confirmed, so the Unresolved tab hides them.
        for r in rows.iter_mut().take(2) {
            r.decision = Some(data().rows.iter().find_map(|x| x.decision.clone()).unwrap());
        }
        let mut plan = batch_plan("n", &DecisionState::Confirmed, &rows, &BTreeSet::new());
        let view = ViewState {
            tab: StateTab::Unresolved,
            ..ViewState::default()
        };
        note_hidden_by_view(&mut plan, &rows, &view);
        assert_eq!(
            plan.hidden_by_view,
            plan.keys
                .iter()
                .filter(|k| rows
                    .iter()
                    .any(|r| &&r.site_key == k && r.decision.is_some()))
                .count()
        );
        assert!(
            plan.hidden_by_view > 0,
            "the tab hides decided rows the batch writes"
        );
        assert!(
            plan_sentence(&plan).contains(", including "),
            "{}",
            plan_sentence(&plan)
        );
        assert!(plan_sentence(&plan).contains(" the view hides."));
        // No view, nothing hidden, the old sentence.
        note_hidden_by_view(&mut plan, &rows, &ViewState::default());
        assert_eq!(plan.hidden_by_view, 0);
        assert!(plan_sentence(&plan).starts_with(&format!("This writes {} site", plan.keys.len())));
        assert!(!plan_sentence(&plan).contains("the view hides"));
    }

    /// A Fix can hold rows of two areas. With one of them picked, the prompt says how many rows of
    /// the other the decision also writes (#1789).
    #[test]
    fn a_batch_over_two_areas_says_how_many_rows_the_picked_area_hides() {
        use super::super::views::ViewState;
        let mut rows: Vec<SiteRow> = (0..5).map(plain).collect();
        for (n, r) in rows.iter_mut().enumerate() {
            let area = if n < 2 { "cat:ai" } else { "cat:interface" };
            r.group_path[0] = area.to_string();
        }
        let mut plan = batch_plan("fix:x", &DecisionState::Confirmed, &rows, &BTreeSet::new());
        let view = ViewState {
            area: Some("cat:ai".to_string()),
            ..ViewState::default()
        };
        note_hidden_by_view(&mut plan, &rows, &view);
        assert_eq!(plan.hidden_by_view, 3);
        let said = plan_sentence(&plan);
        assert!(
            said.contains("5 site records, including 3 the view hides."),
            "{said}"
        );
    }

    fn plain(n: usize) -> SiteRow {
        let mut r = data()
            .rows
            .iter()
            .find(|r| r.markers.is_empty() && r.decision.is_none() && r.stage2.is_some())
            .cloned()
            .unwrap();
        r.site_key = format!("repo\0path{n}.ts\0fp{n:014}\0{n}");
        r
    }

    fn outlier(n: usize) -> SiteRow {
        let mut r = plain(n);
        r.markers = vec![Marker::Outlier];
        if let Some(s) = r.stage2.as_mut() {
            s.outlier_reason = Some(OutlierReason::DifferentObject);
        }
        r
    }

    fn held(n: usize) -> SiteRow {
        let mut r = plain(n);
        r.markers = vec![Marker::Held];
        r.held = Some(HoldReason::EvidenceUnverified);
        r
    }

    /// 9 plain rows, 2 outliers and 1 held row: the spec's prompt example less three plain rows.
    fn twelve() -> Vec<SiteRow> {
        let mut rows: Vec<SiteRow> = (0..9).map(plain).collect();
        rows.extend((100..102).map(outlier));
        rows.push(held(200));
        rows
    }

    /// A row the reviewer merged into another site: it holds a `MergedInto` decision.
    fn merged(n: usize) -> SiteRow {
        let mut r = plain(n);
        r.decision = Some(DecisionView {
            replaces: None,
            id: format!("dec-{n}"),
            state: DecisionState::MergedInto("repo\0other.ts\0fp\x000".to_string()),
            reason: "the same problem".to_string(),
            scope: Scope::Site,
            inherited_from: None,
            decided_by: "zach".to_string(),
            decided_at: "2026-11-03T09:00:00Z".to_string(),
            needed_me: None,
            confirmed_by_client: None,
        });
        r
    }

    /// #1215: the request carries every key the screen read for the node, with each row's held
    /// flag, the rows a decision leaves out included, so the server can refuse a decision over a
    /// row the screen never read or a hold that changed since.
    #[test]
    fn the_request_sends_every_key_the_screen_read() {
        let mut rows: Vec<SiteRow> = (0..3).map(plain).collect();
        rows.push(merged(400));
        rows.push(held(500));
        let plan = batch_plan(
            "sub:X/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        let req = decision_request(&plan, "reviewed", "run-1").unwrap();
        let read: Vec<SeenMember> = rows
            .iter()
            .map(|r| SeenMember {
                decision: r
                    .decision
                    .as_ref()
                    .map(|d| d.id.clone())
                    .unwrap_or_default(),
                severity: r.severity.clone(),
                ..SeenMember::undecided(r.site_key.clone(), r.held.is_some())
            })
            .collect();
        assert_eq!(req.seen_members, Some(read));
        assert!(
            req.seen_members
                .as_ref()
                .is_some_and(|seen| seen.iter().any(|m| m.held)),
            "the held row's flag is sent"
        );
        // A decision on one site names no list.
        let site = site_decision_request(
            &SeenMember::undecided("k", false),
            DecisionState::Confirmed,
            "r",
            "run-1",
        );
        assert_eq!(site.seen_members, None);
    }

    #[test]
    fn batch_plan_counts_exactly_the_sites_the_server_writes() {
        // One of each way a row stays out of a batch (spec U3): every kind of hold, and a row
        // the reviewer merged. Only the plain rows are written.
        let mut rows: Vec<SiteRow> = (0..4).map(plain).collect();
        for (i, reason) in HoldReason::ALL.into_iter().enumerate() {
            let mut r = held(300 + i);
            r.held = Some(reason);
            rows.push(r);
        }
        rows.push(merged(400));
        let merged_key = rows.last().expect("the merged row").site_key.clone();
        let plan = batch_plan(
            "sub:X/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        // A rule group decision covers the major (critical and high) and unsure rows (#611,
        // #1133): the reviewer is shown them with the group. Every other hold still leaves the row
        // out.
        assert_eq!(
            plan.keys.len(),
            4 + 3,
            "the plain rows and the major and unsure rows are written: {plan:?}"
        );
        assert_eq!(
            plan.excluded_held.len(),
            HoldReason::ALL.len() - 3,
            "{plan:?}"
        );
        assert_eq!(plan.excluded_merged, vec![merged_key], "{plan:?}");
        let all = plan.keys.len()
            + plan.excluded_outliers.len()
            + plan.excluded_held.len()
            + plan.excluded_merged.len()
            + plan.already_recorded.len();
        assert_eq!(all, rows.len(), "every member is in exactly one place");
        assert!(
            plan.except()
                .contains(&rows.last().expect("the merged row").site_key),
            "the request leaves the merge out"
        );
        let sentence = plan_sentence(&plan);
        assert!(
            sentence.starts_with("This writes 7 site records."),
            "{sentence}"
        );
        assert!(
            sentence.contains(&format!(
                "{} held rows are excluded.",
                HoldReason::ALL.len() - 3
            )),
            "{sentence}"
        );
        assert!(sentence.contains("1 merged row is excluded."), "{sentence}");
    }

    /// A row the gate holds only because it is critical or unsure and has no decision.
    fn needs_own_decision(n: usize, reason: HoldReason) -> SiteRow {
        let mut r = held(n);
        r.held = Some(reason);
        r
    }

    #[test]
    fn a_fix_or_rule_group_plan_covers_critical_and_unsure_rows() {
        let rows = vec![
            plain(0),
            needs_own_decision(1, HoldReason::CriticalWithoutDecision),
            needs_own_decision(2, HoldReason::UnsureWithoutDecision),
            held(3),
        ];
        for node in ["fix:0123456789ab", "sub:X/1"] {
            let plan = batch_plan(node, &DecisionState::Confirmed, &rows, &BTreeSet::new());
            assert_eq!(plan.keys.len(), 3, "{node}: {plan:?}");
            assert_eq!(plan.excluded_held, vec![rows[3].site_key.clone()], "{node}");
            let sentence = plan_sentence(&plan);
            assert!(
                sentence.contains("2 major or unsure rows are covered by this decision."),
                "{node}: {sentence}"
            );
        }
    }

    /// #1133: a high the gate holds for a decision of its own is covered by its Fix or rule group
    /// like a critical, and the sentence says "major".
    #[test]
    fn a_fix_plan_covers_a_held_high_and_says_major() {
        let rows = vec![
            plain(0),
            needs_own_decision(1, HoldReason::HighWithoutDecision),
            needs_own_decision(2, HoldReason::CriticalWithoutDecision),
        ];
        let plan = batch_plan(
            "fix:0123456789ab",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys.len(), 3, "{plan:?}");
        let sentence = plan_sentence(&plan);
        assert!(
            sentence.contains("2 major or unsure rows are covered by this decision."),
            "{sentence}"
        );
        let plan = batch_plan(
            "rule:SEC-1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys.len(), 1, "{plan:?}");
    }

    /// A critical outlier the reviewer did not tick stays out of a Fix decision, so the gate still
    /// asks for its own decision.
    #[test]
    fn a_critical_outlier_stays_out_of_a_fix_plan_unless_ticked() {
        let mut crit = outlier(100);
        crit.held = Some(HoldReason::CriticalWithoutDecision);
        let rows = vec![plain(0), crit.clone()];
        let plan = batch_plan(
            "fix:0123456789ab",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(
            plan.excluded_outliers,
            vec![crit.site_key.clone()],
            "{plan:?}"
        );
        assert!(plan.except().contains(&crit.site_key));
    }

    /// A rule, an area and a place decision still leave them out.
    #[test]
    fn other_nodes_still_leave_critical_and_unsure_rows_out() {
        let rows = vec![
            plain(0),
            needs_own_decision(1, HoldReason::CriticalWithoutDecision),
            needs_own_decision(2, HoldReason::UnsureWithoutDecision),
        ];
        for node in ["rule:SEC-1", "cat:security", "n"] {
            let plan = batch_plan(node, &DecisionState::Confirmed, &rows, &BTreeSet::new());
            assert_eq!(plan.keys.len(), 1, "{node}: {plan:?}");
            assert_eq!(plan.excluded_held.len(), 2, "{node}");
        }
    }

    /// The reviewer's own decision record on a row.
    fn own_record(n: usize, state: DecisionState) -> DecisionView {
        DecisionView {
            replaces: None,
            id: format!("dec-own-{n}"),
            state,
            reason: "my call".to_string(),
            scope: Scope::Site,
            inherited_from: None,
            decided_by: "zach".to_string(),
            decided_at: "2026-11-03T09:00:00Z".to_string(),
            needed_me: None,
            confirmed_by_client: None,
        }
    }

    /// A critical or unsure row the reviewer decided on the row itself.
    fn decided_on_its_own(n: usize) -> SiteRow {
        let mut r = plain(n);
        r.needs_own_decision = true;
        r.decided_alone = true;
        r.decision = Some(own_record(n, DecisionState::Ignored));
        r
    }

    /// The prompt counts what the server writes: a critical row already decided alone is left as
    /// it is by a Fix or rule group decision.
    #[test]
    fn a_fix_plan_leaves_a_critical_row_decided_alone_as_it_is() {
        let rows = vec![plain(0), decided_on_its_own(1)];
        for node in ["fix:0123456789ab", "sub:X/1"] {
            let plan = batch_plan(node, &DecisionState::Confirmed, &rows, &BTreeSet::new());
            assert_eq!(
                plan.keys,
                vec![rows[0].site_key.clone()],
                "{node}: {plan:?}"
            );
            assert_eq!(plan.decided_alone, vec![rows[1].site_key.clone()], "{node}");
            assert!(plan.except().contains(&rows[1].site_key), "{node}");
            let sentence = plan_sentence(&plan);
            assert!(
                sentence.starts_with("This writes 1 site record."),
                "{sentence}"
            );
            assert!(
                sentence.contains("1 row kept its own decision."),
                "{sentence}"
            );
        }
    }

    /// A group or Fix decision never changes a row the reviewer decided alone, whatever its
    /// severity (PO ruling on #611): every node kind leaves it, and the prompt says so.
    #[test]
    fn every_node_leaves_a_non_critical_row_decided_alone_and_says_so() {
        let mut own = plain(1);
        own.decided_alone = true;
        own.decision = Some(own_record(1, DecisionState::Ignored));
        assert!(!own.needs_own_decision);
        let rows = vec![plain(0), own.clone()];
        for node in [
            "fix:0123456789ab",
            "sub:X/1",
            "rule:SEC-1",
            "cat:security",
            "n",
        ] {
            let plan = batch_plan(node, &DecisionState::Confirmed, &rows, &BTreeSet::new());
            assert_eq!(
                plan.keys,
                vec![rows[0].site_key.clone()],
                "{node}: {plan:?}"
            );
            assert_eq!(plan.decided_alone, vec![own.site_key.clone()], "{node}");
            assert!(plan.except().contains(&own.site_key), "{node}");
            let sentence = plan_sentence(&plan);
            assert!(
                sentence.contains("1 row kept its own decision."),
                "{node}: {sentence}"
            );
        }
        let many = vec![plain(0), own.clone(), {
            let mut o = plain(2);
            o.decided_alone = true;
            o.decision = Some(own_record(2, DecisionState::Ignored));
            o
        }];
        let plan = batch_plan(
            "fix:0123456789ab",
            &DecisionState::Confirmed,
            &many,
            &BTreeSet::new(),
        );
        assert!(plan_sentence(&plan).contains("2 rows kept their own decision."));
    }

    /// When every row of the group kept its own decision there is nothing to write, and the
    /// message says that is why.
    #[test]
    fn nothing_to_write_names_the_rows_that_kept_their_own_decision() {
        let mut own = plain(1);
        own.decided_alone = true;
        own.decision = Some(own_record(1, DecisionState::Ignored));
        let plan = batch_plan(
            "sub:X/1",
            &DecisionState::Confirmed,
            &[own],
            &BTreeSet::new(),
        );
        let err = decision_request(&plan, "r", "insp-1").unwrap_err();
        assert_eq!(err, BatchError::NothingToWrite);
        assert!(
            err.message().contains("kept its own decision"),
            "{}",
            err.message()
        );
    }

    /// A row decided alone by a severity edit has no decision record of its own; the server says it
    /// was decided alone, leaves it out and does not offer it, so the plan counts none as kept own.
    #[test]
    fn a_critical_row_decided_by_a_severity_edit_is_left_as_it_is() {
        let mut edited = plain(1);
        edited.needs_own_decision = true;
        edited.decided_alone = true;
        assert!(edited.decision.is_none(), "no record, only the edit");
        let rows = vec![plain(0), edited.clone()];
        let plan = batch_plan(
            "fix:0123456789ab",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert!(
            plan.decided_alone.is_empty(),
            "no record to replace, so no kept-own offer: {plan:?}"
        );
        assert!(plan.except().contains(&edited.site_key), "{plan:?}");
        assert_eq!(plan.keys.len(), 1);
        let sentence = plan_sentence(&plan);
        assert!(!sentence.contains("kept its own decision"), "{sentence}");
    }

    /// A non-critical row decided only by a severity edit is left out of the batch and not counted
    /// as kept own: the server's offer leaves it out too, since there is no record to replace.
    #[test]
    fn a_row_decided_only_by_a_severity_edit_is_left_out_but_not_counted_as_kept_own() {
        let mut edited = plain(1);
        edited.decided_alone = true;
        assert!(!edited.needs_own_decision);
        assert!(edited.decision.is_none(), "no record, only the edit");
        let rows = vec![plain(0), edited.clone()];
        let plan = batch_plan(
            "fix:0123456789ab",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys, vec![rows[0].site_key.clone()], "{plan:?}");
        assert!(
            plan.decided_alone.is_empty(),
            "the plan must not count a severity edit as a kept-own record: {plan:?}"
        );
        assert!(plan.except().contains(&edited.site_key), "{plan:?}");
        let sentence = plan_sentence(&plan);
        assert!(!sentence.contains("kept its own decision"), "{sentence}");
        assert!(
            sentence.contains("1 row is decided by a severity edit and is left as it is."),
            "{sentence}"
        );
    }

    /// Rows whose group decision does not count any more: the same decision on the group covers
    /// them, the major one is shown first, the sentence says it, and the request names the record
    /// that stands there. A rule leaves the major one out as before.
    #[test]
    fn the_same_decision_covers_a_row_whose_group_decision_stopped_counting() {
        use camerata_api_types::decisions::WhyStopped;
        use camerata_api_types::review_view::StoppedDecisionView;
        let node = "sub:SEC-1/0";
        let decided = data().rows.iter().find_map(|r| r.decision.clone()).unwrap();
        let decided = DecisionView {
            state: DecisionState::Confirmed,
            inherited_from: Some("dec-000009".to_string()),
            ..decided
        };
        let plain = data()
            .rows
            .iter()
            .find(|r| r.markers.is_empty() && r.decision.is_none() && r.stage2.is_some())
            .unwrap();
        let row = |n: usize, stopped: bool| {
            let mut r = plain.clone();
            r.site_key = format!("k{n}");
            r.held = None;
            r.needs_own_decision = false;
            r.decided_alone = false;
            r.severity = "medium".to_string();
            if stopped {
                r.severity = "high".to_string();
                r.held = Some(HoldReason::HighWithoutDecision);
                r.needs_own_decision = true;
                r.stopped_decision = Some(StoppedDecisionView {
                    decision: decided.clone(),
                    why: WhyStopped::SeverityWentUp,
                });
            } else {
                r.decision = Some(decided.clone());
            }
            r
        };
        let rows = [row(0, false), row(1, true)];
        let plan = batch_plan(node, &DecisionState::Confirmed, &rows, &BTreeSet::new());
        assert_eq!(plan.keys, ["k1"], "{plan:?}");
        assert_eq!(plan.already_recorded, ["k0"]);
        assert_eq!(plan.asked_again, ["k1"]);
        assert_eq!(plan.major.len(), 1, "shown before the decision");
        let said = plan_sentence(&plan);
        let again =
            " 1 row is decided again: the earlier decision of its group does not count any more.";
        assert!(said.contains(again), "{said}");
        let seen: Vec<&str> = plan.seen.iter().map(|m| m.decision.as_str()).collect();
        assert_eq!(seen, [&decided.id, &decided.id]);

        let rule = batch_plan(
            "rule:SEC-1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert!(rule.keys.is_empty() && rule.asked_again.is_empty());
        assert_eq!(rule.excluded_held, ["k1"]);

        // The table and the side pane say it, and the row is under Unresolved.
        let cell = crate::tree::decision_cell(&rows[1]);
        assert_eq!(cell.label, "Unresolved");
        assert_eq!(cell.note.as_deref(), Some(crate::tree::DECIDE_AGAIN));
        let tab = crate::tree::views::tab_of(&rows[1]);
        assert_eq!(tab, crate::tree::views::StateTab::Unresolved);
        let said = crate::edits::decision_line(&rows[1], &Default::default()).text;
        let why = "Unresolved \u{b7} needs a decision again: its severity went up after the group \
                   was decided. It was Confirmed";
        assert!(said.starts_with(why), "{said}");
        // Decided again: the row says the new decision at once, and nothing of the earlier one.
        let mut now = rows[1].clone();
        crate::tree::after_decision::put_waiting(&mut now, &Some(decided.clone()));
        assert!(now.stopped_decision.is_none() && now.decision.is_some());
    }

    /// A severity set on this same group is no decision of a row's own: the group's goes on top. The
    /// plan names those rows by severity, and the critical ones as in every group decision. The
    /// same row stays as it is under another group, with a severity of its own, and as an outlier.
    #[test]
    fn a_severity_set_on_the_group_is_covered_by_its_decision_and_named() {
        let here = "fix:0123456789ab";
        let set = |i: usize, severity: &str, on: Option<&str>| {
            let mut r = plain(i);
            r.severity = severity.to_string();
            r.needs_own_decision = severity == "critical";
            r.decided_alone = true;
            r.severity_set_on = on.map(str::to_string);
            r
        };
        let mut odd = outlier(100);
        odd.needs_own_decision = true;
        odd.decided_alone = true;
        odd.severity_set_on = Some(here.to_string());
        let rows = vec![
            plain(0),
            set(1, "medium", Some(here)),
            set(2, "critical", Some(here)),
            set(3, "medium", Some(here)),
            set(4, "medium", Some("sub:OTHER/1")),
            set(5, "medium", None),
            odd,
        ];
        let plan_of = |node: &str, rows: &[SiteRow]| {
            batch_plan(node, &DecisionState::Confirmed, rows, &BTreeSet::new())
        };
        let key = |i: usize| rows[i].site_key.clone();
        let plan = plan_of(here, &rows);
        assert_eq!(plan.keys, [key(0), key(1), key(2), key(3)], "{plan:?}");
        assert_eq!(plan.excluded_decided_alone, [key(4), key(5)]);
        assert_eq!(plan.excluded_held, [key(6)], "the outlier");
        let major: Vec<&String> = plan.major.iter().map(|m| &m.site_key).collect();
        assert_eq!(major, [&rows[2].site_key], "shown first");
        let said = plan_sentence(&plan);
        assert!(
            said.contains(" 3 rows, their severity was set together: 1 critical, 2 medium."),
            "{said}"
        );
        assert!(said.contains("2 rows are decided by a severity edit"));
        let said = plan_sentence(&plan_of(here, &rows[..2]));
        assert!(
            said.contains(" 1 row, its severity was set with the group: medium."),
            "{said}"
        );

        let other = plan_of("rule:SEC-1", &rows);
        assert_eq!(other.keys, [key(0)], "{other:?}");
        assert!(!plan_sentence(&other).contains("set together"));

        // What the decision was made on goes with it: the server checks the severity too.
        let seen: Vec<&str> = plan.seen.iter().map(|m| m.severity.as_str()).collect();
        assert_eq!(seen[1..4], ["medium", "critical", "medium"]);
    }

    /// The server leaves a critical or unsure outlier out of a Fix or rule group decision whatever
    /// the request says, so ticking it in does not put it in the plan.
    #[test]
    fn a_critical_outlier_is_left_out_of_a_fix_plan_even_when_ticked() {
        let mut odd = outlier(100);
        odd.needs_own_decision = true;
        let rows = vec![plain(0), odd.clone()];
        let ticked: BTreeSet<String> = [odd.site_key.clone()].into();
        let plan = batch_plan("sub:X/1", &DecisionState::Confirmed, &rows, &ticked);
        assert_eq!(plan.keys, vec![rows[0].site_key.clone()], "{plan:?}");
        assert!(plan.except().contains(&odd.site_key));
    }

    /// A rule, an area or a place decision leaves every row the gate needs a decision on alone.
    #[test]
    fn other_nodes_leave_a_decided_critical_row_alone_too() {
        let rows = vec![plain(0), decided_on_its_own(1)];
        let plan = batch_plan(
            "rule:SEC-1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys.len(), 1, "{plan:?}");
        assert!(plan.except().contains(&rows[1].site_key));
        // Left out for good, not offered the apply: the gate would not count a rule decision for it.
        assert!(plan.decided_alone.is_empty(), "{plan:?}");
        assert_eq!(plan.excluded_held, vec![rows[1].site_key.clone()]);
        assert!(!plan_sentence(&plan).contains("kept its own decision"));
    }

    /// A critical outlier decided alone is left out of a Fix decision for good and is not offered
    /// the apply, as the server's kept_own leaves it out too.
    #[test]
    fn a_critical_outlier_decided_alone_is_not_offered_the_apply() {
        let mut odd = outlier(100);
        odd.needs_own_decision = true;
        odd.decided_alone = true;
        let rows = vec![plain(0), odd.clone()];
        let plan = batch_plan(
            "fix:0123456789ab",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert!(plan.decided_alone.is_empty(), "{plan:?}");
        assert_eq!(plan.excluded_held, vec![odd.site_key.clone()]);
        assert!(plan.except().contains(&odd.site_key));
    }

    #[test]
    fn node_batch_excludes_outliers_unless_ticked() {
        let rows = twelve();
        let none = BTreeSet::new();
        let plan = batch_plan("sub:X/1", &DecisionState::Confirmed, &rows, &none);
        assert_eq!(plan.keys.len(), 9, "the plain rows");
        assert_eq!(plan.excluded_outliers.len(), 2);
        assert_eq!(plan.ticked_included, 0);

        let mut ticked = BTreeSet::new();
        ticked.insert(rows[9].site_key.clone());
        let plan = batch_plan("sub:X/1", &DecisionState::Confirmed, &rows, &ticked);
        assert_eq!(plan.keys.len(), 10, "one outlier ticked in");
        assert!(plan.keys.contains(&rows[9].site_key));
        assert_eq!(plan.excluded_outliers, vec![rows[10].site_key.clone()]);
        assert_eq!(plan.ticked_included, 1);
    }

    #[test]
    fn batch_plan_excludes_outliers_unless_ticked_and_always_excludes_held() {
        let mut rows = twelve();
        // A held row that is also an outlier, and ticked: held still wins.
        let mut both = held(300);
        both.markers.push(Marker::Outlier);
        if let Some(s) = both.stage2.as_mut() {
            s.outlier_reason = Some(OutlierReason::InTestCode);
        }
        rows.push(both.clone());
        let ticked: BTreeSet<String> = rows.iter().map(|r| r.site_key.clone()).collect();
        let plan = batch_plan("sub:X/1", &DecisionState::Confirmed, &rows, &ticked);
        assert_eq!(plan.excluded_held.len(), 2, "held rows are always excluded");
        assert!(plan.excluded_held.contains(&both.site_key));
        assert!(!plan.keys.contains(&both.site_key));
        assert_eq!(plan.keys.len(), 11, "9 plain and 2 ticked outliers");
        // Every member is somewhere, once.
        let all = plan.keys.len()
            + plan.excluded_outliers.len()
            + plan.excluded_held.len()
            + plan.already_recorded.len();
        assert_eq!(all, rows.len());
    }

    #[test]
    fn the_prompt_says_how_many_records_and_what_is_left_out() {
        let rows = twelve();
        let plan = batch_plan(
            "sub:X/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(
            plan_sentence(&plan),
            "This writes 9 site records. 2 outliers are excluded unless you tick them. 1 held row is excluded."
        );
        // The spec's example: 12 records, 2 outliers, 1 held row.
        let mut rows: Vec<SiteRow> = (0..12).map(plain).collect();
        rows.extend((100..102).map(outlier));
        rows.push(held(200));
        let plan = batch_plan(
            "sub:X/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(
            plan_sentence(&plan),
            "This writes 12 site records. 2 outliers are excluded unless you tick them. 1 held row is excluded."
        );
    }

    #[test]
    fn the_sentence_is_singular_where_it_should_be_and_silent_where_it_has_nothing_to_say() {
        let rows = vec![plain(1)];
        let plan = batch_plan("n", &DecisionState::Ignored, &rows, &BTreeSet::new());
        assert_eq!(plan_sentence(&plan), "This writes 1 site record.");
        let rows = vec![plain(1), outlier(2)];
        let plan = batch_plan("n", &DecisionState::Ignored, &rows, &BTreeSet::new());
        assert_eq!(
            plan_sentence(&plan),
            "This writes 1 site record. 1 outlier is excluded unless you tick it."
        );
        let mut ticked = BTreeSet::new();
        ticked.insert(rows[1].site_key.clone());
        let plan = batch_plan("n", &DecisionState::Ignored, &rows, &ticked);
        assert_eq!(
            plan_sentence(&plan),
            "This writes 2 site records. 1 ticked outlier is included."
        );
        assert!(!plan_sentence(&plan).contains('\u{2014}'));
    }

    #[test]
    fn a_member_that_already_holds_this_decision_is_left_as_it_is() {
        let mut rows: Vec<SiteRow> = (0..5).map(plain).collect();
        let decided = data()
            .rows
            .iter()
            .find_map(|r| {
                r.decision
                    .clone()
                    .filter(|d| d.state == DecisionState::Confirmed)
            })
            .unwrap();
        for r in rows.iter_mut().take(3) {
            r.decision = Some(decided.clone());
        }
        let plan = batch_plan("n", &DecisionState::Confirmed, &rows, &BTreeSet::new());
        assert_eq!(plan.keys.len(), 2, "the new members only");
        assert_eq!(plan.already_recorded.len(), 3);
        assert!(
            plan_sentence(&plan).contains("3 already hold this decision and are left as they are.")
        );
        // A different decision is not "already recorded": the new one is written.
        let other = batch_plan("n", &DecisionState::Ignored, &rows, &BTreeSet::new());
        assert_eq!(other.keys.len(), 5);
    }

    #[test]
    fn stale_chip_shows_the_prior_value_and_applies_nothing() {
        // The row's earlier decision no longer applies: the row is Unresolved, the chip names
        // what it was, and a batch treats the row as undecided.
        let row = data()
            .rows
            .iter()
            .find(|r| r.stale_decision.is_some() && r.decision.is_none())
            .cloned()
            .expect("a stale-decision row");
        let prior = row.stale_decision.as_ref().unwrap().state.clone();
        let chip = crate::tree::marker_chips(&row)
            .into_iter()
            .find(|c| c.class == "mark-stale")
            .expect("the stale chip");
        assert_eq!(
            chip.label,
            format!("stale: was {}", crate::tree::decision_label(&prior))
        );
        let cell = crate::tree::decision_cell(&row);
        assert_eq!(cell.label, "Unresolved", "nothing was applied");
        let plan = batch_plan("n", &prior, std::slice::from_ref(&row), &BTreeSet::new());
        assert!(
            plan.already_recorded.is_empty(),
            "the stale record counts for nothing"
        );
        assert_eq!(plan.keys, vec![row.site_key.clone()]);
    }

    #[test]
    fn the_request_is_a_node_scope_decision_that_lists_what_it_leaves_out() {
        let rows = twelve();
        let plan = batch_plan(
            "sub:X/1",
            &DecisionState::FalsePositive,
            &rows,
            &BTreeSet::new(),
        );
        let req = decision_request(&plan, "  same test fixture  ", "insp-7").unwrap();
        assert_eq!(req.scope, Scope::Node("sub:X/1".to_string()));
        assert_eq!(req.state, DecisionState::FalsePositive);
        assert_eq!(req.reason, "same test fixture");
        assert_eq!(req.run_id, "insp-7");
        let mut want: Vec<String> = vec![
            rows[9].site_key.clone(),
            rows[10].site_key.clone(),
            rows[11].site_key.clone(),
        ];
        want.sort();
        assert_eq!(req.except, want, "the two outliers and the held row");
    }

    #[test]
    fn a_group_decision_without_a_reason_shows_no_empty_quotes() {
        let mut d = NodeDecisionSummary {
            id: "dec-1".into(),
            state: DecisionState::Confirmed,
            reason: "read them".into(),
            decided_at: "2026-11-04T09:00:00Z".into(),
            covered: 4,
            left_out: 1,
            kept_own: 0,
        };
        let noted = group_decision_note(&d);
        assert!(noted.ends_with("4 sites covered, 1 left out. \u{201c}read them\u{201d}"));
        d.reason.clear();
        assert!(group_decision_note(&d).ends_with("1 left out."));
    }

    #[test]
    fn a_batch_needs_a_reason_unless_it_confirms_and_something_to_write() {
        let rows = twelve();
        for state in [
            DecisionState::Ignored,
            DecisionState::FalsePositive,
            DecisionState::TechDebtNow,
            DecisionState::TechDebtLater,
        ] {
            let plan = batch_plan("n", &state, &rows, &BTreeSet::new());
            let refused = decision_request(&plan, "   ", "r").unwrap_err();
            assert_eq!(refused, BatchError::ReasonRequired, "{state:?}");
        }
        let plan = batch_plan("n", &DecisionState::Confirmed, &rows, &BTreeSet::new());
        let bare = decision_request(&plan, "   ", "r").unwrap();
        assert_eq!(bare.reason, "");
        let noted = decision_request(&plan, "read them", "r").unwrap();
        assert_eq!(noted.reason, "read them");
        assert_eq!(bare.except, noted.except, "what it covers is the same");
        let only_held = vec![held(1), held(2)];
        let empty = batch_plan("n", &DecisionState::Confirmed, &only_held, &BTreeSet::new());
        assert!(empty.is_empty());
        assert_eq!(
            decision_request(&empty, "reason", "r").unwrap_err(),
            BatchError::NothingToWrite
        );
        assert!(!BatchError::NothingToWrite.message().contains('\u{2014}'));
    }

    #[test]
    fn tech_debt_at_a_node_is_the_later_bucket_and_a_merge_has_no_node_form() {
        assert_eq!(
            decision_state_for(TriageState::TechDebt),
            Some(DecisionState::TechDebtLater)
        );
        assert_eq!(decision_state_for(TriageState::MergedInto), None);
        assert_eq!(decision_state_for(TriageState::Unresolved), None);
        assert_eq!(
            decision_state_for(TriageState::Confirmed),
            Some(DecisionState::Confirmed)
        );
    }

    #[test]
    fn a_thrown_out_node_or_an_empty_one_takes_no_batch() {
        let nodes = &data().tree.nodes;
        let thrown = nodes
            .iter()
            .find(|n| n.thrown_out)
            .expect("a thrown-out node");
        assert!(!batch_allowed(thrown));
        assert!(batch_blocked_reason(thrown).is_some());
        let normal = nodes
            .iter()
            .find(|n| !n.thrown_out && n.counts.sites > 0)
            .unwrap();
        assert!(batch_allowed(normal));
        assert_eq!(batch_blocked_reason(normal), None);
    }

    #[test]
    fn spending_an_undo_keeps_its_words_until_the_write_succeeds() {
        let mut undo = TreeUndo::for_batch("d", 3, TriageState::Confirmed, 1_000);
        undo.spend();
        assert!(undo.used && !undo.done);
        assert_eq!(undo.seconds_left(2_000), None);
        assert_eq!(
            undo.message, "3 rows confirmed.",
            "a failed undo claims nothing"
        );
        undo.mark_undone();
        assert!(undo.done);
        assert_eq!(undo.message, "Undone.");
    }

    #[test]
    fn the_undo_bar_names_the_count_and_lasts_five_seconds() {
        let undo = TreeUndo::for_batch("dec-000007", 12, TriageState::Confirmed, 1_000);
        assert_eq!(undo.message, "12 rows confirmed.");
        assert_eq!(undo.decision_id, "dec-000007");
        assert_eq!(undo.seconds_left(1_000), Some(5));
        assert_eq!(undo.seconds_left(3_500), Some(3));
        assert_eq!(undo.seconds_left(5_999), Some(1));
        assert_eq!(undo.seconds_left(6_000), None, "closed at five seconds");
        assert_eq!(
            TreeUndo::for_batch("d", 1, TriageState::Ignored, 0).message,
            "1 row ignored."
        );
        assert_eq!(
            TreeUndo::for_site("d", TriageState::FalsePositive, 0).message,
            "1 row marked false positive."
        );
    }

    fn node_with_summary(summary: Option<&str>) -> TreeNodeView {
        let mut n = data().tree.nodes[0].clone();
        n.summary = summary.map(str::to_string);
        n.summary_edit = None;
        n
    }

    #[test]
    fn edit_requires_a_reason_and_posts_to_the_edits_route_keyed_by_the_node() {
        let node = node_with_summary(Some("The model's reading."));
        let req =
            summary_edit_request(&node, "  The reviewer's reading.  ", " why ", "insp-3").unwrap();
        assert_eq!(req.key, node.id, "keyed by the node id (U4)");
        assert_eq!(req.field, EditField::Summary);
        assert_eq!(req.new, "The reviewer's reading.");
        assert_eq!(req.reason, "why");
        assert_eq!(req.run_id, "insp-3");
        assert_eq!(
            summary_edit_request(&node, "A new one", "  ", "r").unwrap_err(),
            SummaryEditError::ReasonRequired
        );
        assert_eq!(
            summary_edit_request(&node, "   ", "why", "r").unwrap_err(),
            SummaryEditError::Empty
        );
        assert_eq!(
            summary_edit_request(&node, " The model's reading. ", "why", "r").unwrap_err(),
            SummaryEditError::Unchanged
        );
    }

    #[test]
    fn a_stale_summary_edit_is_shown_beside_the_summary_and_applies_nothing() {
        let mut node = node_with_summary(Some("The model's new reading."));
        assert_eq!(stale_summary_note(&node), None);
        node.summary_edit = Some(camerata_api_types::review_view::EditView {
            id: "edit-000001".into(),
            field: EditField::Summary,
            old: "The model's old reading.".into(),
            new: "My reading.".into(),
            reason: "r".into(),
            by: "zach".into(),
            at: "2026-11-04T09:00:00Z".into(),
            stale: true,
            current_value: "The model's new reading.".into(),
            reapplied_from: None,
        });
        let note = stale_summary_note(&node).unwrap();
        assert!(note.contains("My reading."), "{note}");
        assert_eq!(
            summary_text(&node),
            "The model's new reading.",
            "the summary is still the model's"
        );
        node.summary_edit.as_mut().unwrap().stale = false;
        assert_eq!(stale_summary_note(&node), None);
    }

    /// #1544: the bar remembers which rows each of its records decided, so an undo takes them
    /// out of the review timer's log; a half-done undo leaves the rows of what is left.
    #[test]
    fn the_undo_bar_carries_the_rows_its_records_decided_for_the_review_timer() {
        let bar = TreeUndo::for_batch("node-rec", 2, TriageState::Confirmed, 0)
            .with_also_revoke(vec!["head-rec".to_string()], "RULE-H")
            .with_timed_rows(
                vec!["a".to_string(), "b".to_string()],
                vec!["h".to_string()],
            );
        assert_eq!(bar.all_timed_rows(), vec!["a", "b", "h"]);
        // The place record was revoked, the head's was not: what is left decided the head only.
        let left = bar
            .left_after_partial_undo(&["head-rec".to_string()], 10)
            .expect("a bar for what is left");
        assert_eq!(left.timed_rows, vec!["h".to_string()]);
        assert!(left.also_timed_rows.is_empty());
        assert_eq!(left.all_timed_rows(), vec!["h"]);
        // A bar made with no rows (the Escalations lane) times nothing.
        assert!(TreeUndo::for_site("x", TriageState::Ignored, 0)
            .all_timed_rows()
            .is_empty());
    }

    /// The critical, high and unsure rows a group decision writes are named in the plan, and a
    /// row of another button's list is in neither the writing nor the names (#1624).
    #[test]
    fn the_plan_names_its_major_rows_and_leaves_the_rows_of_other_lists_alone() {
        use super::super::views::ViewState;
        use crate::triage::KindSurface;
        let mut rows: Vec<SiteRow> = crate::tree::tests::data()
            .rows
            .iter()
            .filter(|r| {
                r.markers.is_empty()
                    && r.decision.is_none()
                    && r.held.is_none()
                    && ViewState::over(KindSurface::Queue).is_over(r)
            })
            .take(3)
            .cloned()
            .collect();
        assert_eq!(rows.len(), 3);
        rows[0].needs_own_decision = true;
        rows[1].needs_own_decision = true;
        rows[1].kind = Some(
            serde_json::from_value(serde_json::json!({
                "kind": "convention_observed",
                "convention_option_id": "o", "convention_label": "One way",
            }))
            .expect("a kind"),
        );
        let mut plan = batch_plan(
            "sub:R/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys.len(), 3);
        assert_eq!(plan.major.len(), 2);
        leave_out_other_lists(&mut plan, &rows, &ViewState::over(KindSurface::Queue));
        assert_eq!(plan.keys.len(), 2);
        assert_eq!(plan.major.len(), 1);
        assert_eq!(plan.major[0].site_key, rows[0].site_key);
        assert_eq!(plan.except(), vec![rows[1].site_key.clone()]);
        assert!(plan_sentence(&plan).contains("1 row is on another list and is left as it is."));
        // A table with no button above it is over every row.
        let mut all = batch_plan(
            "sub:R/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        leave_out_other_lists(&mut all, &rows, &ViewState::default());
        assert_eq!(all.keys.len(), 3);

        // A row that keeps the reviewer's own decision is named for "Apply to them too".
        rows[0].decided_alone = true;
        rows[0].decision = crate::tree::tests::data()
            .rows
            .iter()
            .filter_map(|r| r.decision.clone())
            .find(|d| has_own_record(Some(d)));
        assert!(rows[0].decision.is_some());
        let plan = batch_plan(
            "sub:R/1",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        let kept = [rows[0].site_key.clone()];
        assert_eq!(plan.decided_alone, kept);
        assert_eq!(major_among(&plan, &kept)[0].site_key, kept[0]);
        assert!(major_among(&plan, &[]).is_empty());
    }
}
