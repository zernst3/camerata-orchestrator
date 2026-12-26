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
//!
//! The one table of the Inspection page sends its decisions itself, so that the row shows the
//! server's own record at once. One that got no answer comes here ([`DecisionQueue::keep`]), and
//! from then on it is like any other: said on the screen, kept in the saved draft, looked for in
//! the store and sent again until it is there. The table shows such rows from
//! [`DecisionQueue::waiting_rows`], under an id of their own ([`waiting_id`]).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use camerata_api_types::decisions::{Decision, NewDecisionReq, Scope, UnsyncedChange};
use camerata_api_types::review_view::DecisionView;
use tokio::sync::Mutex;

use crate::decision_sync::{load_decisions, sync_decisions, DecisionTransport, SyncOutcome};
use crate::decisions::{
    asked_for, changes_since, overlay_pending, state_of, Availability, DecisionBridge, DraftQueue,
};
use crate::triage::Disposition;

type Shown = HashMap<String, Disposition>;

const WAITING: &str = "waiting:";

/// The id a decision on the row `key` has on the screen while the store has not taken it.
pub fn waiting_id(key: &str) -> String {
    format!("{WAITING}{key}")
}

/// The row of a [`waiting_id`]; `None` for the id of a record of the store.
pub fn waiting_key(decision_id: &str) -> Option<&str> {
    decision_id.strip_prefix(WAITING)
}

/// The record the screen shows for `req` until the store has it.
pub fn waiting_record(req: &NewDecisionReq) -> Decision {
    Decision {
        ruling_scope: None,
        id: waiting_id(&req.key),
        key: req.key.clone(),
        state: req.state.clone(),
        reason: req.reason.trim().to_string(),
        scope: Scope::Site,
        applies_to: Vec::new(),
        except: Vec::new(),
        inherited_from: None,
        decided_by: req.decided_by.clone(),
        decided_at: req.decided_at.clone(),
        run_id: req.run_id.clone(),
        engine_version: String::new(),
        needed_me: None,
        sample_verdict: None,
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

#[derive(Default)]
pub struct DecisionQueue {
    bridge: RefCell<DecisionBridge>,
    wanted: RefCell<Shown>,
    /// What each row of the table that waits showed before its last decision, for one Undo.
    before: RefCell<Shown>,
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
        bridge.carry_own(&self.bridge.borrow(), &loaded.ours);
        bridge.carry_refused(&self.bridge.borrow());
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

    /// Take over a row decision the table made. `sent` says that it was sent and not answered, so
    /// the store may have it: it is looked for there before it is sent again. `false` when it
    /// cannot wait here: it is no plain decision on one row, or what the store holds was never
    /// read, so there is nothing to compare it with.
    pub fn keep(&self, req: &NewDecisionReq, sent: bool) -> bool {
        let Some(disposition) = asked_for(req) else {
            return false;
        };
        let mut bridge = self.bridge.borrow_mut();
        if bridge.availability() == Availability::Unknown {
            return false;
        }
        let mut wanted = self.wanted.borrow_mut();
        let was = wanted.get(&req.key).cloned().unwrap_or_default();
        self.before.borrow_mut().insert(req.key.clone(), was);
        if sent {
            bridge.decision_unanswered(req, &disposition);
        } else {
            bridge.ask_again(&req.key);
        }
        wanted.insert(req.key.clone(), disposition);
        bridge.observe(&wanted, &req.run_id, &req.decided_at);
        true
    }

    /// Undo on the decision that waits on the row `key`: the row shows what it showed before.
    pub fn undo_waiting(&self, key: &str, now: &str) {
        let was = self.before.borrow_mut().remove(key).unwrap_or_default();
        self.change(key, was, now);
    }

    /// Back to Unresolved for the row `key`, whose decision waits.
    pub fn unresolve_waiting(&self, key: &str, now: &str) {
        self.before.borrow_mut().remove(key);
        self.change(key, Disposition::default(), now);
    }

    fn change(&self, key: &str, to: Disposition, now: &str) {
        let mut wanted = self.wanted.borrow_mut();
        if to.state.is_decided() {
            wanted.insert(key.to_string(), to);
        } else {
            wanted.remove(key);
        }
        let mut bridge = self.bridge.borrow_mut();
        bridge.ask_again(key);
        let run = bridge.run_id().to_string();
        bridge.observe(&wanted, &run, now);
    }

    /// The record this queue stored on the row `key`, while it is the one in force: the answer to a
    /// screen that still shows the waiting decision the store has taken since. `None` when the
    /// waiting decision gave way: what is on the row then is another window's.
    pub fn stored_on(&self, key: &str) -> Option<String> {
        self.bridge.borrow().own_live(key)
    }

    /// The rows whose last change the store refused, each with its reason. They wait like the
    /// others and are not sent again until the reviewer asks again.
    pub fn refused(&self) -> HashMap<String, String> {
        let refusals = self.bridge.borrow().refusals(&self.wanted.borrow());
        refusals.into_iter().map(|r| (r.key, r.reason)).collect()
    }

    /// Take over the undo of the record `decision_id`, which was sent and not answered. Answers the
    /// row, or `None` when the undo cannot wait here: the record is not known as the only one on
    /// its row, so taking the row back would take back more than was asked.
    pub fn keep_undo(&self, decision_id: &str) -> Option<String> {
        let key = self.bridge.borrow_mut().undo_unanswered(decision_id)?;
        self.wanted.borrow_mut().remove(&key);
        Some(key)
    }

    /// The rows the store does not hold as the reviewer left them, each with the decision to show on
    /// it; `None` for one that was taken back.
    pub fn waiting_rows(&self) -> HashMap<String, Option<DecisionView>> {
        let DraftQueue {
            pending, stamps, ..
        } = self.draft(&self.wanted.borrow());
        let view = |key: &str, d: &Disposition| {
            Some(DecisionView {
                id: waiting_id(key),
                state: state_of(d)?,
                reason: d.reason.trim().to_string(),
                scope: Scope::Site,
                inherited_from: None,
                decided_by: String::new(),
                decided_at: stamps.get(key).map(|s| s.at.clone()).unwrap_or_default(),
                needed_me: None,
                confirmed_by_client: None,
                replaces: None,
            })
        };
        pending
            .iter()
            .map(|(key, d)| (key.clone(), view(key, d)))
            .collect()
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
