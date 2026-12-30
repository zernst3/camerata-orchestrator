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
//! [`DecisionQueue::waiting_rows`], under an id of their own ([`waiting_id`]). What is no plain
//! decision on one row waits as it was sent ([`WaitingAsk`]).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use camerata_api_types::decisions::{
    latest_by_key, latest_on_row, ApplyKeptReq, Decision, NewDecisionReq, Scope, UnsyncedChange,
};
use camerata_api_types::review_view::DecisionView;
use tokio::sync::Mutex;

use crate::decision_sync::{
    load_decisions, sync_decisions, DecisionTransport, OpError, SyncOutcome,
};
use crate::decisions::{
    asked_for, changes_since, overlay_pending, state_of, Availability, DecisionBridge, DraftQueue,
};
use crate::triage::Disposition;

mod moments;
mod whole;
pub use moments::Moments;
use whole::{name_of, Found};
pub use whole::{Ask, WaitingAsk, NOT_TAKEN_BACK, STILL_WAITS};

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
        id: waiting_id(name_of(req)),
        key: name_of(req).to_string(),
        state: req.state.clone(),
        reason: req.reason.trim().to_string(),
        scope: req.scope.clone(),
        applies_to: Vec::new(),
        except: req.except.clone(),
        inherited_from: None,
        decided_by: req.decided_by.clone(),
        decided_at: req.decided_at.clone(),
        run_id: req.run_id.clone(),
        engine_version: String::new(),
        needed_me: req.needed_me,
        sample_verdict: req.sample_verdict.clone(),
        confirmed_by_client: None,
        kept_own: Vec::new(),
        replaces: None,
        revoked_at: None,
    }
}

/// Said on an undo of one row of a group decision that waits.
const PART_OF_A_GROUP: &str = "This decision belongs to a group decision that is not stored yet. \
Nothing was undone. Take back the group decision, or undo this row once it is stored.";

/// What to tell the reviewer about `w`, which is in the way of another decision.
fn why_it_waits(w: &WaitingAsk) -> &'static str {
    match w.refused.is_some() {
        true => NOT_TAKEN_BACK,
        false => STILL_WAITS,
    }
}

/// What is said once the reviewer took `what` back on so many `rows`.
fn taken_back_words(what: &str, rows: usize) -> String {
    let shows = match rows {
        0 | 1 => "The row shows",
        _ => "The rows show",
    };
    let what = what.trim_end_matches(',');
    format!("{what} was taken back. {shows} what is stored.")
}

/// What a read of the store said about the whole requests.
#[derive(Default)]
struct Looked {
    changed: bool,
    taken_back: Vec<WaitingAsk>,
    ended: Vec<WaitingAsk>,
}

/// A row before the last decision on it that waits.
#[derive(Default)]
struct Before {
    shows: Disposition,
    /// How severe the row was shown when `shows` was decided, when that waited too.
    severity: Option<String>,
    /// The record that stays on a row that showed no decision: one that does not count for it. None
    /// when the row showed no decision because the reviewer took it back.
    uncounted: Option<String>,
}

#[derive(Default)]
pub struct DecisionQueue {
    bridge: RefCell<DecisionBridge>,
    wanted: RefCell<Shown>,
    /// What each row of the table that waits had before its last decision, for one Undo.
    before: RefCell<HashMap<String, Before>>,
    turn: Mutex<()>,
    /// A read has ended, so the queue holds what waits, also when the store did not answer.
    read_tried: Cell<bool>,
    /// The store has answered.
    known: Cell<bool>,
    /// The requests that wait as they were sent, in their order.
    asks: RefCell<Vec<WaitingAsk>>,
    /// The record each of them became that the store has taken, by its name.
    became: RefCell<HashMap<String, String>>,
    /// Every record of the store as it was last read.
    records: RefCell<Vec<Decision>>,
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
    /// Whole requests that were stored and then taken back elsewhere: that is the newer word.
    pub asks_taken_back: Vec<WaitingAsk>,
    /// Applies of a group decision that is not in force any more. They are over.
    pub asks_ended: Vec<WaitingAsk>,
}

/// A request the server did not take, by which the reviewer takes it back.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Request {
    /// The change that waits on this row.
    Row(String),
    /// One that waits as it was sent.
    Whole(String),
}

/// What the screen says of one request the server did not take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotTaken {
    pub text: String,
    pub request: Request,
    /// The words of the button that takes it back; `None` where nothing can be taken back.
    pub take_back: Option<String>,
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
        if !self.read_tried.replace(true) {
            // What an earlier session left was sent before anything of this one.
            self.asks.borrow_mut().splice(0..0, saved.asks.clone());
        }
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
                asks_taken_back: Vec::new(),
                asks_ended: Vec::new(),
            };
        }
        let live = availability == Availability::Live;
        let looked = match live {
            true => self.look_for_asks(&loaded.decisions),
            false => Looked::default(),
        };
        if live {
            *self.records.borrow_mut() = loaded.decisions;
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
        let settled = !(loaded.ours.is_empty() && gave_way.is_empty()) || looked.changed;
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
            asks_taken_back: looked.taken_back,
            asks_ended: looked.ended,
        }
    }

    /// What `decisions` says about the whole requests. One the store has is over; one that was taken
    /// back while it waited becomes the undo of its record, however late that record appears.
    fn look_for_asks(&self, decisions: &[Decision]) -> Looked {
        let mut looked = Looked::default();
        self.asks.borrow_mut().retain_mut(|w| {
            if std::mem::take(&mut w.until_read) {
                w.refused = None;
            }
            let found = whole::find(w, decisions);
            looked.changed |= match found {
                Found::Waits => false,
                Found::MayArrive => w.waits(),
                _ => true,
            };
            match found {
                Found::Stored(id) if w.taken_back => {
                    let rows = whole::rows_after_undo(&id, false, decisions);
                    let undo = Ask::Undo {
                        decision_id: id,
                        whole_row: false,
                    };
                    *w = WaitingAsk::new(undo, rows);
                    true
                }
                Found::Stored(id) => {
                    self.note_became(w, id);
                    false
                }
                Found::TakenBack => {
                    looked.taken_back.push(w.clone());
                    false
                }
                Found::Ended => {
                    looked.ended.push(w.clone());
                    false
                }
                Found::MayArrive => {
                    w.may_still_arrive();
                    true
                }
                Found::Over => false,
                Found::Waits => true,
            }
        });
        looked
    }

    fn note_became(&self, w: &WaitingAsk, id: String) {
        if let Some(name) = w.name() {
            self.became.borrow_mut().insert(name.to_string(), id);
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
        let mut asked = SyncOutcome::default();
        self.send_asks(t, &site_of, &mut asked).await;
        let mut out = match asked.unreachable.is_some() {
            true => SyncOutcome {
                refused: self.bridge.borrow().refusals(&self.wanted.borrow()),
                ..SyncOutcome::default()
            },
            false => sync_decisions(&self.bridge, &self.turn, t, &self.wanted, &site_of).await,
        };
        out.stored_any |= asked.stored_any;
        out.failed |= asked.failed;
        out.unreachable = asked.unreachable.or(out.unreachable);
        out.asks_over = asked.asks_over;
        out.told = asked.told;
        if out.unreachable.is_some() || out.failed {
            self.bridge.borrow_mut().lost_touch();
        }
        out
    }

    /// Send the whole requests that wait, one after the other. One the server fails at does not
    /// keep the next one back.
    async fn send_asks<T: DecisionTransport>(
        &self,
        t: &T,
        site_of: &impl Fn(&str) -> String,
        out: &mut SyncOutcome,
    ) {
        let list: Vec<Ask> = self.asks.borrow().iter().map(|w| w.ask.clone()).collect();
        for ask in list {
            let _turn = self.turn.lock().await;
            if self.availability() != Availability::Live {
                return;
            }
            let goes_on = |w: &&WaitingAsk| w.ask == ask && w.goes_on() && !w.taken_back;
            if !self.asks.borrow().iter().any(|w| goes_on(&w)) {
                continue;
            }
            let answer = match &ask {
                Ask::Decide(req) => t.post(req).await.map(|stored| Some(stored.id)),
                Ask::Undo {
                    decision_id,
                    whole_row,
                } => t.revoke(decision_id, *whole_row).await.map(|()| None),
                Ask::Apply { decision_id, req } => t.apply(decision_id, req).await.map(|()| None),
            };
            let mut asks = self.asks.borrow_mut();
            let Some(at) = asks.iter().position(|w| w.ask == ask) else {
                continue;
            };
            let undo = matches!(ask, Ask::Undo { .. });
            match answer {
                // Taken back while it was on its way: its record is to go again.
                Ok(Some(id)) if asks[at].taken_back => {
                    asks[at].taken_back = false;
                    asks[at].ask = Ask::Undo {
                        decision_id: id,
                        whole_row: false,
                    };
                    out.stored_any = true;
                }
                Ok(id) => {
                    let done = asks.remove(at);
                    if let Some(id) = id {
                        self.note_became(&done, id);
                    }
                    out.stored_any = true;
                    out.asks_over = true;
                }
                // Already gone, or already taken back: as good as undone.
                Err(OpError::Refused {
                    status: 404 | 409, ..
                }) if undo => {
                    asks.remove(at);
                    out.asks_over = true;
                }
                Err(OpError::Changed(message)) => {
                    let gone = asks.remove(at);
                    out.asks_over = true;
                    if !gone.taken_back {
                        let what = gone.words(site_of);
                        out.told.push(match undo {
                            true => format!("{what}: {message}"),
                            false => format!("{what} was not stored. {message}"),
                        });
                    }
                }
                // Taken back while it was on its way, and the server did not take it either.
                Err(OpError::Refused { .. } | OpError::NoRows(_)) if asks[at].taken_back => {
                    asks.remove(at);
                    out.asks_over = true;
                }
                Err(OpError::Refused { status, message }) => {
                    asks[at].failed = None;
                    asks[at].refused = Some(message);
                    // Its group decision may have been taken back: the store is read to know.
                    out.asks_over |= status == 404 && matches!(ask, Ask::Apply { .. });
                }
                Err(OpError::NoRows(message)) => {
                    asks[at].refused = Some(message);
                    asks[at].until_read = true;
                }
                Err(OpError::Failed(message)) => {
                    asks[at].failed = Some(message);
                    out.failed = true;
                }
                Err(OpError::Unreachable(e)) => {
                    out.unreachable = Some(e);
                    return;
                }
            }
        }
    }

    /// What to tell the reviewer when something that waits is in the way of `req`: it would go over
    /// a decision the store does not have yet, and nobody could say over which one. A group decision
    /// leaves out the rows that wait with a decision of their own ([`Self::prepare`]).
    pub fn in_the_way(&self, req: &NewDecisionReq) -> Option<&'static str> {
        let written: std::collections::HashSet<&str> = whole::written_by(req).into_iter().collect();
        let in_the_way = |w: &&WaitingAsk| {
            // One the server did not take is replaced by the next decision on the same thing.
            let replaced = w.refused.is_some() && w.name() == Some(name_of(req));
            w.waits()
                && !replaced
                && (w.name() == Some(name_of(req)) || w.rows.keys().any(|k| written.contains(&**k)))
        };
        if let Some(w) = self.asks.borrow().iter().find(in_the_way) {
            return Some(why_it_waits(w));
        }
        if asked_for(req).is_some() {
            return None;
        }
        let waits = self.waiting_alone();
        let mut waits = waits.keys().filter(|k| written.contains(k.as_str()));
        waits.next().map(|_| STILL_WAITS)
    }

    /// `req` as the store can read it: a decision the screen still shows as waiting is named by the
    /// record it became, and a group decision leaves out the rows whose own decision waits.
    pub fn prepare(&self, req: &mut NewDecisionReq) {
        let records = self.records.borrow();
        // What is on the rows is worked out once for all of them, and only when a row asks.
        let live = std::cell::OnceCell::new();
        whole::with_stored_ids(req, |key| {
            let on_the_row = live.get_or_init(|| latest_by_key(&records)).get(key);
            let on_the_row = on_the_row.copied();
            self.stored_as(key, on_the_row)
                .or_else(|| self.under_a_refused_ask(key, on_the_row))
        });
        if let Scope::Node(_) = &req.scope {
            let members: std::collections::HashSet<&str> = req
                .seen_members
                .iter()
                .flatten()
                .map(|m| m.key.as_str())
                .collect();
            let mut own: Vec<String> = self
                .waiting_alone()
                .into_iter()
                .filter(|(key, d)| d.is_some() && members.contains(key.as_str()))
                .map(|(key, _)| key)
                .filter(|key| !req.except.contains(key))
                .collect();
            own.sort();
            req.except.extend(own);
        }
    }

    /// What the store holds on a row that shows a decision the server refused, blank for nothing.
    fn under_a_refused_ask(&self, key: &str, live: Option<&Decision>) -> Option<String> {
        let asks = self.asks.borrow();
        let refused = |w: &WaitingAsk| w.refused.is_some() && w.rows.contains_key(key);
        asks.iter().any(refused).then(|| {
            let shown = live.and_then(whole::view_of);
            shown.map(|d| d.id).unwrap_or_default()
        })
    }

    /// The server took `req`: one of the same name that it had refused is over.
    pub fn over_with(&self, req: &NewDecisionReq) {
        let mut asks = self.asks.borrow_mut();
        asks.retain(|w| w.refused.is_none() || w.name() != Some(name_of(req)));
    }

    /// The server applied the group decision `decision_id` to its kept rows: an apply of it that it
    /// had refused is over.
    pub fn over_with_apply(&self, decision_id: &str) {
        let is_it = |w: &WaitingAsk| matches!(&w.ask, Ask::Apply { decision_id: id, .. } if id == decision_id);
        let mut asks = self.asks.borrow_mut();
        asks.retain(|w| w.refused.is_none() || !is_it(w));
    }

    /// The server stored `done` for the table, which reads the rows again but not the store. An undo
    /// or an apply that then gets no answer finds its rows here.
    pub fn note_stored(&self, done: &Decision) {
        whole::add_stored(&mut self.records.borrow_mut(), done);
    }

    /// The same for records the server took back.
    pub fn note_taken_back(&self, ids: &[String], at: &str) {
        let mut records = self.records.borrow_mut();
        for d in records.iter_mut().filter(|d| ids.contains(&d.id)) {
            d.revoked_at.get_or_insert_with(|| at.to_string());
        }
    }

    /// Whether a change of this one row waits.
    pub fn waits_alone(&self, key: &str) -> bool {
        self.waiting_alone().contains_key(key)
    }

    /// Every change the server did not take, in words, until it is stored or taken back, each with
    /// the button that takes it back.
    pub fn not_taken(&self, site_of: impl Fn(&str) -> String) -> Vec<NotTaken> {
        let wanted = self.wanted.borrow();
        let rows = self.bridge.borrow().refusals(&wanted);
        let rows = rows.into_iter().map(|r| {
            let state = wanted.get(&r.key).filter(|_| !r.undo);
            NotTaken {
                text: r.text(),
                take_back: Some(match state {
                    Some(d) => format!("Take back {} on {}", d.state.label(), r.site),
                    None => format!("Take back this Undo on {}", r.site),
                }),
                request: Request::Row(r.key),
            }
        });
        let asks = self.asks.borrow();
        let asks = asks.iter().filter(|w| w.waits()).filter_map(|w| {
            Some(NotTaken {
                text: w.not_taken_text(&site_of)?,
                request: Request::Whole(w.handle()),
                take_back: w.can_be_taken_back().then(|| w.take_back_label(&site_of)),
            })
        });
        rows.chain(asks).collect()
    }

    /// The reviewer takes back a request the server did not take. Its rows show what the store holds
    /// and take a decision again, and nothing of it holds an export. Answers what to say, or `None`
    /// when it does not wait any more.
    pub fn take_back(
        &self,
        request: &Request,
        now: &str,
        site_of: impl Fn(&str) -> String,
    ) -> Option<String> {
        match request {
            Request::Row(key) => {
                let mut refusals = self.bridge.borrow().refusals(&self.wanted.borrow());
                let at = refusals.iter().position(|r| r.key == *key)?;
                let refused = refusals.swap_remove(at);
                let stored = self.bridge.borrow().snapshot().remove(key);
                self.before.borrow_mut().remove(key);
                self.change(key, stored.unwrap_or_default(), now);
                let what = match refused.undo {
                    true => "Your undo",
                    false => "Your decision",
                };
                Some(taken_back_words(&format!("{what} on {}", refused.site), 1))
            }
            Request::Whole(handle) => {
                let mut asks = self.asks.borrow_mut();
                let is_it = |w: &WaitingAsk| w.waits() && w.can_be_taken_back();
                let at = asks
                    .iter()
                    .position(|w| is_it(w) && w.handle() == *handle)?;
                let said = taken_back_words(&asks[at].words(&site_of), asks[at].rows.len());
                self.take_back_at(&mut asks, at);
                Some(said)
            }
        }
    }

    /// The state on the row as this queue has it, in words; `None` for no decision. A merge shows as
    /// one, although the queue itself never makes it.
    pub fn state_on(&self, key: &str) -> Option<&'static str> {
        let shown = self.shows(key).map(|d| d.state.label());
        shown.or_else(|| whole::before(key, &self.records.borrow()).map(|d| d.state.label()))
    }

    /// What was on the row when the store was last read, for the undo of everything on it.
    pub fn record_on(&self, key: &str) -> Option<String> {
        whole::before(key, &self.records.borrow()).map(|d| d.id)
    }

    /// Take over `req`, which was sent and not answered, as it is.
    pub fn keep_ask(&self, req: &NewDecisionReq) {
        let rows = whole::rows_of(req, &self.records.borrow());
        let mut asks = self.asks.borrow_mut();
        // One of the same name that was taken back may still arrive.
        asks.retain(|w| !w.waits() || w.name() != Some(name_of(req)));
        asks.push(WaitingAsk::new(Ask::Decide(Box::new(req.clone())), rows));
        self.bridge.borrow_mut().lost_touch();
    }

    /// Take over an undo that was sent and not answered, as it is. Answers its rows.
    pub fn keep_undo_ask(&self, decision_id: &str, whole_row: bool) -> Vec<String> {
        let rows = whole::rows_after_undo(decision_id, whole_row, &self.records.borrow());
        let keys = rows.keys().cloned().collect();
        self.push_ask(
            Ask::Undo {
                decision_id: decision_id.to_string(),
                whole_row,
            },
            rows,
        );
        keys
    }

    /// Take over an apply to kept rows that was sent and not answered. Answers its rows.
    pub fn keep_apply(&self, decision_id: &str, req: &ApplyKeptReq) -> Vec<String> {
        let rows = whole::rows_applied(decision_id, req, &self.records.borrow());
        let keys = rows.keys().cloned().collect();
        self.push_ask(
            Ask::Apply {
                decision_id: decision_id.to_string(),
                req: req.clone(),
            },
            rows,
        );
        keys
    }

    fn push_ask(&self, ask: Ask, rows: std::collections::BTreeMap<String, Option<DecisionView>>) {
        let mut asks = self.asks.borrow_mut();
        let new = WaitingAsk::new(ask, rows);
        // One the server had refused is asked again.
        asks.retain(|w| w.refused.is_none() || w.handle() != new.handle());
        if !asks.iter().any(|w| w.handle() == new.handle()) {
            asks.push(new);
        }
        self.bridge.borrow_mut().lost_touch();
    }

    /// Take back the whole request `name` (a group, or a row) that waits. Its rows show what they
    /// showed before it. `None` when none of that name waits.
    pub fn undo_ask(&self, name: &str) -> Option<Vec<String>> {
        let mut asks = self.asks.borrow_mut();
        let named = |w: &WaitingAsk| w.waits() && w.name() == Some(name);
        let at = asks.iter().position(named)?;
        let keys = asks[at].rows.keys().cloned().collect();
        self.take_back_at(&mut asks, at);
        Some(keys)
    }

    fn take_back_at(&self, asks: &mut Vec<WaitingAsk>, at: usize) {
        if asks[at].refused.take().is_some() {
            // The server said no to the last time it was sent. A decision was sent before that and
            // got no answer, so an earlier one may still arrive: it is looked for.
            match asks[at].ask {
                Ask::Decide(_) => asks[at].may_still_arrive(),
                Ask::Undo { .. } | Ask::Apply { .. } => drop(asks.remove(at)),
            }
            return;
        }
        let records = self.records.borrow();
        let live = latest_by_key(&records);
        for (key, shows) in &mut asks[at].rows {
            *shows = live.get(key.as_str()).copied().and_then(whole::view_of);
        }
        asks[at].taken_back = true;
        asks[at].failed = None;
        // The store is read before anything else is sent, to see whether it has it.
        self.bridge.borrow_mut().lost_touch();
    }

    /// Why the decision that a whole request puts on the row `key` cannot be undone on the row
    /// alone; `None` when none does.
    pub fn part_of_an_ask(&self, key: &str) -> Option<&'static str> {
        let asks = self.asks.borrow();
        let on_it = asks.iter().find(|w| w.rows.contains_key(key))?;
        Some(match on_it.refused.is_some() {
            true => NOT_TAKEN_BACK,
            false => PART_OF_A_GROUP,
        })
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
        let shows = wanted.get(&req.key).cloned().unwrap_or_default();
        let was = Before {
            severity: bridge.shown_severity(&req.key),
            uncounted: (!shows.state.is_decided())
                .then(|| bridge.left_under(&req.key))
                .flatten(),
            shows,
        };
        self.before.borrow_mut().insert(req.key.clone(), was);
        if sent {
            bridge.decision_unanswered(req, &disposition);
        } else {
            bridge.ask_again(&req.key, &req.run_id, &req.decided_at);
        }
        wanted.insert(req.key.clone(), disposition);
        bridge.observe(&wanted, &req.run_id, &req.decided_at);
        bridge.note_shown(req);
        self.over_with(req);
        true
    }

    /// Undo on the decision that waits on the row `key`: the row shows what it showed before.
    pub fn undo_waiting(&self, key: &str, now: &str) {
        let was = self.before.borrow_mut().remove(key).unwrap_or_default();
        self.change(key, was.shows, now);
        let mut bridge = self.bridge.borrow_mut();
        bridge.note_severity(key, was.severity);
        if let Some(id) = was.uncounted {
            bridge.note_leaves(key, id);
        }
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
        let run = bridge.run_id().to_string();
        bridge.ask_again(key, &run, now);
        bridge.observe(&wanted, &run, now);
    }

    /// The record this queue stored on the row `key`, while it is the one in force: the answer to a
    /// screen that still shows the waiting decision the store has taken since. `None` when the
    /// waiting decision gave way: what is on the row then is another window's.
    ///
    /// `key` can also be the name of a whole request that waited: the group it decided.
    pub fn stored_on(&self, key: &str) -> Option<String> {
        let records = self.records.borrow();
        self.stored_as(key, latest_on_row(&records, key))
    }

    /// [`Self::stored_on`] with the record `live` that is in force on the row.
    fn stored_as(&self, key: &str, live: Option<&Decision>) -> Option<String> {
        if let Some(own) = self.bridge.borrow().own_live(key) {
            return Some(own);
        }
        let (records, became) = (self.records.borrow(), self.became.borrow());
        let ours = |id: &str| became.values().any(|own| own == id);
        if let Some(d) = live {
            return (ours(&d.id) || d.inherited_from.as_deref().is_some_and(ours))
                .then(|| d.id.clone());
        }
        let id = became.get(key)?;
        let taken_back = records.iter().any(|d| d.id == *id && !d.is_active());
        (!taken_back).then(|| id.clone())
    }

    /// The rows whose last change the store refused, each with its reason. They wait like the
    /// others and are not sent again until the reviewer asks again.
    pub fn refused(&self) -> HashMap<String, String> {
        let refusals = self.bridge.borrow().refusals(&self.wanted.borrow());
        let mut out: HashMap<String, String> =
            refusals.into_iter().map(|r| (r.key, r.reason)).collect();
        for w in self.asks.borrow().iter() {
            if let Some(why) = w.refused.as_ref().or(w.failed.as_ref()) {
                out.extend(w.rows.keys().map(|key| (key.clone(), why.clone())));
            }
        }
        out
    }

    /// Take over the undo of the record `decision_id`, which was sent and not answered. Answers the
    /// row, or `None` when the undo cannot wait here: the record is not known as the only one on
    /// its row, so taking the row back would take back more than was asked.
    /// With `whole_row` everything on the row was to be taken back.
    pub fn keep_undo(&self, decision_id: &str, whole_row: bool, now: &str) -> Option<String> {
        let mut bridge = self.bridge.borrow_mut();
        let key = bridge.undo_unanswered(decision_id, whole_row)?;
        let mut wanted = self.wanted.borrow_mut();
        wanted.remove(&key);
        // It waits from now on, over the record it was made on.
        let run = bridge.run_id().to_string();
        bridge.observe(&wanted, &run, now);
        Some(key)
    }

    /// The rows the store does not hold as the reviewer left them, each with the decision to show on
    /// it; `None` for one that was taken back.
    pub fn waiting_rows(&self) -> HashMap<String, Option<DecisionView>> {
        let mut rows = self.waiting_alone();
        rows.extend(self.asks.borrow().iter().flat_map(|w| w.rows.clone()));
        rows
    }

    /// The ones that wait as the state of one row.
    fn waiting_alone(&self) -> HashMap<String, Option<DecisionView>> {
        let DraftQueue {
            pending, stamps, ..
        } = self.bridge.borrow().draft_queue(&self.wanted.borrow());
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
        !bridge.in_doubt()
            && bridge.next_ops(&self.wanted.borrow()).is_empty()
            && !self.asks.borrow().iter().any(WaitingAsk::goes_on)
    }

    /// What the saved draft keeps of the queue, so a restart goes on with it.
    pub fn draft(&self, shown: &Shown) -> DraftQueue {
        DraftQueue {
            asks: self.asks.borrow().clone(),
            ..self.bridge.borrow().draft_queue(shown)
        }
    }

    /// [`Self::unsynced`] for an export where no screen shows the decisions.
    pub fn unsynced_here(&self) -> Vec<UnsyncedChange> {
        self.unsynced(&self.wanted.borrow())
    }

    /// The changes in `shown` the store does not hold, as an export lists them.
    pub fn unsynced(&self, shown: &Shown) -> Vec<UnsyncedChange> {
        let mut out = self.bridge.borrow().unsynced(shown);
        let asks = self.asks.borrow();
        let asks = asks.iter().filter(|w| w.waits());
        for change in asks.flat_map(WaitingAsk::unsynced) {
            if !out.iter().any(|c| c.key == change.key) {
                out.push(change);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
