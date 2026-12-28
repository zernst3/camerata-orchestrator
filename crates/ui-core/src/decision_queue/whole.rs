//! Requests that wait as they were sent.
//!
//! A plain decision on one row, and the undo of the only record on its row, wait as the state the
//! row shall have ([`crate::decisions::DecisionBridge`]). Every other write says more than that: a
//! group decision, a merge, a row put back, a decision that also answers a question about the
//! engine, the undo of a decision that has another one under it, a group decision applied to the
//! rows that kept their own. Such a request waits as it is. It is shown on its rows, kept in the
//! saved draft and holds an export like the others, and it is sent again until the server answers.
//!
//! Sending one twice is safe: the server knows a decision it has by the moment it was made, and
//! refuses one over a row that was decided elsewhere since (#1713).

use std::collections::BTreeMap;

use camerata_api_types::decisions::{
    latest_by_key, latest_on_row, live_by_key, ApplyKeptReq, Decision, DecisionState,
    NewDecisionReq, Scope, UnsyncedChange, UnsyncedKind,
};
use camerata_api_types::review_view::DecisionView;
use serde::{Deserialize, Serialize};

use super::{waiting_id, waiting_key};

/// What is asked of the store.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    Decide(Box<NewDecisionReq>),
    /// The undo of a stored record. `whole_row` takes back everything on its row.
    Undo {
        decision_id: String,
        whole_row: bool,
    },
    /// Apply a group decision to the rows that kept their own.
    Apply {
        decision_id: String,
        req: ApplyKeptReq,
    },
}

/// One request that waits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WaitingAsk {
    pub ask: Ask,
    /// The rows it is about, each with the decision to show on it; `None` for an undecided row.
    #[serde(default)]
    pub rows: BTreeMap<String, Option<DecisionView>>,
    /// The reviewer took the decision back while it waited. Nobody knows whether it was stored:
    /// when it was, its record is taken back.
    #[serde(default)]
    pub taken_back: bool,
    /// Taken back, and the store was read since and did not show it. It waits no longer and is on no
    /// row, but its request may still arrive: it is looked for at every read, and its record is then
    /// taken back too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub looked_for: bool,
    /// Why the server did not take it, in its words. It is not sent again by itself.
    #[serde(skip)]
    pub refused: Option<String>,
    /// The server failed at it, in its words. It is sent again after a moment.
    #[serde(skip)]
    pub failed: Option<String>,
    /// The refusal stands only until the store is read again.
    #[serde(skip)]
    pub until_read: bool,
}

/// The name a decision has among those that wait: its group, or its row.
pub(super) fn name_of(req: &NewDecisionReq) -> &str {
    match &req.scope {
        Scope::Node(node) => node,
        Scope::Site => req.key.trim(),
    }
}

impl WaitingAsk {
    pub(super) fn new(ask: Ask, rows: BTreeMap<String, Option<DecisionView>>) -> Self {
        Self {
            ask,
            rows,
            taken_back: false,
            looked_for: false,
            refused: None,
            failed: None,
            until_read: false,
        }
    }

    /// The decision's own name; `None` for an undo and an apply.
    pub(super) fn name(&self) -> Option<&str> {
        match &self.ask {
            Ask::Decide(req) => Some(name_of(req)),
            Ask::Undo { .. } | Ask::Apply { .. } => None,
        }
    }

    /// Whether anything is still to be done about it.
    pub(super) fn waits(&self) -> bool {
        !self.looked_for
    }

    /// Whether it is to be sent again by itself.
    pub(super) fn goes_on(&self) -> bool {
        self.waits() && self.refused.is_none()
    }

    /// What tells it from the others that wait.
    pub(super) fn handle(&self) -> String {
        match &self.ask {
            Ask::Decide(req) => format!("decide {} {}", req.decided_at, name_of(req)),
            Ask::Undo {
                decision_id,
                whole_row,
            } => format!("undo {decision_id} {whole_row}"),
            Ask::Apply { decision_id, .. } => format!("apply {decision_id}"),
        }
    }

    /// Whether the reviewer can take it back from the line that reports it. The server has nothing
    /// of a request it refused. Of one it failed at it may have a decision, which can be looked for;
    /// an undo or an apply cannot, so those are only sent again.
    pub(super) fn can_be_taken_back(&self) -> bool {
        self.refused.is_some() || (matches!(self.ask, Ask::Decide(_)) && !self.taken_back)
    }

    /// It was taken back while nobody knew what became of it, and the store does not have it: only
    /// what it takes to know its record is kept.
    pub(super) fn may_still_arrive(&mut self) {
        self.taken_back = true;
        self.looked_for = true;
        self.failed = None;
        self.rows.clear();
        if let Ask::Decide(req) = &mut self.ask {
            req.seen_members = None;
            req.except.clear();
        }
    }

    fn is_undo(&self) -> bool {
        self.taken_back || matches!(self.ask, Ask::Undo { .. })
    }

    /// The rows it is about, in words.
    fn on(&self, site_of: &impl Fn(&str) -> String) -> String {
        match (self.rows.len(), self.rows.keys().next()) {
            (1, Some(only)) => site_of(only),
            (0, _) | (_, None) => "a row".to_string(),
            (n, _) => format!("{n} rows"),
        }
    }

    /// The state it puts on its rows, in words: blank for an undo.
    fn state(&self) -> &str {
        match &self.ask {
            _ if self.is_undo() => "",
            Ask::Decide(req) => req.state.label(),
            Ask::Undo { .. } | Ask::Apply { .. } => {
                let mut shown = self.rows.values().flatten();
                shown.next().map_or("", |d| d.state.label())
            }
        }
    }

    /// What it is, for a line that says what became of it.
    pub fn words(&self, site_of: &impl Fn(&str) -> String) -> String {
        let (on, state) = (self.on(site_of), self.state());
        match &self.ask {
            _ if self.is_undo() => format!("Your undo on {on}"),
            Ask::Decide(_) | Ask::Undo { .. } => format!("Your decision {state} on {on}"),
            Ask::Apply { .. } if self.rows.len() < 2 => {
                format!("Your group decision {state} for {on}, which has a decision of its own,")
            }
            Ask::Apply { .. } => {
                format!("Your group decision {state} for {on} with decisions of their own")
            }
        }
    }

    /// What the button on that line says.
    pub(super) fn take_back_label(&self, site_of: &impl Fn(&str) -> String) -> String {
        let on = self.on(site_of);
        match self.is_undo() {
            true => format!("Take back this Undo on {on}"),
            false => format!("Take back {} on {on}", self.state()),
        }
    }

    /// The line for one the server did not take: that it stays, what it holds, and what can be done.
    pub(super) fn not_taken_text(&self, site_of: &impl Fn(&str) -> String) -> Option<String> {
        let what = self.words(site_of);
        if let Some(why) = &self.refused {
            let rows = match self.rows.len() {
                0 | 1 => "the row",
                _ => "the rows",
            };
            return Some(format!(
                "{what} was not stored: {}. It stays in your saved review and an export waits for \
                 it. Take it back here to decide {rows} again.",
                why.trim_end_matches('.')
            ));
        }
        let why = self.failed.as_ref()?;
        Some(format!(
            "{what} was not stored yet: {}. It is sent again by itself and an export waits for it.",
            why.trim_end_matches('.')
        ))
    }

    /// What is said of an apply whose group decision is not in force any more.
    pub fn ended_text(&self, site_of: &impl Fn(&str) -> String) -> String {
        let keep = match self.rows.len() {
            0 | 1 => "The row keeps the decision it had.",
            _ => "The rows keep the decisions they had.",
        };
        format!(
            "{} was not stored, because that group decision was taken back meanwhile. {keep}",
            self.words(site_of)
        )
    }

    /// The record this decision became, taken back or not.
    fn record_of<'a>(&self, decisions: &'a [Decision]) -> Option<&'a Decision> {
        let Ask::Decide(req) = &self.ask else {
            return None;
        };
        decisions.iter().rev().find(|d| {
            d.inherited_from.is_none()
                && d.scope == req.scope
                && (d.is_node_record() || d.key == req.key.trim())
                && d.state == req.state
                && d.reason == req.reason.trim()
                && !req.decided_at.is_empty()
                && d.decided_at == req.decided_at
        })
    }

    pub(super) fn unsynced(&self) -> Vec<UnsyncedChange> {
        let change = match self.is_undo() {
            true => UnsyncedKind::Undo,
            false => UnsyncedKind::Decision,
        };
        let decided_at = match &self.ask {
            _ if self.is_undo() => "",
            Ask::Decide(req) => &req.decided_at,
            Ask::Apply { req, .. } => &req.decided_at,
            Ask::Undo { .. } => "",
        };
        let of = |key: &str| UnsyncedChange {
            key: key.to_string(),
            change,
            decided_at: decided_at.to_string(),
        };
        if self.rows.is_empty() {
            // It holds an export although nobody can say which rows it is about.
            let id = match &self.ask {
                Ask::Decide(req) => name_of(req),
                Ask::Undo { decision_id, .. } | Ask::Apply { decision_id, .. } => decision_id,
            };
            return vec![of(id)];
        }
        self.rows.keys().map(|k| of(k)).collect()
    }
}

/// What a read of the store says about one that waits.
pub(super) enum Found {
    /// The store has it, under this id.
    Stored(String),
    /// It was stored and taken back elsewhere: that is the newer word.
    TakenBack,
    /// Nothing is left to do.
    Over,
    /// The group decision it applies is not in force any more, so it can never be done.
    Ended,
    /// It was taken back and the store does not have it. Its request may still arrive.
    MayArrive,
    /// It is to be sent (again).
    Waits,
}

/// Look for `ask` in what the store holds.
pub(super) fn find(ask: &WaitingAsk, decisions: &[Decision]) -> Found {
    match &ask.ask {
        Ask::Decide(_) => match (ask.record_of(decisions), ask.taken_back) {
            (Some(d), _) if d.is_active() => Found::Stored(d.id.clone()),
            (Some(_), false) => Found::TakenBack,
            (Some(_), true) => Found::Over,
            (None, true) => Found::MayArrive,
            (None, false) => Found::Waits,
        },
        Ask::Undo { decision_id, .. } => {
            match decisions
                .iter()
                .any(|d| d.id == *decision_id && d.is_active())
            {
                true => Found::Waits,
                false => Found::Over,
            }
        }
        // Applying it twice changes nothing.
        Ask::Apply { decision_id, .. } => {
            let mut there = decisions.iter();
            match there.any(|d| d.id == *decision_id && d.is_active()) {
                true => Found::Waits,
                false => Found::Ended,
            }
        }
    }
}

/// The rows the decision `req` writes, as the screen shows them until it is stored. `decisions` is
/// what the store held when it was last read: a row with a decision of its own keeps it.
pub(super) fn rows_of(
    req: &NewDecisionReq,
    decisions: &[Decision],
) -> BTreeMap<String, Option<DecisionView>> {
    let view = |key: &str, inherited_from: Option<String>| {
        Some(DecisionView {
            id: waiting_id(key),
            state: req.state.clone(),
            reason: req.reason.trim().to_string(),
            scope: Scope::Site,
            inherited_from,
            decided_by: String::new(),
            decided_at: req.decided_at.clone(),
            needed_me: req.needed_me,
            confirmed_by_client: None,
            replaces: None,
        })
    };
    let Scope::Node(node) = &req.scope else {
        let shown = match req.state {
            DecisionState::EngineRestored => None,
            _ => view(&req.key, None),
        };
        return BTreeMap::from([(req.key.clone(), shown)]);
    };
    let live = latest_by_key(decisions);
    let left_out: std::collections::HashSet<&str> = req.except.iter().map(String::as_str).collect();
    req.seen_members
        .iter()
        .flatten()
        .map(|m| m.key.as_str())
        .filter(|key| !left_out.contains(key))
        .filter(|key| live.get(key).is_none_or(|d| d.inherited_from.is_some()))
        .map(|key| (key.to_string(), view(key, Some(waiting_id(node)))))
        .collect()
}

/// Add `done` to `records` as the server has it: a group's record, and one on every row it covers.
/// The next read of the store brings the server's own.
pub(super) fn add_stored(records: &mut Vec<Decision>, done: &Decision) {
    match records.iter_mut().find(|d| d.id == done.id) {
        Some(known) => known.clone_from(done),
        None => records.push(done.clone()),
    }
    if !done.is_node_record() {
        return;
    }
    let of_it = |d: &&Decision| d.inherited_from.as_deref() == Some(done.id.as_str());
    let covered: std::collections::HashSet<String> = records
        .iter()
        .filter(of_it)
        .map(|d| d.key.clone())
        .collect();
    let new = done.applies_to.iter().enumerate();
    records.extend(
        new.filter(|(_, key)| !covered.contains(*key))
            .map(|(i, key)| Decision {
                id: format!("{}.{i:05}", done.id),
                key: key.clone(),
                scope: Scope::Site,
                inherited_from: Some(done.id.clone()),
                applies_to: Vec::new(),
                except: Vec::new(),
                kept_own: Vec::new(),
                ..done.clone()
            }),
    );
}

/// The rows that the undo of `decision_id` changes, each with what is on it afterwards.
pub(super) fn rows_after_undo(
    decision_id: &str,
    whole_row: bool,
    decisions: &[Decision],
) -> BTreeMap<String, Option<DecisionView>> {
    let of_it =
        |d: &Decision| d.id == decision_id || d.inherited_from.as_deref() == Some(decision_id);
    let mut rows = BTreeMap::new();
    for (key, records) in live_by_key(decisions) {
        // Decided again since: the undo does not reach it.
        if !records.last().is_some_and(|d| of_it(d)) {
            continue;
        }
        let left = records.iter().rev().find(|d| !of_it(d) && !whole_row);
        rows.insert(key.to_string(), left.and_then(|d| view_of(d)));
    }
    rows
}

/// The rows of an apply to kept rows, with the group's decision on each.
pub(super) fn rows_applied(
    decision_id: &str,
    req: &ApplyKeptReq,
    decisions: &[Decision],
) -> BTreeMap<String, Option<DecisionView>> {
    let Some(node) = decisions.iter().find(|d| d.id == decision_id) else {
        return BTreeMap::new();
    };
    let of = |key: &str| {
        view_of(node).map(|v| DecisionView {
            id: waiting_id(key),
            scope: Scope::Site,
            inherited_from: Some(node.id.clone()),
            ..v
        })
    };
    let seen = req.seen.iter().flatten();
    seen.map(|s| (s.key.clone(), of(&s.key))).collect()
}

/// A stored record as a row shows it. A row put back after the engine threw it out has none.
pub(super) fn view_of(d: &Decision) -> Option<DecisionView> {
    (d.state != DecisionState::EngineRestored).then(|| DecisionView {
        id: d.id.clone(),
        state: d.state.clone(),
        reason: d.reason.clone(),
        scope: d.scope.clone(),
        inherited_from: d.inherited_from.clone(),
        decided_by: d.decided_by.clone(),
        decided_at: d.decided_at.clone(),
        needed_me: d.needed_me,
        confirmed_by_client: d.confirmed_by_client.clone(),
        replaces: None,
    })
}

/// What a row showed before the decision that waits was made on it.
pub(super) fn before(key: &str, decisions: &[Decision]) -> Option<DecisionView> {
    latest_on_row(decisions, key).and_then(view_of)
}

/// Said when a decision would go over one that waits for the server.
pub const STILL_WAITS: &str = "An earlier decision here still waits for the server. Nothing else \
was saved. Decide again once it is stored, or take it back first.";

/// The same over one the server refused, which nothing but the reviewer ends.
pub const NOT_TAKEN_BACK: &str = "An earlier decision here was not stored, so nothing else was \
saved. Take it back in the message that says so, then decide again.";

/// The rows `req` writes as far as its sender can say.
pub(super) fn written_by(req: &NewDecisionReq) -> Vec<&str> {
    match &req.scope {
        Scope::Site => vec![req.key.trim()],
        Scope::Node(_) => {
            let left_out: std::collections::HashSet<&str> =
                req.except.iter().map(String::as_str).collect();
            let members = req.seen_members.iter().flatten();
            members
                .map(|m| m.key.as_str())
                .filter(|k| !left_out.contains(k))
                .collect()
        }
    }
}

/// Name the stored records in what the screen saw: a row can still show the id it had while its
/// decision waited. `stored` answers the record that decision became.
pub(super) fn with_stored_ids(req: &mut NewDecisionReq, stored: impl Fn(&str) -> Option<String>) {
    let now = |seen: &str| waiting_key(seen).and_then(&stored);
    if let Some(id) = req.seen_decision.as_deref().and_then(now) {
        req.seen_decision = Some(id);
    }
    for member in req.seen_members.iter_mut().flatten() {
        if let Some(id) = now(&member.decision) {
            member.decision = id;
        }
    }
}
