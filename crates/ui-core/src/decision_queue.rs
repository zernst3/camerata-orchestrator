//! The decisions of one project on their way to the store.
//!
//! There is one queue for each project and it outlives the screens: a reviewer who leaves the
//! results, or opens Review, while a large batch is being stored or while the server is away finds
//! the rest still on its way. The queue holds what the reviewer wants (the map the screen shows),
//! what the store is known to hold ([`DecisionBridge`]) and, for each change, the decision the
//! screen showed on the row when it was made. The store refuses a change when another decision is
//! live by then, so an old one never takes the place of a newer one.
//!
//! One request is out at a time. A read of the store takes its turn like any other, so it never
//! overlaps a change that is being stored and never makes one be sent twice.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use camerata_api_types::decisions::UnsyncedChange;
use tokio::sync::Mutex;

use crate::decision_sync::{load_decisions, sync_decisions, DecisionTransport, SyncOutcome};
use crate::decisions::{changes_since, overlay_pending, Availability, DecisionBridge, DraftQueue};
use crate::triage::Disposition;

type Shown = HashMap<String, Disposition>;

#[derive(Default)]
pub struct DecisionQueue {
    bridge: RefCell<DecisionBridge>,
    wanted: RefCell<Shown>,
    turn: Mutex<()>,
    /// A read has ended, so the queue holds what waits, also when the store did not answer.
    read_tried: Cell<bool>,
    /// The store has answered.
    known: Cell<bool>,
}

/// What a read of the store leaves for the screen.
pub struct Read {
    pub shown: Shown,
    pub availability: Availability,
    pub banner: Option<&'static str>,
    /// Rows whose waiting decision was taken back elsewhere after the store had it.
    pub gave_way: Vec<String>,
    /// The store turned out to hold a change nobody had an answer for.
    pub settled: bool,
}

impl DecisionQueue {
    /// The reviewer's decisions as the screen shows them now. Each change the store lacks is
    /// stamped with the moment, the inspection and the decision it was made over.
    pub fn want(&self, shown: &Shown, now: &str) {
        let mut bridge = self.bridge.borrow_mut();
        if bridge.availability() != Availability::Unknown {
            let run = bridge.run_id().to_string();
            bridge.observe(shown, &run, now);
        }
        self.wanted.borrow_mut().clone_from(shown);
    }

    /// Read the store. `saved` is what the saved draft holds of the queue; it counts on the first
    /// read only, after that the queue itself knows better. `screen` is what the screen shows, or
    /// `None` with no screen up: a change made on it while the store is being read stays.
    pub async fn read<T: DecisionTransport>(
        &self,
        t: &T,
        saved: &DraftQueue,
        screen: impl Fn() -> Option<Shown>,
    ) -> Read {
        let _turn = self.turn.lock().await;
        let before = screen().unwrap_or_else(|| self.wanted.borrow().clone());
        let known = self.known.get();
        let waiting = if self.read_tried.get() {
            self.bridge.borrow().draft_queue(&before)
        } else {
            saved.clone()
        };
        let loaded = load_decisions(t, &waiting).await;
        let now = screen().unwrap_or_else(|| self.wanted.borrow().clone());
        self.read_tried.set(true);
        let made = changes_since(&before, &now);
        let availability = loaded.bridge.availability();
        if known && availability != Availability::Live {
            self.bridge.borrow_mut().lost_touch();
            self.wanted.borrow_mut().clone_from(&now);
            return Read {
                shown: now,
                availability: Availability::LastKnown,
                banner: loaded.banner,
                gave_way: Vec::new(),
                settled: false,
            };
        }
        let mut bridge = loaded.bridge;
        // Each keeps the moment and the inspection it was made on. One made over this queue's own
        // unanswered request was made over what became of that.
        let mut stamps = self.bridge.borrow().draft_queue(&now).stamps;
        for (key, live) in &loaded.ours {
            if let Some(stamp) = stamps.get_mut(key) {
                stamp.seen = Some(live.clone());
            }
        }
        bridge.restore_stamps(&stamps, &made);
        let mut gave_way = loaded.gave_way;
        let settled = !(loaded.ours.is_empty() && gave_way.is_empty());
        gave_way.retain(|key| !made.contains_key(key));
        let shown = overlay_pending(loaded.shown, &made);
        *self.bridge.borrow_mut() = bridge;
        self.wanted.borrow_mut().clone_from(&shown);
        self.known.set(availability == Availability::Live);
        Read {
            shown,
            availability,
            banner: loaded.banner,
            gave_way,
            settled,
        }
    }

    /// Store what is waiting. Returns when nothing is left to send or the store does not answer.
    /// A run that is out already is waited for and never doubled. After a request without an answer
    /// the queue is no longer [`Availability::Live`]: read the store before the next run.
    pub async fn send<T: DecisionTransport>(
        &self,
        t: &T,
        site_of: impl Fn(&str) -> String,
    ) -> SyncOutcome {
        let out = sync_decisions(&self.bridge, &self.turn, t, &self.wanted, site_of).await;
        if out.unreachable.is_some() {
            self.bridge.borrow_mut().lost_touch();
        }
        out
    }

    /// Whether a read of the store ended since the app started, with an answer or without.
    pub fn was_read(&self) -> bool {
        self.read_tried.get()
    }

    /// The decision on `key`, as the queue has it.
    pub fn shows(&self, key: &str) -> Option<Disposition> {
        self.wanted.borrow().get(key).cloned()
    }

    pub fn availability(&self) -> Availability {
        self.bridge.borrow().availability()
    }

    /// Whether nothing waits that the store would still take and every request was answered.
    pub fn is_empty(&self) -> bool {
        let bridge = self.bridge.borrow();
        !bridge.in_doubt() && bridge.next_ops(&self.wanted.borrow()).is_empty()
    }

    /// What the saved draft keeps of the queue, so a restart goes on with it.
    pub fn draft(&self, shown: &Shown) -> DraftQueue {
        self.bridge.borrow().draft_queue(shown)
    }

    /// The changes in `shown` the store does not hold, as an export lists them.
    pub fn unsynced(&self, shown: &Shown) -> Vec<UnsyncedChange> {
        self.bridge.borrow().unsynced(shown)
    }
}

#[cfg(test)]
mod tests;
