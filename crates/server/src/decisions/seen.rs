//! What a sender saw against what the store holds (#1713).
//!
//! Every write that would change the decision of a row says which decision its screen showed
//! there. The store compares that with the row inside the same write, so no decision is ever put
//! over one its sender has not seen, whatever the order in which two requests arrive.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    kept_own_applicable, latest_on_row, stamp_time, Decision, DecisionState, DecisionStoreError,
    KeptRow, NewDecisionReq, RowNow, Scope,
};

/// What a group decision wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub node: Decision,
    /// How many per-site records.
    pub written: usize,
    /// How many of them replace a stale decision that waited on a moved row.
    pub replaced: usize,
}

/// Whether `d` is the record of `req` itself: the same decision made at the same moment.
pub(super) fn is_this_decision(d: &Decision, req: &NewDecisionReq) -> bool {
    d.inherited_from.is_none()
        && d.state == req.state
        && d.reason == req.reason.trim()
        && !req.decided_at.trim().is_empty()
        && d.decided_at == stamp_time(&req.decided_at, "")
}

/// Whether the store has `req` itself as a decision that was taken back. A request can arrive after
/// its sender gave up on it and took the decision back, or a second time after an undo elsewhere:
/// it must not put the decision back.
pub(super) fn was_taken_back(decisions: &[Decision], req: &NewDecisionReq) -> bool {
    decisions.iter().rev().any(|d| {
        !d.is_active()
            && match &req.scope {
                Scope::Node(_) => d.scope == req.scope,
                Scope::Site => !d.is_node_record() && d.key == req.key.trim(),
            }
            && is_this_decision(d, req)
    })
}

/// Rows that were other rows in earlier inspections, or are other rows now. The links are worked out
/// before the write, from the earlier inspections a decision was made on; what is decided on them is
/// asked inside it, so a decision that lands on the other row at the same moment is seen.
#[derive(Debug, Clone, Default)]
pub struct Moves {
    /// For a row of the latest inspection, its keys in earlier ones that are no row of it any more.
    pub from: BTreeMap<String, Vec<String>>,
    /// The row that a row of an earlier inspection became, for a decision made on that one.
    pub to: Option<String>,
    /// The rows whose group decision does not count any more, with that record's id: a decision on
    /// one of them names what it replaces.
    pub stopped: BTreeMap<String, String>,
    /// The inspections that were linked, the latest included. `None` when nobody linked any.
    pub linked: Option<BTreeSet<String>>,
}

impl Moves {
    /// Refuse a write whose links are out of date: a decision landed meanwhile that was made on an
    /// inspection nobody had linked, so the row it waits on is not known yet.
    pub(super) fn check_linked(&self, decisions: &[Decision]) -> Result<(), DecisionStoreError> {
        let Some(linked) = &self.linked else {
            return Ok(());
        };
        let known = |d: &Decision| d.run_id.is_empty() || linked.contains(&d.run_id);
        match decisions.iter().all(|d| !d.is_active() || known(d)) {
            true => Ok(()),
            false => Err(DecisionStoreError::DecidedMeanwhile),
        }
    }

    /// The earlier decision that waits on each moved row that has none of its own: the rule of
    /// [`super::apply_to`].
    pub fn waiting(&self, decisions: &[Decision]) -> BTreeMap<String, String> {
        if self.from.is_empty() {
            return BTreeMap::new();
        }
        let in_force = super::effective_by_key(decisions);
        let waits = |(key, from): (&String, &Vec<String>)| {
            if in_force.contains_key(key.as_str()) {
                return None;
            }
            let earlier = from
                .iter()
                .filter_map(|old| Some((old.as_str(), *in_force.get(old.as_str())?)))
                .collect();
            let (_, last) = super::made_last(earlier, decisions)?;
            Some((key.clone(), last.id.clone()))
        };
        self.from.iter().filter_map(waits).collect()
    }

    /// The group decisions that do not count any more and are still the ones in force on their rows.
    pub(super) fn still_stopped(&self, decisions: &[Decision]) -> BTreeMap<String, String> {
        if self.stopped.is_empty() {
            return BTreeMap::new();
        }
        let in_force = super::effective_by_key(decisions);
        let there = |(key, id): &(&String, &String)| {
            in_force.get(key.as_str()).is_some_and(|d| d.id == **id)
        };
        let still = self.stopped.iter().filter(there);
        still.map(|(key, id)| (key.clone(), id.clone())).collect()
    }

    /// Refuse a decision on the row `key` when another earlier decision waits there than the one it
    /// `names`, or when the row that this one became is decided: it would then lie where no screen
    /// shows it.
    pub(super) fn check_row(
        &self,
        decisions: &[Decision],
        key: &str,
        names: Option<&str>,
    ) -> Result<(), DecisionStoreError> {
        self.check_linked(decisions)?;
        if self.waiting(decisions).get(key).map(String::as_str) != names {
            return Err(DecisionStoreError::StaleChanged(vec![row_now(
                decisions, key,
            )]));
        }
        let decided = |to: &&String| super::effective_by_key(decisions).contains_key(to.as_str());
        match self.to.as_ref().filter(decided) {
            Some(to) => Err(DecisionStoreError::DecisionChanged(vec![row_now(
                decisions, to,
            )])),
            None => Ok(()),
        }
    }
}

/// The row `key` with what stands on it. The place is the route's to fill in: the store does not
/// know the inspection.
pub(super) fn row_now(decisions: &[Decision], key: &str) -> RowNow {
    let live = latest_on_row(decisions, key);
    RowNow {
        key: key.to_string(),
        place: String::new(),
        decision: live.map(|d| d.id.clone()).unwrap_or_default(),
        state: live.map(|d| d.state.clone()),
    }
}

/// The row as it is now, when that is not what a screen that showed the decision `seen` on it
/// (blank for none) saw. `None` when it is.
pub(super) fn unseen_on(decisions: &[Decision], key: &str, seen: &str) -> Option<RowNow> {
    let live = latest_on_row(decisions, key);
    let seen = seen.trim();
    // A row put back after the engine threw it out is shown undecided, so its screen names no
    // decision.
    let undecided = live.is_none_or(|d| d.state == DecisionState::EngineRestored);
    let as_seen = live.is_some_and(|d| d.id == seen) || (undecided && seen.is_empty());
    (!as_seen).then(|| row_now(decisions, key))
}

/// Those of `keys`, members of the group `req` decides, that were decided elsewhere since its
/// screen was drawn, as they are now.
pub(super) fn unseen_members<'a>(
    decisions: &[Decision],
    keys: impl Iterator<Item = &'a String>,
    req: &NewDecisionReq,
) -> Vec<RowNow> {
    let seen: BTreeMap<&str, &str> = (req.seen_members.iter().flatten())
        .map(|m| (m.key.as_str(), m.decision.trim()))
        .collect();
    // One pass over the records for all rows, and not one for each.
    let live = super::latest_by_key(decisions);
    let as_seen = |key: &str| {
        let now = live.get(key);
        let undecided = now.is_none_or(|d| d.state == DecisionState::EngineRestored);
        let seen = seen.get(key).copied().unwrap_or_default();
        now.is_some_and(|d| d.id == seen) || (undecided && seen.is_empty())
    };
    keys.filter(|key| !as_seen(key))
        .map(|key| row_now(decisions, key))
        .collect()
}

/// Refuse a group decision over rows that were decided elsewhere since its screen was drawn, or on
/// which a stale decision waits that it did not show. `covered` are the rows it writes, `stale` what
/// waits on them now.
pub(super) fn check_members(
    decisions: &[Decision],
    covered: &[String],
    stale: &BTreeMap<String, String>,
    req: &NewDecisionReq,
) -> Result<(), DecisionStoreError> {
    let changed = unseen_members(decisions, covered.iter(), req);
    if !changed.is_empty() {
        return Err(DecisionStoreError::DecisionChanged(changed));
    }
    let seen: BTreeMap<&str, &str> = (req.seen_members.iter().flatten())
        .map(|m| (m.key.as_str(), m.stale.trim()))
        .collect();
    let shown = |key: &str| seen.get(key).copied().unwrap_or_default();
    let waits: Vec<RowNow> = covered
        .iter()
        .filter(|key| shown(key) != stale.get(*key).map_or("", String::as_str))
        .map(|key| row_now(decisions, key))
        .collect();
    match waits.is_empty() {
        true => Ok(()),
        false => Err(DecisionStoreError::StaleChanged(waits)),
    }
}

/// Refuse an apply to kept rows when one of them was decided again since the offer. Only rows the
/// group decision still names are asked.
pub(super) fn check_kept(
    decisions: &[Decision],
    node: &Decision,
    seen: &[KeptRow],
) -> Result<(), DecisionStoreError> {
    let changed: Vec<RowNow> = seen
        .iter()
        .filter(|s| node.kept_own.contains(&s.key))
        .filter_map(|s| unseen_on(decisions, &s.key, &s.decision))
        .collect();
    match changed.is_empty() {
        true => Ok(()),
        false => Err(DecisionStoreError::DecisionChanged(changed)),
    }
}

/// The rows an apply of `node` to its kept rows would still change, with the decision each has.
pub(super) fn kept_rows(decisions: &[Decision], node: &Decision) -> Vec<KeptRow> {
    let live = super::latest_by_key(decisions);
    kept_own_applicable(decisions, node)
        .into_iter()
        .map(|key| KeptRow {
            decision: live.get(key.as_str()).map_or("", |d| &d.id).to_string(),
            key,
            severity: String::new(),
        })
        .collect()
}

/// What the live record of the group decision `req` wrote, when the store has it.
pub(super) fn written_before(
    decisions: &[Decision],
    node_id: &str,
    req: &NewDecisionReq,
) -> Option<Written> {
    let node = decisions.iter().rev().find(|d| {
        d.is_active()
            && matches!(&d.scope, Scope::Node(n) if n == node_id)
            && is_this_decision(d, req)
    })?;
    let of_it = decisions
        .iter()
        .filter(|d| d.inherited_from.as_deref() == Some(node.id.as_str()));
    let (written, replaced) = of_it.fold((0, 0), |(all, linked), d| {
        (all + 1, linked + usize::from(d.replaces.is_some()))
    });
    Some(Written {
        node: node.clone(),
        written,
        replaced,
    })
}

/// See [`super::DecisionStore::decided_since`].
pub(super) fn decided_since(decisions: &[Decision], revoked: &[String]) -> Vec<RowNow> {
    let ids: std::collections::HashSet<&str> = revoked.iter().map(String::as_str).collect();
    let live = super::latest_by_key(decisions);
    let at: std::collections::HashMap<&str, usize> = decisions
        .iter()
        .enumerate()
        .map(|(i, d)| (d.id.as_str(), i))
        .collect();
    decisions
        .iter()
        .enumerate()
        .filter(|(_, d)| ids.contains(d.id.as_str()) && !d.is_node_record())
        .filter(|(i, d)| {
            live.get(d.key.as_str())
                .is_some_and(|now| at.get(now.id.as_str()).is_some_and(|n| n > i))
        })
        .map(|(_, d)| row_now(decisions, &d.key))
        .collect()
}
