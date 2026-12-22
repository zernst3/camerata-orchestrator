//! A row decided elsewhere (another window, another reviewer) after this screen read it (#1713).
//!
//! The write-through names the decision the screen has of a row in every request. The store
//! refuses one that is out of date; the screen then reads the store again, the row keeps the
//! decision that is there, and the reviewer is told how many rows did.

use std::collections::{BTreeSet, HashMap, HashSet};

use camerata_api_types::decisions::Decision;

use super::{BridgeOp, DecisionBridge};
use crate::triage::Disposition;

/// A row that took the store's decision when the store was read again (#1713).
#[derive(Debug, Clone, PartialEq)]
pub struct TakenRow {
    pub key: String,
    /// What the store holds; `None` for no decision, or one the table does not show (a merge).
    pub now: Option<Disposition>,
    /// This screen had asked for something else on the row, and the row kept its decision.
    pub kept: bool,
}

/// What a screen reads as after `taken`: each row with the decision the store holds.
pub fn take_rows(shown: &mut HashMap<String, Disposition>, taken: &[TakenRow]) {
    for row in taken {
        match &row.now {
            Some(d) => shown.insert(row.key.clone(), d.clone()),
            None => shown.remove(&row.key),
        };
    }
}

/// The queued changes whose row the store holds another decision on than the one the screen had
/// when they were made (#1713): decided elsewhere while the store could not be read here. Such a
/// row keeps the store's decision. A change the store already holds is not one of them.
pub fn decided_elsewhere(
    last_known: &HashMap<String, Disposition>,
    pending: &HashMap<String, Disposition>,
    stored: &HashMap<String, Disposition>,
) -> Vec<String> {
    let mut keys: Vec<String> = pending
        .iter()
        .filter(|(key, wanted)| {
            let there = stored.get(*key);
            let wanted = wanted.state.is_decided().then_some(*wanted);
            there.is_some() && there != last_known.get(*key) && there != wanted
        })
        .map(|(key, _)| key.clone())
        .collect();
    keys.sort();
    keys
}

impl DecisionBridge {
    /// The store refused the change `op` planned because the row was decided elsewhere after this
    /// screen read it (#1713). The store is to be read again ([`Self::read_again`]).
    pub fn nack_decided_since(&mut self, op: &BridgeOp, site: &str, reason: &str) {
        self.nack(op, site, reason);
        if let Some(r) = self.refused.get_mut(op.key()) {
            r.elsewhere = true;
        }
    }

    /// Whether the screen still asks for a change that was refused because its row was decided
    /// elsewhere.
    pub fn needs_reading(&self, desired: &HashMap<String, Disposition>) -> bool {
        self.refused
            .iter()
            .any(|(key, r)| r.elsewhere && r.wanted.as_ref() == desired.get(key))
    }

    /// Take in the store's records read again after such a refusal (#1713). A row decided
    /// elsewhere takes the decision that is there, over the change that was refused; a row with
    /// no change of its own waiting follows the store as well. Every other waiting change stays
    /// as it is. Returns the rows the screen must draw anew.
    pub fn read_again(
        &mut self,
        decisions: &[Decision],
        desired: &HashMap<String, Disposition>,
    ) -> Vec<TakenRow> {
        let fresh = Self::from_decisions(decisions);
        let refused_elsewhere: HashSet<String> = self
            .refused
            .iter()
            .filter(|(key, r)| r.elsewhere && r.wanted.as_ref() == desired.get(*key))
            .map(|(key, _)| key.clone())
            .collect();
        let waiting: HashSet<String> = self
            .plan(desired, false)
            .iter()
            .map(|op| op.key().to_string())
            .chain(self.held_legacy.pending.keys().cloned())
            .collect();
        let keys: BTreeSet<String> = self
            .synced
            .keys()
            .chain(self.unshown.keys())
            .chain(fresh.synced.keys())
            .chain(fresh.unshown.keys())
            .chain(&refused_elsewhere)
            .cloned()
            .collect();
        let mut taken = Vec::new();
        for key in keys {
            let kept = refused_elsewhere.contains(&key);
            if waiting.contains(&key) && !kept {
                continue;
            }
            let there = fresh.synced.get(&key);
            let unshown = fresh.unshown.get(&key);
            if kept {
                self.refused.remove(&key);
                if there.is_none() && unshown.is_none() {
                    // Taken back again in the meantime: the row is free, and the change is sent.
                    continue;
                }
                self.stamps.remove(&key);
            }
            match there {
                Some(s) => self.synced.insert(key.clone(), s.clone()),
                None => self.synced.remove(&key),
            };
            match unshown {
                Some(id) => self.unshown.insert(key.clone(), id.clone()),
                None => self.unshown.remove(&key),
            };
            let was = desired.get(&key).filter(|d| d.state.is_decided()).cloned();
            let now = there.map(|s| s.disposition.clone());
            if kept || was != now {
                taken.push(TakenRow {
                    kept: kept && was != now,
                    key,
                    now,
                });
            }
        }
        taken
    }
}
