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
            };
        }
        let mut bridge = loaded.bridge;
        // Each keeps the moment and the inspection it was made on.
        bridge.restore_stamps(&self.bridge.borrow().draft_queue(&now).stamps, &made);
        let shown = overlay_pending(loaded.shown, &made);
        *self.bridge.borrow_mut() = bridge;
        self.wanted.borrow_mut().clone_from(&shown);
        self.known.set(availability == Availability::Live);
        Read {
            shown,
            availability,
            banner: loaded.banner,
        }
    }

    /// Store what is waiting. Returns when nothing is left to send or the store does not answer.
    /// A run that is out already is waited for and never doubled.
    pub async fn send<T: DecisionTransport>(
        &self,
        t: &T,
        site_of: impl Fn(&str) -> String,
    ) -> SyncOutcome {
        sync_decisions(&self.bridge, &self.turn, t, &self.wanted, site_of).await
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

    /// Whether anything waits that the store would still take.
    pub fn is_empty(&self) -> bool {
        self.bridge
            .borrow()
            .next_ops(&self.wanted.borrow())
            .is_empty()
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
