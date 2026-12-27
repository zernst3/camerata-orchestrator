//! What a sender saw against what the store holds (#1713).
//!
//! Every write that would change the decision of a row says which decision its screen showed
//! there. The store compares that with the row inside the same write, so no decision is ever put
//! over one its sender has not seen, whatever the order in which two requests arrive.

use std::collections::BTreeMap;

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
