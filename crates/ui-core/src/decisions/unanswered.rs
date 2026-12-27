//! Requests to the decision store that got no answer.
//!
//! A request without an answer may have been carried out all the same: the answer was lost, the
//! server restarted, or the request arrived after the sender gave up. Until a read of the store
//! says what became of it, the row is in doubt. What a read then finds is compared with what was
//! sent: a record this queue asked for itself is not a decision made elsewhere, so the reviewer's
//! last word on the row goes over it.

use std::collections::HashMap;

use camerata_api_types::decisions::{live_by_key, Decision};

use super::{state_of, DraftQueue, Stamp};
use crate::triage::Disposition;

/// What was asked of the store.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Sent {
    /// A decision, with the moment it was made.
    Decision {
        disposition: Disposition,
        at: String,
    },
    /// An undo, with every live record of the row at the time, oldest first. The last one is among
    /// the revoked.
    Undo { over: Vec<String> },
}

/// One request without an answer.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Unanswered {
    pub sent: Sent,
    /// The records known on the row when it was sent, revoked ones too: none of them is its work.
    pub known: Vec<String>,
    /// The store was read since and did not show it. It may still arrive.
    #[serde(default)]
    pub looked_for: bool,
}

impl Unanswered {
    /// Whether `d` is the record this request made.
    fn became(&self, key: &str, d: &Decision) -> bool {
        let Sent::Decision { disposition, at } = &self.sent else {
            return false;
        };
        d.key == key
            && !d.is_node_record()
            && d.inherited_from.is_none()
            && !self.known.contains(&d.id)
            && !at.is_empty()
            && d.decided_at == *at
            && d.reason == disposition.reason.trim()
            && state_of(disposition).as_ref() == Some(&d.state)
    }
}

/// A queue after the store was read.
pub(crate) struct Settled {
    pub queue: DraftQueue,
    /// Rows whose live record is this queue's own work, with that record (blank for none).
    pub ours: HashMap<String, String>,
    /// Rows whose decision was in the store and was then taken back elsewhere: that is the newer
    /// word, so it stands.
    pub gave_way: Vec<String>,
}

/// Look for the unanswered requests of `queue` in what the store holds. On a row that holds this
/// queue's own work, the last word of the reviewer waits again when the store does not hold it, as
/// a change made over that record.
pub(crate) fn settle(mut queue: DraftQueue, decisions: &[Decision]) -> Settled {
    let mut ours = HashMap::new();
    let mut gave_way = Vec::new();
    let unanswered = std::mem::take(&mut queue.unanswered);
    if unanswered.is_empty() {
        return Settled {
            queue,
            ours,
            gave_way,
        };
    }
    let live = live_by_key(decisions);
    for (key, requests) in unanswered {
        let on_row = live.get(key.as_str()).map_or(&[][..], Vec::as_slice);
        let last = on_row.last();
        let waits = queue.pending.contains_key(&key);
        let own_work = requests.iter().any(|r| match (&r.sent, last) {
            (Sent::Decision { .. }, Some(d)) => r.became(&key, d),
            (Sent::Decision { .. }, None) => false,
            // An undo the store was already read for did not arrive in time either. When nothing
            // waits on the row any more, the row is this queue's work only as long as nobody has
            // touched it: an earlier record in force again means that another window took back the
            // last one.
            (Sent::Undo { over }, Some(d)) if r.looked_for && !waits => over.last() == Some(&d.id),
            (Sent::Undo { over }, Some(d)) => over.contains(&d.id),
            // An undo the store was already read for did not arrive in time. When nothing waits on
            // the row either, the reviewer has decided the same again since: another window took
            // the decision back.
            (Sent::Undo { .. }, None) => waits || !r.looked_for,
        });
        let shown = queue.last_known.as_ref().and_then(|k| k.get(&key));
        // Another window took back what the reviewer had left on the row: nothing is on it now, or
        // the record under it is in force again.
        let earlier = |r: &Unanswered| {
            matches!((&r.sent, last), (Sent::Undo { over }, Some(d))
                if over.contains(&d.id) && over.last() != Some(&d.id))
        };
        let bared = last.is_none() || requests.iter().any(earlier);
        let emptied = bared && !waits && shown.is_some_and(|d| d.state.is_decided());
        let taken_back = |r: &Unanswered| {
            decisions
                .iter()
                .any(|d| !d.is_active() && r.became(&key, d))
        };
        if own_work {
            let seen = last.map_or_else(String::new, |d| d.id.clone());
            let last_word = queue
                .last_known
                .as_ref()
                .and_then(|known| known.get(&key).cloned())
                .unwrap_or_default();
            queue.pending.entry(key.clone()).or_insert(last_word);
            queue
                .stamps
                .entry(key.clone())
                .or_insert_with(Stamp::unknown)
                .seen = Some(seen.clone());
            ours.insert(key.clone(), seen);
        } else if emptied
            || requests
                .iter()
                .any(|r| taken_back(r) && still_waits(&queue, &key, &r.sent))
        {
            queue.pending.remove(&key);
            queue.stamps.remove(&key);
            gave_way.push(key.clone());
        }
        let may_arrive: Vec<Unanswered> = requests
            .into_iter()
            .filter(|r| match &r.sent {
                Sent::Decision { .. } => !decisions.iter().any(|d| r.became(&key, d)),
                Sent::Undo { over } => over
                    .last()
                    .is_some_and(|id| on_row.iter().any(|d| d.id == *id)),
            })
            .map(|r| Unanswered {
                looked_for: true,
                ..r
            })
            .collect();
        if !may_arrive.is_empty() {
            queue.unanswered.insert(key, may_arrive);
        }
    }
    gave_way.sort();
    Settled {
        queue,
        ours,
        gave_way,
    }
}

/// Whether the change that waits on `key` is the very one that was `sent`.
fn still_waits(queue: &DraftQueue, key: &str, sent: &Sent) -> bool {
    let Sent::Decision { disposition, at } = sent else {
        return false;
    };
    queue.pending.get(key) == Some(disposition)
        && queue.stamps.get(key).is_some_and(|stamp| stamp.at == *at)
}
