//! The Place in the lanes (D2): what a row that carries other rules shows and decides.
//!
//! A place with two or more problem rows is one decision, `place:<id>`, written as one record per
//! rule. The pieces here are the pure judgments the lanes draw: the "+N also match" chip, the
//! plan a place decision makes (which rules it writes, which it leaves out and why), the sentence
//! that names them all, and the ticks that leave a carried rule out.

use std::collections::{BTreeMap, BTreeSet};

use camerata_api_types::decisions::{DecisionState, SeenMember};
use camerata_api_types::review_view::{CarriedRuleView, SiteRow};

use super::batch::{has_own_record, BatchPlan, LeftOutWhy, PlanRule};
use super::{base_name, thousands, Chip};

/// The kind tag a rule is named with in a prompt.
fn kind_tag(kind: Option<&camerata_api_types::audit::FindingKind>) -> &'static str {
    camerata_api_types::audit::FindingKind::tag_or_unspecified(kind)
}

/// The "+N also match" chip of a row that carries other rules at its place. The tooltip lists
/// every carried rule with its severity.
pub fn also_match_chip(row: &SiteRow) -> Option<Chip> {
    if row.carries.is_empty() {
        return None;
    }
    let n = row.carries.len();
    Some(Chip {
        class: "mark-also",
        label: format!("+{n} also match"),
        tip: std::iter::once(camerata_api_types::triage_words::ALSO_MATCH.to_string())
            .chain(row.carries.iter().map(|c| {
                format!(
                    "{} ({}, {})",
                    c.rule_id,
                    c.severity,
                    kind_tag(c.kind.as_ref())
                )
            }))
            .collect::<Vec<_>>()
            .join("\n"),
    })
}

/// The line a carried row shows in place of a headline: `carried by SEC-A at a.rs:5`.
pub fn carried_pointer(row: &SiteRow) -> Option<String> {
    let by = row.carried_by.as_ref()?;
    Some(format!(
        "carried by {} at {}:{}",
        by.rule_id,
        base_name(&by.path),
        by.line
    ))
}

/// The sentence under a carried row's Decision cell when it holds no decision of its own yet.
pub fn carried_decision_note(row: &SiteRow) -> Option<String> {
    let by = row.carried_by.as_ref()?;
    if row.decision.is_some() || row.stopped_decision.is_some() {
        return None;
    }
    Some(if by.decided {
        "left out of the place decision".to_string()
    } else {
        format!("decided with {} unless alone", by.rule_id)
    })
}

/// One carried rule as the carrier's pane lists it, in words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CarriedLine {
    /// `Y`, `N`, `?` or `unread`: stage 1's answer about the rule.
    pub stage1: &'static str,
    /// Why it is an escalation candidate and its rank, when it is one.
    pub escalation: Option<String>,
    /// The decision the rule stands under, or `Unresolved`; `inherited` when it came from the
    /// place's own decision.
    pub decision: String,
    pub inherited: bool,
    /// Why the gate holds it, in words.
    pub hold: Option<String>,
}

/// The words of a carried rule's line in "Also matches at this place".
pub fn carried_line(rule: &CarriedRuleView) -> CarriedLine {
    CarriedLine {
        stage1: match rule.stage1_real.as_str() {
            "yes" => "Y",
            "no" => "N",
            "unclear" => "?",
            _ => "unread",
        },
        escalation: rule.escalation_reason.map(|r| match rule.escalation_rank {
            Some(rank) => format!("escalation candidate: {} #{rank}", r.phrase()),
            None => format!("escalation candidate: {}", r.phrase()),
        }),
        decision: match (&rule.decision, &rule.stopped_decision) {
            (Some(d), _) => super::decision_label(&d.state).to_string(),
            (None, Some(_)) => format!("Unresolved, {}", super::DECIDE_AGAIN),
            (None, None) => "Unresolved".to_string(),
        },
        inherited: rule
            .decision
            .as_ref()
            .is_some_and(|d| d.inherited_from.is_some()),
        hold: rule.held.map(|h| h.phrase().to_string()),
    }
}

/// The ticks of the rules a place decision covers. A carried rule starts ticked; unticking it
/// leaves it out. A held rule is locked unticked: the gate needs a ruling on it by name.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaceTicks {
    pub unticked: BTreeSet<String>,
}

impl PlaceTicks {
    /// Whether the carried rule would be covered by the next place decision.
    pub fn is_ticked(&self, rule: &CarriedRuleView) -> bool {
        rule.held.is_none() && !rule.needs_own_decision && !self.unticked.contains(&rule.site_key)
    }

    /// Tick or untick a carried rule. A held rule cannot be ticked: returns false.
    pub fn toggle(&mut self, rule: &CarriedRuleView) -> bool {
        if rule.held.is_some() || rule.needs_own_decision {
            return false;
        }
        if !self.unticked.remove(&rule.site_key) {
            self.unticked.insert(rule.site_key.clone());
        }
        true
    }
}

/// The plan for deciding `state` at the place `carrier` heads. Pure: it reads only the carrier's
/// own row and the rules it lists, so it needs no page of sites.
pub fn place_plan(
    carrier: &SiteRow,
    state: &DecisionState,
    unticked: &BTreeSet<String>,
) -> BatchPlan {
    let mut plan = BatchPlan {
        node: carrier.place_id.clone(),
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
        covers_needing_decision: 0,
        carried_elsewhere: 0,
        ruling_scope: None,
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
        seen: if carrier.place_members.is_empty() {
            std::iter::once(super::batch::seen_member(carrier))
                .chain(carrier.carries.iter().map(|c| {
                    SeenMember {
                        decision: c
                            .decision_in_force()
                            .map_or(String::new(), |d| d.id.clone()),
                        severity: c.severity.clone(),
                        ..SeenMember::undecided(&c.site_key, c.held.is_some())
                    }
                }))
                .collect()
        } else {
            carrier.place_members.clone()
        },
        // The members the server names too: one that was ruled out by name is carried by nothing,
        // and **Apply to them too** can still offer it.
        severities: carrier
            .place_members
            .iter()
            .filter(|m| !m.severity.is_empty())
            .map(|m| (m.key.clone(), m.severity.clone()))
            .chain(std::iter::once((
                carrier.site_key.clone(),
                carrier.severity.clone(),
            )))
            .chain(
                carrier
                    .carries
                    .iter()
                    .map(|c| (c.site_key.clone(), c.severity.clone())),
            )
            .collect(),
        // A place is one spot in one file, so every rule it carries is in the carrier's repo.
        groups: std::iter::once((carrier.site_key.clone(), carrier.rule_id.clone()))
            .chain(
                carrier
                    .carries
                    .iter()
                    .map(|c| (c.site_key.clone(), c.rule_id.clone())),
            )
            .map(|(key, rule)| (key, crate::review_timer::group_key(&carrier.repo, &rule)))
            .collect(),
    };
    // The carrier, then what it carries, each as (key, rule, held, decision, may be unticked).
    struct Member<'a> {
        key: &'a str,
        rule: PlanRule,
        held: Option<camerata_api_types::review_view::HoldReason>,
        /// The gate needs a decision on the row by name: a place decision leaves it alone.
        needs_own: bool,
        /// The reviewer decided the row on the row itself: a place decision never changes it.
        decided_alone: bool,
        /// Its severity was set on this same place: no decision of the row's own.
        severity_set_here: bool,
        /// Whether that decision is the row's own record, which an apply-to-kept can replace.
        own_record: bool,
        decision: Option<&'a DecisionState>,
        carried: bool,
    }
    let set_here = |on: Option<&String>| on == Some(&carrier.place_id);
    let mut members = vec![Member {
        key: &carrier.site_key,
        rule: PlanRule {
            rule_id: carrier.rule_id.clone(),
            severity: carrier.severity.clone(),
            kind: kind_tag(carrier.kind.as_ref()),
        },
        held: carrier.held,
        needs_own: carrier.needs_own_decision,
        decided_alone: carrier.decided_alone && !set_here(carrier.severity_set_on.as_ref()),
        severity_set_here: set_here(carrier.severity_set_on.as_ref()),
        own_record: has_own_record(carrier.decision.as_ref()),
        decision: carrier.decision.as_ref().map(|d| &d.state),
        carried: false,
    }];
    members.extend(carrier.carries.iter().map(|c| Member {
        key: &c.site_key,
        rule: PlanRule {
            rule_id: c.rule_id.clone(),
            severity: c.severity.clone(),
            kind: kind_tag(c.kind.as_ref()),
        },
        held: c.held,
        needs_own: c.needs_own_decision,
        decided_alone: c.decided_alone && !set_here(c.severity_set_on.as_ref()),
        severity_set_here: set_here(c.severity_set_on.as_ref()),
        own_record: has_own_record(c.decision.as_ref()),
        decision: c.decision.as_ref().map(|d| &d.state),
        carried: true,
    }));
    for m in members {
        let key = m.key.to_string();
        if let Some(hold) = m.held {
            plan.excluded_held.push(key);
            plan.left_out
                .push((m.rule, LeftOutWhy::Held(hold.phrase().to_string())));
        } else if m.decided_alone && !m.needs_own {
            let why = if m.own_record {
                plan.decided_alone.push(key);
                LeftOutWhy::KeptOwn
            } else {
                plan.excluded_decided_alone.push(key);
                LeftOutWhy::SeverityEdit
            };
            plan.left_out.push((m.rule, why));
        } else if m.needs_own {
            // Left out of a place decision whatever its state (the gate counts none for it), but a
            // row the reviewer already ruled on by name is said to have its own decision, not to
            // still need one.
            plan.excluded_held.push(key);
            let why = if m.decided_alone {
                if m.own_record {
                    LeftOutWhy::KeptOwn
                } else {
                    LeftOutWhy::SeverityEdit
                }
            } else {
                LeftOutWhy::Held("major or unsure, needs a decision of its own".to_string())
            };
            plan.left_out.push((m.rule, why));
        } else if matches!(m.decision, Some(DecisionState::MergedInto(_))) {
            plan.excluded_merged.push(key);
            plan.left_out.push((m.rule, LeftOutWhy::Merged));
        } else if m.carried && unticked.contains(&key) {
            plan.excluded_unticked.push(key);
            plan.left_out.push((m.rule, LeftOutWhy::Unticked));
        } else if m.decision == Some(state) {
            plan.already_recorded.push(key);
            plan.left_out.push((m.rule, LeftOutWhy::Already));
        } else {
            if m.severity_set_here {
                plan.note_severity_set_here(&m.rule.severity, &key);
            }
            plan.keys.push(key);
            plan.written.push(m.rule);
        }
    }
    plan
}

/// Whether a carried rule is rated High or Critical: a ruling on the whole place may not close it.
fn is_high_or_critical(rule: &CarriedRuleView) -> bool {
    camerata_api_types::decisions::whole_place_blocked(&rule.severity)
}

/// The plan for a ruling at the place `carrier` heads, with what the ruling is about.
///
/// For a closing state (False positive, Ignored) a ruling is about ONE rule unless the reviewer
/// chose, on purpose, "nothing is wrong at this place for any rule" (`whole_place`):
///
/// * `whole_place == false`: every carried rule starts unticked, so only the carrier's record is
///   written and the other rules stay open (the request says `this_rule`);
/// * `whole_place == true`: the reviewer's ticks apply, except that a carried rule rated High or
///   Critical is left out whatever the ticks say (it needs a ruling by name); the request says
///   `whole_place`. A held head is ruled on by name too, alone or beside the place record.
///
/// Any other state (Confirm, tech debt) leaves nothing unremediated and keeps the old ticks and
/// no scope. A held head is ruled on by name for those states too (#1200).
pub fn place_plan_ruling(
    carrier: &SiteRow,
    state: &DecisionState,
    unticked: &BTreeSet<String>,
    whole_place: bool,
) -> BatchPlan {
    use camerata_api_types::decisions::RulingScope;
    if !state.is_closing() {
        let mut plan = place_plan(carrier, state, unticked);
        let by_name_state = matches!(
            state,
            DecisionState::Confirmed | DecisionState::TechDebtNow | DecisionState::TechDebtLater
        );
        if by_name_state {
            rule_on_a_held_head_by_name(&mut plan, carrier);
        }
        return plan;
    }
    let (effective, scope): (BTreeSet<String>, RulingScope) = if whole_place {
        let mut left = unticked.clone();
        left.extend(
            carrier
                .carries
                .iter()
                .filter(|c| is_high_or_critical(c))
                .map(|c| c.site_key.clone()),
        );
        (left, RulingScope::WholePlace)
    } else {
        (
            carrier.carries.iter().map(|c| c.site_key.clone()).collect(),
            RulingScope::ThisRule,
        )
    };
    let mut plan = place_plan(carrier, state, &effective);
    plan.ruling_scope = Some(scope);
    if scope == RulingScope::ThisRule {
        rule_on_a_left_out_head_by_name(&mut plan, carrier);
    } else {
        rule_on_a_held_head_by_name(&mut plan, carrier);
        if plan.by_name.is_some() {
            // A site decision is about one rule: the whole-place record writes nothing here.
            plan.ruling_scope = Some(RulingScope::ThisRule);
        }
    }
    plan
}

/// A place plan leaves out a head the server holds (`held`, not `needs_own_decision`, which is
/// true for a decided critical row too). For a ruling state that does not close (#1200) or a
/// whole-place closing ruling (#1207), rule on that head by name: alone it becomes the plan's
/// site decision (`by_name`), and beside other written rules it becomes a second record
/// (`head_by_name`) that stays in the place record's `except`, so the row the reviewer pressed
/// the button on does not stay held. A held member that is not the head, a merged member and a
/// head decided alone stay left out.
fn rule_on_a_held_head_by_name(plan: &mut BatchPlan, head: &SiteRow) {
    if head.held.is_none() || !plan.excluded_held.contains(&head.site_key) {
        return;
    }
    if plan.keys.is_empty() {
        rule_on_a_left_out_head_by_name(plan, head);
        return;
    }
    if let Some(at) = plan
        .left_out
        .iter()
        .position(|(r, why)| r.rule_id == head.rule_id && matches!(why, LeftOutWhy::Held(_)))
    {
        let (rule, _) = plan.left_out.remove(at);
        plan.head_by_name = Some((head.site_key.clone(), rule));
    }
}

/// "Only this rule here" on a row a place decision leaves out (held, needing a decision of its
/// own, or decided on the row itself; review round 2, item 5): the ruling is about exactly that
/// row, so it is written on it by name, the ruling its hold needs. The plan then writes that row
/// and nothing else. A merged row stays as it is: a merge is never overwritten.
fn rule_on_a_left_out_head_by_name(plan: &mut BatchPlan, head: &SiteRow) {
    let key = &head.site_key;
    let left_out = plan.excluded_held.contains(key)
        || plan.decided_alone.contains(key)
        || plan.excluded_decided_alone.contains(key);
    if !left_out || !plan.keys.is_empty() {
        return;
    }
    plan.excluded_held.retain(|k| k != key);
    plan.decided_alone.retain(|k| k != key);
    plan.excluded_decided_alone.retain(|k| k != key);
    // The head is the first member the plan looked at, so its entry is the first one left out.
    if let Some(at) = plan
        .left_out
        .iter()
        .position(|(r, why)| r.rule_id == head.rule_id && !matches!(why, LeftOutWhy::Unticked))
    {
        let (rule, _) = plan.left_out.remove(at);
        plan.written.push(rule);
    }
    plan.keys.push(key.clone());
    plan.by_name = Some(key.clone());
}

/// Whether a ruling on the whole place may be made at a place whose head is rated `severity`.
/// Owner ruling 2026-11-30 (#333): never when the row heading the place is High or Critical; each
/// rule at that place is decided on its own. The head is the row the server's review view puts at
/// the head of the place (the promoted row once the stored carrier is ruled out by name), the one
/// the decision route checks and the package records. The ruling itself has one home,
/// `camerata_api_types::decisions::whole_place_blocked`, which the server reads too.
pub fn may_rule_whole_place(severity: &str) -> bool {
    !camerata_api_types::decisions::whole_place_blocked(severity)
}

/// The one question a closing ruling at a place that carries other rules asks, or `None` when
/// there is nothing to ask (a state that does not close, or a row that carries no rule).
pub fn ruling_question(carrier: &SiteRow, state: &DecisionState) -> Option<RulingQuestion> {
    if !state.is_closing() || carrier.carries.is_empty() {
        return None;
    }
    let others = carrier.carries.len();
    let offered = may_rule_whole_place(&carrier.severity);
    let closable = 1 + carrier
        .carries
        .iter()
        .filter(|c| !is_high_or_critical(c))
        .count();
    let kept = closable < others + 1;
    Some(RulingQuestion {
        heading: "What are you ruling out?".to_string(),
        this_rule: format!(
            "Only this rule here: \"{}\". The problem stays open under the other {others} {}.",
            carrier.rule_id,
            if others == 1 { "rule" } else { "rules" }
        ),
        whole_place: offered.then(|| {
            if kept {
                format!(
                    "Nothing is wrong at this place, for any rule. This closes {closable} rules \
                     here; a rule rated High or Critical stays open for its own ruling."
                )
            } else {
                format!("Nothing is wrong at this place, for any rule. This closes all {closable} rules.")
            }
        }),
        not_offered: (!offered).then(|| {
            format!(
                "A ruling on the whole place is not offered: {} is rated {}. Decide each rule \
                 here on its own.",
                carrier.rule_id,
                carrier.severity.trim()
            )
        }),
        whole_place_reason_label: "Why is this code not a problem at all?".to_string(),
    })
}

/// The words of the ruling question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulingQuestion {
    pub heading: String,
    pub this_rule: String,
    /// The second answer, or `None` when it is not offered (a High or Critical carrier).
    pub whole_place: Option<String>,
    /// Why the second answer is not offered, when it is not.
    pub not_offered: Option<String>,
    /// The reason label once the second choice is picked.
    pub whole_place_reason_label: String,
}

/// The question a closing ruling at a place asks, and the plan of the answer not picked now. The
/// prompt's plan is always the plan of the answer picked. Shared by every lane that decides a
/// place (the queue and the tree), so they ask the same question.
#[derive(Debug, Clone, PartialEq)]
pub struct RulingChoice {
    pub question: RulingQuestion,
    /// The plan of the answer that is not picked; `None` when there is no other answer.
    pub other_plan: Option<BatchPlan>,
    /// `true`: "nothing is wrong at this place, for any rule" is picked.
    pub whole_place: bool,
}

impl RulingChoice {
    /// Pick an answer: `plan` switches to that answer's plan. An answer that is not offered is
    /// ignored.
    pub fn pick(&mut self, plan: &mut BatchPlan, whole_place: bool) {
        if self.whole_place == whole_place {
            return;
        }
        if let Some(other) = self.other_plan.as_mut() {
            std::mem::swap(plan, other);
            self.whole_place = whole_place;
        }
    }
}

/// The plan a decision `state` at the place `carrier` heads starts with, and the ruling question
/// when the state closes: "only this rule here" is picked first.
pub fn place_ruling(
    carrier: &SiteRow,
    state: &DecisionState,
    unticked: &BTreeSet<String>,
) -> (BatchPlan, Option<RulingChoice>) {
    let plan = place_plan_ruling(carrier, state, unticked, false);
    let choice = ruling_question(carrier, state).map(|question| RulingChoice {
        other_plan: question
            .whole_place
            .is_some()
            .then(|| place_plan_ruling(carrier, state, unticked, true)),
        question,
        whole_place: false,
    });
    (plan, choice)
}

/// Say on a place's plans how many of their records `view` hides (#1789): on the plan of the answer
/// picked now, and on the other answer's, which the prompt can switch to. `rows` are the rows of
/// the place, the carrier and the ones it carries. A record whose row is not among them counts as
/// hidden: the row was not found, so the reviewer cannot see it either.
pub fn note_place_hidden_by_view(
    plan: &mut BatchPlan,
    ruling: Option<&mut RulingChoice>,
    rows: &[SiteRow],
    view: &super::views::ViewState,
) {
    // With no filter on nothing is hidden, and the caller has read no row.
    if view.is_default() {
        return;
    }
    let found: BTreeSet<&String> = rows.iter().map(|r| &r.site_key).collect();
    let other = ruling.and_then(|r| r.other_plan.as_mut());
    for plan in std::iter::once(plan).chain(other) {
        super::batch::note_hidden_by_view(plan, rows, view);
        plan.hidden_by_view += plan.keys.iter().filter(|k| !found.contains(k)).count();
    }
}

fn rule_text(r: &PlanRule) -> String {
    format!("{} ({}, {})", r.rule_id, r.severity, r.kind)
}

fn list(rules: &[&PlanRule]) -> String {
    rules
        .iter()
        .map(|r| rule_text(r))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The prompt sentence of a place decision. It names every rule it writes with its severity and
/// kind, and every rule it leaves out with the reason, so a mixed place is read before it is
/// decided.
pub fn place_sentence(plan: &BatchPlan) -> String {
    let n = plan.written.len();
    let mut s = if n == 0 {
        "This writes no rule records at this place.".to_string()
    } else {
        format!(
            "This writes {} rule {} at this place: {}.",
            thousands(n),
            if n == 1 { "record" } else { "records" },
            list(&plan.written.iter().collect::<Vec<_>>())
        )
    };
    if plan.hidden_by_view > 0 {
        s.push_str(&format!(
            " The view hides {} of them.",
            thousands(plan.hidden_by_view)
        ));
    }
    if let Some(set) = super::batch::severity_set_sentence(plan) {
        s.push(' ');
        s.push_str(&set);
    }
    if plan.by_name.is_some() {
        s.push_str(" It is a ruling on that rule by name, the ruling its hold needs.");
    }
    if let Some((_, head)) = &plan.head_by_name {
        s.push_str(&format!(
            " It also writes a ruling on {} by name, the ruling its hold needs.",
            rule_text(head)
        ));
    }
    for (what, pick) in [
        ("held", 0usize),
        ("unticked", 1),
        ("merged", 2),
        ("already", 3),
        ("kept", 4),
        ("severity_edit", 5),
    ] {
        let rules: Vec<&PlanRule> = plan
            .left_out
            .iter()
            .filter(|(_, why)| {
                matches!(
                    (pick, why),
                    (0, LeftOutWhy::Held(_))
                        | (1, LeftOutWhy::Unticked)
                        | (2, LeftOutWhy::Merged)
                        | (3, LeftOutWhy::Already)
                        | (4, LeftOutWhy::KeptOwn)
                        | (5, LeftOutWhy::SeverityEdit)
                )
            })
            .map(|(r, _)| r)
            .collect();
        if rules.is_empty() {
            continue;
        }
        match what {
            "held" => {
                let detail = plan
                    .left_out
                    .iter()
                    .filter_map(|(r, why)| match why {
                        LeftOutWhy::Held(h) => Some(format!("{} ({h})", rule_text(r))),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                s.push_str(&format!(
                    " Held and left out, each needs a ruling by name: {detail}."
                ));
            }
            "unticked" => s.push_str(&match plan.ruling_scope {
                // #333: the reviewer unticked nothing; the ruling is about one rule.
                Some(camerata_api_types::decisions::RulingScope::ThisRule) => format!(
                    " Still open, each as a problem of its own: {}.",
                    list(&rules)
                ),
                Some(camerata_api_types::decisions::RulingScope::WholePlace) => format!(
                    " Left open: {}. A ruling on the whole place never closes a High or \
                     Critical rule.",
                    list(&rules)
                ),
                None => format!(" You unticked: {}.", list(&rules)),
            }),
            "merged" => s.push_str(&format!(
                " Merged into another row and left as it is: {}.",
                list(&rules)
            )),
            "kept" => s.push_str(&format!(
                " Kept its own decision and is left as it is: {}.",
                list(&rules)
            )),
            "severity_edit" => s.push_str(&format!(
                " Decided by a severity edit and is left as it is: {}.",
                list(&rules)
            )),
            _ => s.push_str(&format!(
                " Already holds this decision and is left as it is: {}.",
                list(&rules)
            )),
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::batch::plan_sentence;
    use crate::tree::tests::data;
    use camerata_api_types::review_view::{CarriedByView, DecisionView, HoldReason, Marker};

    mod ruling;

    fn carried_rule(n: usize, severity: &str) -> CarriedRuleView {
        CarriedRuleView {
            rule_id: format!("SEC-{n}"),
            site_key: format!("key{n}"),
            node_id: format!("sub:SEC-{n}/0"),
            severity: severity.to_string(),
            kind: Some(camerata_api_types::audit::FindingKind::Defect),
            held: None,
            stage1_real: "yes".to_string(),
            escalation_reason: None,
            escalation_rank: None,
            decision: None,
            needs_own_decision: false,
            decided_alone: false,
            severity_set_on: None,
            stopped_decision: None,
        }
    }

    /// A place decision leaves every rule the gate needs a decision on alone, decided or not: the
    /// server keeps those rows out of a place decision.
    #[test]
    fn a_place_plan_leaves_rules_that_need_their_own_decision_out() {
        let mut c = carrier();
        c.carries[0].needs_own_decision = true;
        c.carries[1].needs_own_decision = true;
        c.carries[1].decided_alone = true;
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert_eq!(
            plan.keys,
            vec!["key0".to_string(), "key3".to_string()],
            "{plan:?}"
        );
        // A place decision never counts for a row the gate needs a decision on, decided alone or
        // not, so none is offered the apply.
        assert_eq!(
            plan.excluded_held,
            vec!["key1".to_string(), "key2".to_string()]
        );
        assert!(plan.decided_alone.is_empty());
        // And the carrier itself, when it needs one.
        c.needs_own_decision = true;
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert_eq!(plan.keys, vec!["key3".to_string()], "{plan:?}");
    }

    /// #1133: a rule left out because the gate needs its own decision says "major or unsure".
    #[test]
    fn a_rule_left_out_for_its_own_decision_says_major_or_unsure() {
        let mut c = carrier();
        c.carries[0].needs_own_decision = true;
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert!(
            plan.left_out.iter().any(|(_, why)| *why
                == LeftOutWhy::Held("major or unsure, needs a decision of its own".to_string())),
            "{plan:?}"
        );
    }

    /// A place decision never changes a rule the reviewer decided on the row itself, whatever its
    /// severity, and the sentence says so.
    #[test]
    fn a_place_plan_keeps_a_non_critical_rule_decided_alone() {
        let mut c = carrier();
        c.carries[2].decided_alone = true;
        c.carries[2].decision = Some(decided(DecisionState::Ignored));
        assert!(!c.carries[2].needs_own_decision);
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert_eq!(plan.decided_alone, vec!["key3".to_string()], "{plan:?}");
        assert!(!plan.keys.contains(&"key3".to_string()));
        assert!(plan_sentence(&plan).contains("Kept its own decision and is left as it is: SEC-3"));
    }

    /// A rule decided only by a severity edit is left out of a place decision too, but with no
    /// record of its own it is not counted as kept own.
    #[test]
    fn a_place_plan_leaves_a_severity_edit_rule_out_without_counting_it_as_kept_own() {
        let mut c = carrier();
        c.carries[2].decided_alone = true;
        assert!(c.carries[2].decision.is_none(), "no record, only the edit");
        assert!(!c.carries[2].needs_own_decision);
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert!(plan.decided_alone.is_empty(), "{plan:?}");
        assert_eq!(
            plan.excluded_decided_alone,
            vec!["key3".to_string()],
            "{plan:?}"
        );
        assert!(!plan.keys.contains(&"key3".to_string()));
        assert!(plan.except().contains(&"key3".to_string()));
        let sentence = plan_sentence(&plan);
        assert!(
            sentence.contains("Decided by a severity edit and is left as it is: SEC-3"),
            "{sentence}"
        );
        assert!(!sentence.contains("Kept its own decision"), "{sentence}");
    }

    /// A severity set on the place itself is covered by the decision on it, and named. One set on
    /// another group stays as it is.
    #[test]
    fn a_place_plan_covers_a_rule_whose_severity_was_set_on_the_place() {
        let mut c = carrier();
        c.carries[2].decided_alone = true;
        c.carries[2].severity_set_on = Some(c.place_id.clone());
        let severity = c.carries[2].severity.clone();
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert!(plan.keys.contains(&"key3".to_string()), "{plan:?}");
        let said = plan_sentence(&plan);
        let named = format!(" 1 row, its severity was set with the group: {severity}.");
        assert!(said.contains(&named), "{said}");

        c.carries[2].severity_set_on = Some("sub:SEC-3/x".to_string());
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert_eq!(plan.excluded_decided_alone, ["key3"], "{plan:?}");
        assert!(!plan_sentence(&plan).contains("was set with the group"));
    }

    /// #1215: the plan sends the members the server counted at the place (its own list, with
    /// each member's held flag), so the server can tell a row added or a hold changed since from
    /// what the reviewer saw. With no list from the server, the carrier and what it carries.
    #[test]
    fn a_place_plan_sends_the_servers_member_list_for_the_place() {
        let mut c = carrier();
        c.carries[0].held = Some(HoldReason::EvidenceUnverified);
        let seen = |key: &str, held: bool| SeenMember::undecided(key, held);
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        let with = |at: usize, severity: &str| SeenMember {
            severity: severity.to_string(),
            ..seen(&format!("key{at}"), at == 1)
        };
        let carried = c.carries.iter().enumerate();
        let shown = std::iter::once(with(0, &c.severity))
            .chain(carried.map(|(i, r)| with(i + 1, &r.severity)));
        assert_eq!(plan.seen, shown.collect::<Vec<_>>());
        c.place_members = vec![
            seen("key0", false),
            seen("key1", true),
            seen("added", false),
        ];
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        assert_eq!(plan.seen, c.place_members);
        let req = crate::tree::batch::decision_request(&plan, "reviewed", "run-1").unwrap();
        assert_eq!(req.seen_members, Some(c.place_members.clone()));
    }

    /// Third look at #1713, Later 2. A member that was ruled out by name is carried by nothing once
    /// another row heads the place, and the server still counts it. **Apply to them too** says how
    /// severe each row it offers was shown, so a raise since is noticed.
    #[test]
    fn a_place_never_offers_a_row_without_its_severity() {
        let mut c = carrier();
        let member = |key: &str, severity: &str| SeenMember {
            decision: format!("dec-{key}"),
            severity: severity.to_string(),
            ..SeenMember::undecided(key, false)
        };
        c.place_members = vec![member("ruled-out", "medium"), member("key0", "low")];
        c.place_members
            .extend(c.carries.iter().map(|r| member(&r.site_key, "low")));
        let plan = place_plan(&c, &DecisionState::Confirmed, &BTreeSet::new());
        let offered = ["ruled-out", "key1"].map(str::to_string);
        let kept = crate::tree::batch::kept_as_seen(&plan, &offered);
        assert_eq!(kept[0].decision, "dec-ruled-out");
        assert_eq!(kept[0].severity, "medium");
        assert_eq!(kept[1].severity, c.carries[0].severity, "as its row says");
    }

    /// The same on what the server really answers for a place whose first row was ruled out by name,
    /// as its own test records it (`review_view::promoted_tests`): the plan knows the severity of
    /// every row the server counts, whichever of them it offers after the decision.
    #[test]
    fn every_member_the_server_counts_at_a_place_has_its_severity_in_the_plan() {
        let raw: serde_json::Value = serde_json::from_str(include_str!(
            "../../../server/tests/fixtures/promoted_place_queue.json"
        ))
        .unwrap();
        let mut by_name_only = 0;
        for at in ["before", "after"] {
            let view: camerata_api_types::review_view::QueueView =
                serde_json::from_value(raw[at].clone()).unwrap();
            let rows = view.escalated.iter().chain(&view.below).map(|r| &r.site);
            for head in rows.filter(|r| !r.place_members.is_empty()) {
                let plan = place_plan(head, &DecisionState::Confirmed, &BTreeSet::new());
                let members = head.place_members.iter().map(|m| m.key.clone());
                let members: Vec<String> = members.collect();
                for row in crate::tree::batch::kept_as_seen(&plan, &members) {
                    assert_ne!(row.severity, "", "{at}: {}", row.key);
                    let carried = head.carries.iter().any(|c| c.site_key == row.key);
                    by_name_only += usize::from(!carried && row.key != head.site_key);
                }
            }
        }
        assert!(by_name_only > 0, "no row here is known by its name only");
    }

    #[test]
    fn a_rule_that_needs_its_own_decision_cannot_be_ticked() {
        let mut rule = carried_rule(1, "high");
        rule.needs_own_decision = true;
        let mut ticks = PlaceTicks::default();
        assert!(!ticks.is_ticked(&rule));
        assert!(!ticks.toggle(&rule));
    }

    fn carrier() -> SiteRow {
        let mut r = data()
            .rows
            .iter()
            .find(|r| r.markers.is_empty() && r.decision.is_none() && r.stage2.is_some())
            .cloned()
            .unwrap();
        r.site_key = "key0".to_string();
        r.rule_id = "SEC-0".to_string();
        r.severity = "critical".to_string();
        r.kind = Some(camerata_api_types::audit::FindingKind::Defect);
        r.place_id = "place:abc".to_string();
        r.carries = vec![
            carried_rule(1, "high"),
            carried_rule(2, "medium"),
            carried_rule(3, "low"),
        ];
        r
    }

    fn decided(state: DecisionState) -> DecisionView {
        DecisionView {
            replaces: None,
            id: "d".to_string(),
            state,
            reason: "r".to_string(),
            scope: camerata_api_types::decisions::Scope::Site,
            inherited_from: None,
            decided_by: "zach".to_string(),
            decided_at: "t".to_string(),
            needed_me: None,
            confirmed_by_client: None,
        }
    }

    #[test]
    fn a_carrier_shows_a_chip_counting_what_it_carries_and_a_lone_row_shows_none() {
        let row = carrier();
        let chip = also_match_chip(&row).expect("a chip");
        assert_eq!(chip.label, "+3 also match");
        assert_eq!(chip.class, "mark-also");
        assert_eq!(
            chip.tip,
            "Other rules found something at this place too, so a decision here can cover them as \
             well.\nSEC-1 (high, defect)\nSEC-2 (medium, defect)\nSEC-3 (low, defect)"
        );
        let mut alone = row;
        alone.carries.clear();
        assert!(also_match_chip(&alone).is_none());
    }

    #[test]
    fn a_carried_row_points_at_its_carrier_and_says_where_it_is_decided_until_it_is() {
        let mut row = carrier();
        row.carries.clear();
        row.carried_by = Some(CarriedByView {
            site_key: "key0".to_string(),
            node_id: "sub:SEC-0/0".to_string(),
            rule_id: "SEC-0".to_string(),
            path: "src/deep/a.rs".to_string(),
            line: 5,
            decided: false,
        });
        row.markers = vec![Marker::Carried];
        assert_eq!(
            carried_pointer(&row).as_deref(),
            Some("carried by SEC-0 at a.rs:5")
        );
        assert_eq!(
            carried_decision_note(&row).as_deref(),
            Some("decided with SEC-0 unless alone")
        );
        // The carrier decided without this row: it was left out, and the note says so.
        row.carried_by.as_mut().unwrap().decided = true;
        assert_eq!(
            carried_decision_note(&row).as_deref(),
            Some("left out of the place decision")
        );
        row.carried_by.as_mut().unwrap().decided = false;
        // Once the place is decided, the Decision column reads the inherited record.
        let mut inherited = decided(DecisionState::Confirmed);
        inherited.inherited_from = Some("dec-1".to_string());
        row.decision = Some(inherited);
        assert!(carried_decision_note(&row).is_none());
        let cell = crate::tree::decision_cell(&row);
        assert_eq!(cell.label, "Confirmed");
        assert!(cell.inherited);
    }

    #[test]
    fn a_place_plan_writes_every_ticked_rule_and_names_what_it_leaves_out_and_why() {
        let mut row = carrier();
        row.carries[1].held = Some(HoldReason::EvidenceUnverified);
        let unticked: BTreeSet<String> = ["key3".to_string()].into();
        let plan = place_plan(&row, &DecisionState::Confirmed, &unticked);
        assert_eq!(plan.node, "place:abc");
        assert_eq!(plan.keys, ["key0", "key1"]);
        assert_eq!(plan.excluded_held, ["key2"]);
        assert_eq!(plan.excluded_unticked, ["key3"]);
        assert_eq!(plan.except(), ["key2", "key3"]);
        assert!(plan.is_place_plan());
        let s = plan_sentence(&plan);
        assert_eq!(
            s,
            "This writes 2 rule records at this place: SEC-0 (critical, defect), SEC-1 (high, defect). \
             Held and left out, each needs a ruling by name: SEC-2 (medium, defect) (evidence unverified). \
             You unticked: SEC-3 (low, defect)."
        );
        // The request is a node decision on the place with the left-out keys listed.
        let req = crate::tree::batch::decision_request(&plan, "one secret", "run").unwrap();
        assert_eq!(
            req.scope,
            camerata_api_types::decisions::Scope::Node("place:abc".to_string())
        );
        assert_eq!(req.except, ["key2", "key3"]);
        // A place is a group: Confirm needs no reason there, every other decision does.
        let bare = crate::tree::batch::decision_request(&plan, " ", "run").unwrap();
        assert_eq!(bare.reason, "");
        let debt = place_plan(&row, &DecisionState::TechDebtLater, &unticked);
        assert!(crate::tree::batch::decision_request(&debt, " ", "run").is_err());
    }

    #[test]
    fn a_carried_rules_line_says_what_stage_1_the_hold_the_candidacy_and_the_decision_are() {
        use camerata_api_types::review::EscalationReason;
        let mut rule = carried_rule(1, "high");
        let line = carried_line(&rule);
        assert_eq!(line.stage1, "Y");
        assert_eq!(line.decision, "Unresolved");
        assert!(line.escalation.is_none() && line.hold.is_none() && !line.inherited);
        rule.stage1_real = String::new();
        rule.held = Some(HoldReason::EvidenceUnverified);
        rule.escalation_reason = Some(EscalationReason::SecretExposure);
        rule.escalation_rank = Some(7);
        let mut d = decided(DecisionState::Ignored);
        d.inherited_from = Some("dec-1".to_string());
        rule.decision = Some(d);
        let line = carried_line(&rule);
        assert_eq!(line.stage1, "unread");
        assert_eq!(line.hold.as_deref(), Some("evidence unverified"));
        assert!(line.escalation.unwrap().ends_with("#7"));
        assert_eq!((line.decision.as_str(), line.inherited), ("Ignored", true));
        // The same decision when it does not count any more: open again, and still named.
        let decision = rule.decision.take().unwrap();
        let why = camerata_api_types::decisions::WhyStopped::SeverityWentUp;
        rule.stopped_decision =
            Some(camerata_api_types::review_view::StoppedDecisionView { decision, why });
        let line = carried_line(&rule);
        assert_eq!(line.decision, "Unresolved, needs a decision again");
        assert!(!line.inherited);
        let mut head = carrier();
        head.carries = vec![rule.clone()];
        head.place_members.clear();
        let plan = place_plan(&head, &DecisionState::Confirmed, &BTreeSet::new());
        let seen = plan.seen.iter().find(|m| m.key == rule.site_key).unwrap();
        let was = rule.decision_in_force().unwrap();
        assert_eq!(seen.decision, was.id, "the request names what stands there");
    }

    #[test]
    fn a_held_rule_is_locked_unticked_and_any_other_may_be_unticked_and_ticked_again() {
        let mut ticks = PlaceTicks::default();
        let mut held = carried_rule(1, "high");
        held.held = Some(HoldReason::JunkContent);
        assert!(!ticks.is_ticked(&held));
        assert!(!ticks.toggle(&held), "a held rule cannot be ticked");
        let free = carried_rule(2, "low");
        assert!(ticks.is_ticked(&free));
        assert!(ticks.toggle(&free));
        assert!(!ticks.is_ticked(&free));
        assert!(ticks.toggle(&free));
        assert!(ticks.is_ticked(&free));
    }

    #[test]
    fn a_node_batch_says_how_many_of_its_rows_are_carried_elsewhere() {
        let mut rows: Vec<SiteRow> = (0..3)
            .map(|n| {
                let mut r = carrier();
                r.site_key = format!("row{n}");
                r.carries.clear();
                r.place_id = String::new();
                r
            })
            .collect();
        rows[1].carried_by = Some(CarriedByView {
            site_key: "key0".to_string(),
            node_id: "sub:SEC-0/0".to_string(),
            rule_id: "SEC-0".to_string(),
            path: "a.rs".to_string(),
            line: 5,
            decided: false,
        });
        let plan = crate::tree::batch::batch_plan(
            "sub:SEC-X/0",
            &DecisionState::Confirmed,
            &rows,
            &BTreeSet::new(),
        );
        assert_eq!(plan.keys.len(), 3, "a carried row is still a member");
        assert_eq!(plan.carried_elsewhere, 1);
        assert_eq!(
            plan_sentence(&plan),
            "This writes 3 site records. 1 row here is carried by another row at its place."
        );
    }

    #[test]
    fn a_rule_that_already_holds_the_decision_or_was_merged_is_left_as_it_is() {
        let mut row = carrier();
        row.carries[0].decision = Some(decided(DecisionState::Confirmed));
        row.carries[1].decision = Some(decided(DecisionState::MergedInto("x".to_string())));
        let plan = place_plan(&row, &DecisionState::Confirmed, &BTreeSet::new());
        assert_eq!(plan.keys, ["key0", "key3"]);
        assert_eq!(plan.already_recorded, ["key1"]);
        assert_eq!(plan.excluded_merged, ["key2"]);
        let s = plan_sentence(&plan);
        assert!(
            s.contains("Merged into another row and left as it is: SEC-2"),
            "{s}"
        );
        assert!(
            s.contains("Already holds this decision and is left as it is: SEC-1"),
            "{s}"
        );
    }

    /// #333: a ruling about one rule names the others as still open, not as unticked: the
    /// reviewer unticked nothing. A ruling on the whole place leaves a High or Critical rule open.
    #[test]
    fn a_ruling_plan_names_the_rules_it_leaves_open() {
        let row = carrier();
        let none = BTreeSet::new();
        let one = place_plan_ruling(&row, &DecisionState::FalsePositive, &none, false);
        assert_eq!(one.keys, ["key0"]);
        let s = plan_sentence(&one);
        assert!(!s.contains("You unticked"), "{s}");
        assert!(
            s.contains("Still open, each as a problem of its own: SEC-1 (high, defect)"),
            "{s}"
        );
        let whole = place_plan_ruling(&row, &DecisionState::Ignored, &none, true);
        assert_eq!(whole.keys, ["key0", "key2", "key3"]);
        let s = plan_sentence(&whole);
        assert!(
            s.contains("Left open: SEC-1 (high, defect). A ruling on the whole place never closes a High or Critical rule."),
            "{s}"
        );
    }

    /// Owner ruling 2026-11-30 (#333): no ruling on the whole place when the carrier itself is
    /// rated High or Critical; each rule there is decided on its own. Otherwise both answers are
    /// offered, and the whole-place answer counts only the rules it may close.
    #[test]
    fn the_whole_place_answer_is_offered_only_below_high_and_counts_what_it_closes() {
        let mut row = carrier();
        for sev in ["critical", "High"] {
            row.severity = sev.to_string();
            let (plan, choice) =
                place_ruling(&row, &DecisionState::FalsePositive, &BTreeSet::new());
            let choice = choice.expect("the question is still asked");
            assert!(choice.question.whole_place.is_none(), "{sev}: not offered");
            assert!(choice.other_plan.is_none(), "{sev}: no plan to switch to");
            assert!(
                choice
                    .question
                    .not_offered
                    .as_deref()
                    .is_some_and(|n| n.contains("SEC-0") && n.contains("on its own")),
                "{sev}: {:?}",
                choice.question.not_offered
            );
            assert_eq!(
                plan.ruling_scope,
                Some(camerata_api_types::decisions::RulingScope::ThisRule)
            );
            assert_eq!(plan.keys, ["key0"]);
        }
        row.severity = "medium".to_string();
        let (plan, choice) = place_ruling(&row, &DecisionState::Ignored, &BTreeSet::new());
        let mut choice = choice.unwrap();
        assert!(choice.question.not_offered.is_none());
        // Three carried rules, one rated High: the whole place closes the carrier and two.
        assert_eq!(
            choice.question.whole_place.as_deref(),
            Some("Nothing is wrong at this place, for any rule. This closes 3 rules here; a rule rated High or Critical stays open for its own ruling.")
        );
        let mut plan = plan;
        choice.pick(&mut plan, true);
        assert_eq!(
            plan.ruling_scope,
            Some(camerata_api_types::decisions::RulingScope::WholePlace)
        );
        assert_eq!(plan.keys, ["key0", "key2", "key3"]);
        choice.pick(&mut plan, false);
        assert_eq!(plan.keys, ["key0"]);
        // A state that closes nothing asks nothing.
        assert!(
            place_ruling(&row, &DecisionState::Confirmed, &BTreeSet::new())
                .1
                .is_none()
        );
    }
}
