//! The queue against a store whose answers the test holds back.

use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use camerata_api_types::decisions::{
    latest_on_row, Decision, DecisionState, DecisionsResp, MigrateDraftReq, NewDecisionReq, Scope,
    SiteStanding, StaleDecision,
};

use super::*;
use crate::decision_sync::{OpError, Stored};
use crate::triage::{TechDebtBucket, TriageState};

mod from_the_table;
mod taken_back;
mod whole;

const NOW: &str = "2026-12-22T09:00:00Z";
/// When Review or another window decides.
const ELSEWHERE: &str = "2026-12-22T09:30:00Z";

/// What becomes of the next request.
#[derive(Clone, Copy, Default, PartialEq)]
enum Fate {
    #[default]
    Answered,
    /// The store does it and the answer is lost.
    AnswerLost,
    /// The sender gives up before the store has it. It arrives at [`Store::land`].
    Late,
}

/// A store that keeps what it takes and refuses a change made over another decision, as the
/// server does.
#[derive(Default)]
struct Store {
    records: RefCell<Vec<Decision>>,
    gone: Cell<bool>,
    /// While set, a post waits for its answer.
    holding: Cell<bool>,
    posts: RefCell<Vec<NewDecisionReq>>,
    next: Cell<Fate>,
    late: RefCell<Option<NewDecisionReq>>,
    /// While set, every post is refused with these words.
    refuses: Cell<Option<&'static str>>,
    /// While set, there is no inspection to decide on.
    no_rows: Cell<bool>,
    /// While set, the server fails at every write on this row.
    fails_at: Cell<Option<&'static str>>,
    applied: RefCell<Vec<(String, ApplyKeptReq)>>,
    /// The stale decision waiting on the row `a`.
    stale: Cell<Option<&'static str>>,
    /// The record that does not count for the row `a` any more, while it is the one in force.
    stopped: RefCell<Option<String>>,
}

fn stale_on_a(id: &str) -> SiteStanding {
    SiteStanding {
        key: "a".into(),
        decision: None,
        new_since_decision: None,
        stale: Some(StaleDecision {
            decision_id: id.into(),
            from_key: "old a".into(),
            state: DecisionState::Ignored,
            reason: "accepted".into(),
            decided_at: NOW.into(),
            inherited_from: None,
        }),
        stopped: None,
    }
}

/// What the server says when it fails at a write.
const FAILED: &str = "The decisions could not be written to disk.";

impl Store {
    /// Review, or another window, decides the row.
    fn record(&self, key: &str, state: DecisionState, reason: &str) -> String {
        self.record_at(key, state, reason, ELSEWHERE)
    }

    fn record_at(&self, key: &str, state: DecisionState, reason: &str, at: &str) -> String {
        let mut records = self.records.borrow_mut();
        let id = format!("dec-{}", records.len() + 1);
        records.push(Decision {
            ruling_scope: None,
            id: id.clone(),
            key: key.into(),
            state,
            reason: reason.into(),
            scope: Scope::Site,
            applies_to: Vec::new(),
            except: Vec::new(),
            inherited_from: None,
            decided_by: "reviewer".into(),
            decided_at: at.into(),
            run_id: "insp-1".into(),
            engine_version: "v".into(),
            needed_me: None,
            sample_verdict: None,
            confirmed_by_client: None,
            kept_own: Vec::new(),
            replaces: None,
            revoked_at: None,
        });
        id
    }

    fn stopped_on_a(&self) -> Option<SiteStanding> {
        use camerata_api_types::decisions::{AppliedDecision, WhyStopped};
        let records = self.records.borrow();
        let live = latest_on_row(&records, "a")?;
        (self.stopped.borrow().as_ref() == Some(&live.id)).then(|| {
            let mut on_a = SiteStanding {
                key: "a".into(),
                decision: Some(AppliedDecision {
                    decision_id: live.id.clone(),
                    state: live.state.clone(),
                    reason: live.reason.clone(),
                    inherited_from: live.inherited_from.clone(),
                }),
                new_since_decision: None,
                stale: None,
                stopped: None,
            };
            on_a.stop(WhyStopped::SeverityWentUp);
            on_a
        })
    }

    fn posted(&self) -> Vec<String> {
        self.posts.borrow().iter().map(|p| p.key.clone()).collect()
    }

    /// Record `req` as the server does: refused over another decision, and answered with the
    /// record that is there when it is `req` itself.
    fn take(&self, req: &NewDecisionReq) -> Result<Stored, OpError> {
        if let Scope::Node(node) = &req.scope {
            return self.take_group(node, req);
        }
        let live = latest_on_row(&self.records.borrow(), &req.key).cloned();
        let live_id = live.as_ref().map_or("", |d| d.id.as_str());
        if req.seen_decision.as_ref().is_some_and(|s| s != live_id) {
            return live
                .filter(|d| {
                    (&d.state, d.reason.as_str(), d.decided_at.as_str())
                        == (&req.state, req.reason.as_str(), req.decided_at.as_str())
                })
                .map(|d| Stored {
                    id: d.id,
                    replaced: false,
                })
                .ok_or(OpError::Changed(
                    "Decided elsewhere after you looked: a.".into(),
                ));
        }
        Ok(Stored {
            id: self.record_at(&req.key, req.state.clone(), &req.reason, &req.decided_at),
            replaced: false,
        })
    }

    /// The same for a group: refused as a whole when one row is not as its sender saw it.
    fn take_group(&self, node: &str, req: &NewDecisionReq) -> Result<Stored, OpError> {
        let there = self.records.borrow().iter().rev().find_map(|d| {
            (d.is_active() && d.key == node && d.decided_at == req.decided_at).then(|| d.id.clone())
        });
        if let Some(id) = there {
            return Ok(Stored {
                id,
                replaced: false,
            });
        }
        let members: Vec<_> = req.seen_members.iter().flatten().collect();
        let members = members.iter().filter(|m| !req.except.contains(&m.key));
        for m in members.clone() {
            if latest_on_row(&self.records.borrow(), &m.key).map_or("", |d| &d.id) != m.decision {
                return Err(OpError::Changed(
                    "This group changed since you opened it.".into(),
                ));
            }
        }
        let id = self.record_at(node, req.state.clone(), &req.reason, &req.decided_at);
        if let Some(d) = self.records.borrow_mut().last_mut() {
            d.scope = req.scope.clone();
            d.applies_to = members.clone().map(|m| m.key.clone()).collect();
        }
        for m in members {
            self.record_at(&m.key, req.state.clone(), &req.reason, &req.decided_at);
            if let Some(d) = self.records.borrow_mut().last_mut() {
                d.inherited_from = Some(id.clone());
            }
        }
        Ok(Stored {
            id,
            replaced: false,
        })
    }

    /// The late request arrives after all.
    fn land(&self) {
        let late = self.late.take().expect("a late request");
        let _ = self.take(&late);
    }

    fn lose_the_next_answer(&self) {
        self.next.set(Fate::AnswerLost);
    }

    /// The state in force on the row, and how many records it ever had.
    fn holds(&self, key: &str) -> (Option<DecisionState>, usize) {
        let records = self.records.borrow();
        (
            latest_on_row(&records, key).map(|d| d.state.clone()),
            records.iter().filter(|d| d.key == key).count(),
        )
    }
}

impl DecisionTransport for Store {
    async fn fetch(&self) -> Option<DecisionsResp> {
        (!self.gone.get()).then(|| DecisionsResp {
            decisions: self.records.borrow().clone(),
            standings: self
                .stale
                .get()
                .map(stale_on_a)
                .into_iter()
                .chain(self.stopped_on_a())
                .collect(),
            migrated_from_draft: true,
            latest_run_id: "insp-1".into(),
        })
    }
    async fn migrate(&self, _: &MigrateDraftReq) -> Result<(), OpError> {
        Ok(())
    }
    async fn post(&self, req: &NewDecisionReq) -> Result<Stored, OpError> {
        if self.gone.get() {
            return Err(OpError::Unreachable("gone".into()));
        }
        self.posts.borrow_mut().push(req.clone());
        if self.fails_at.get().is_some_and(|key| key == req.key) {
            return Err(OpError::Failed(FAILED.into()));
        }
        if self.no_rows.get() {
            return Err(OpError::NoRows("no inspection yet".into()));
        }
        poll_fn(|_| match self.holding.get() {
            true => Poll::Pending,
            false => Poll::Ready(()),
        })
        .await;
        if let Some(message) = self.refuses.get() {
            return Err(OpError::Refused {
                status: 422,
                message: message.into(),
            });
        }
        match self.next.take() {
            Fate::Answered => self.take(req),
            Fate::AnswerLost => {
                let _ = self.take(req);
                Err(OpError::Unreachable("the answer was lost".into()))
            }
            Fate::Late => {
                self.late.replace(Some(req.clone()));
                Err(OpError::Unreachable("no answer in time".into()))
            }
        }
    }
    async fn apply(&self, id: &str, req: &ApplyKeptReq) -> Result<(), OpError> {
        if self.gone.get() {
            return Err(OpError::Unreachable("gone".into()));
        }
        let status = match self
            .records
            .borrow()
            .iter()
            .any(|d| d.id == id && d.is_active())
        {
            false => Some((404, "This decision is not there any more.")),
            true => self.refuses.get().map(|message| (422, message)),
        };
        if let Some((status, message)) = status {
            let message = message.to_string();
            return Err(OpError::Refused { status, message });
        }
        self.applied
            .borrow_mut()
            .push((id.to_string(), req.clone()));
        Ok(())
    }
    async fn revoke(&self, id: &str, whole_row: bool) -> Result<(), OpError> {
        if self.gone.get() {
            return Err(OpError::Unreachable("gone".into()));
        }
        let row = self.records.borrow().iter().find(|d| d.id == id).cloned();
        if row
            .as_ref()
            .is_some_and(|d| self.fails_at.get() == Some(&d.key))
        {
            return Err(OpError::Failed(FAILED.into()));
        }
        let of_it = |d: &Decision| {
            d.id == id
                || d.inherited_from.as_deref() == Some(id)
                || whole_row && row.as_ref().is_some_and(|r| r.key == d.key)
        };
        for d in self.records.borrow_mut().iter_mut().filter(|d| of_it(d)) {
            d.revoked_at = Some(NOW.into());
        }
        // The server names the row when it was decided after the record.
        let records = self.records.borrow();
        let since = |d: &&Decision| row.as_ref().is_some_and(|r| r.key == d.key);
        let after = records.iter().skip_while(|d| d.id != id).skip(1);
        let decided_since = after.filter(|d| d.is_active()).find(since);
        match self.next.take() {
            Fate::Answered if decided_since.is_some() => {
                Err(OpError::Changed("Decided again since: a.".into()))
            }
            Fate::Answered => Ok(()),
            _ => Err(OpError::Unreachable("the answer was lost".into())),
        }
    }
}

fn step<F: Future>(f: &mut Pin<Box<F>>) -> Option<F::Output> {
    match f.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(out) => Some(out),
        Poll::Pending => None,
    }
}

fn done<F: Future>(f: F) -> F::Output {
    step(&mut Box::pin(f)).expect("nothing holds it back")
}

fn screen(rows: &[(&str, TriageState)]) -> Shown {
    rows.iter()
        .map(|(key, state)| {
            let decided = Disposition {
                state: *state,
                ..Disposition::default()
            };
            ((*key).to_string(), decided)
        })
        .collect()
}

fn read(queue: &DecisionQueue, store: &Store) -> Read {
    done(queue.read(store, &DraftQueue::default(), || None))
}

fn send(queue: &DecisionQueue, store: &Store) -> SyncOutcome {
    done(queue.send(store, str::to_string))
}

const CONFIRMED: TriageState = TriageState::Confirmed;

/// Review is opened and closed while a batch is being stored: the read waits its turn, a second
/// run joins in, and each decision is stored once.
#[test]
fn a_read_and_a_second_run_in_the_middle_of_a_batch_store_nothing_twice() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.want(
        &screen(&[("a", CONFIRMED), ("b", CONFIRMED), ("c", CONFIRMED)]),
        NOW,
    );
    store.holding.set(true);
    let mut first = Box::pin(queue.send(&store, str::to_string));
    assert!(step(&mut first).is_none());
    let saved = DraftQueue::default();
    let mut reread = Box::pin(queue.read(&store, &saved, || None));
    let mut second = Box::pin(queue.send(&store, str::to_string));
    assert!(step(&mut reread).is_none() && step(&mut second).is_none());
    assert_eq!(store.posted(), ["a"], "one request is out");

    store.holding.set(false);
    let (mut a, mut b, mut c) = (false, false, false);
    for _ in 0..20 {
        a = a || step(&mut first).is_some();
        b = b
            || step(&mut reread).is_some_and(|read| {
                assert_eq!(read.shown.len(), 3, "what still waits is shown");
                true
            });
        c = c || step(&mut second).is_some();
    }
    assert!(a && b && c);
    let mut posted = store.posted();
    posted.sort();
    assert_eq!(posted, ["a", "b", "c"]);
    assert!(queue.is_empty());
}

/// A decision made on the screen while the store is read for the first time stays, although the
/// screen shows nothing of the queue yet.
#[test]
fn a_decision_made_during_the_first_read_stays() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let looks = Cell::new(0);
    let on_screen = || {
        looks.set(looks.get() + 1);
        let made_meanwhile = looks.get() > 1;
        (!queue.was_read()).then(|| match made_meanwhile {
            true => screen(&[("a", CONFIRMED)]),
            false => Shown::new(),
        })
    };
    let saved = DraftQueue::default();
    let shown = done(queue.read(&store, &saved, on_screen)).shown;
    assert_eq!(shown, screen(&[("a", CONFIRMED)]));
}

/// The server goes away with a decision waiting, and a read meets it gone: what waits stays, and
/// is stored when the server is back.
#[test]
fn what_waits_outlives_a_read_that_fails() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.gone.set(true);
    queue.want(&screen(&[("a", CONFIRMED)]), NOW);
    assert!(send(&queue, &store).unreachable.is_some());
    let shown = read(&queue, &store);
    assert_eq!(shown.availability, Availability::LastKnown);
    assert_eq!(shown.shown, screen(&[("a", CONFIRMED)]));

    store.gone.set(false);
    assert_eq!(read(&queue, &store).availability, Availability::Live);
    send(&queue, &store);
    assert_eq!(store.posted(), ["a"]);
    assert!(queue.is_empty());
}

/// The row was decided again elsewhere while the first decision waited: the newer one stands, the
/// waiting one is named and dropped, and the screen shows what the store holds.
#[test]
fn a_waiting_decision_gives_way_to_a_newer_one() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.gone.set(true);
    queue.want(&screen(&[("a", CONFIRMED), ("b", CONFIRMED)]), NOW);
    send(&queue, &store);
    store.gone.set(false);
    store.record("a", DecisionState::FalsePositive, "called by reflection");
    // Reading first, as the screen does after Review, does not make the old one look new.
    read(&queue, &store);

    let out = send(&queue, &store);
    assert_eq!(out.changed, ["a"]);
    let shown = read(&queue, &store).shown;
    assert_eq!(shown["a"].state, TriageState::FalsePositive);
    assert_eq!(shown["a"].reason, "called by reflection");
    assert_eq!(shown["b"].state, CONFIRMED);
    assert!(queue.is_empty());
    assert_eq!(store.records.borrow().len(), 2, "one record for each row");
}

/// The same for a decision that was taken back: the undo is not used on the newer decision.
#[test]
fn a_waiting_undo_never_takes_back_a_newer_decision() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let old = store.record("a", DecisionState::Confirmed, "");
    read(&queue, &store);
    store.gone.set(true);
    queue.want(&Shown::new(), NOW);
    send(&queue, &store);
    store.gone.set(false);
    done(store.revoke(&old, false)).unwrap();
    store.record("a", DecisionState::FalsePositive, "called by reflection");
    read(&queue, &store);

    assert_eq!(send(&queue, &store).changed, ["a"]);
    let shown = read(&queue, &store).shown;
    assert_eq!(shown["a"].state, TriageState::FalsePositive);
    assert!(store.records.borrow()[1].is_active());
    assert!(queue.is_empty());
}

/// The store does not answer the first read either: what the saved draft holds still waits when
/// a later read gets through.
#[test]
fn a_first_read_that_fails_keeps_what_the_draft_holds() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    store.gone.set(true);
    let saved = DraftQueue {
        pending: screen(&[("a", CONFIRMED)]),
        ..DraftQueue::default()
    };
    let first = done(queue.read(&store, &saved, || None));
    assert_eq!(first.availability, Availability::Unknown);
    store.gone.set(false);
    assert_eq!(read(&queue, &store).shown, screen(&[("a", CONFIRMED)]));
    send(&queue, &store);
    assert_eq!(store.posted(), ["a"]);
}

/// A change of mind while the first decision is on its way is made over that one, not refused.
#[test]
fn a_change_of_mind_during_the_store_is_stored_after_it() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.want(&screen(&[("a", CONFIRMED)]), NOW);
    store.holding.set(true);
    let mut run = Box::pin(queue.send(&store, str::to_string));
    assert!(step(&mut run).is_none());
    queue.want(&screen(&[("a", TriageState::TechDebt)]), NOW);
    store.holding.set(false);
    let out = step(&mut run).expect("both are stored");
    assert!(out.changed.is_empty() && out.refused.is_empty());
    let seen: Vec<Option<String>> = store
        .posts
        .borrow()
        .iter()
        .map(|p| p.seen_decision.clone())
        .collect();
    assert_eq!(seen, [Some(String::new()), Some("dec-1".to_string())]);
}

/// The app is closed with a decision waiting: the saved draft brings it back, with the decision it
/// was made over.
#[test]
fn a_restart_goes_on_with_what_waited() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    let rows = screen(&[("a", CONFIRMED), ("b", CONFIRMED)]);
    store.gone.set(true);
    queue.want(&rows, NOW);
    let saved = queue.draft(&rows);

    store.gone.set(false);
    store.record("b", DecisionState::Ignored, "client accepts it");
    let restarted = DecisionQueue::default();
    let first = done(restarted.read(&store, &saved, || None));
    assert_eq!(first.shown.len(), 2);
    let out = send(&restarted, &store);
    assert_eq!((out.posted.len(), out.changed), (1, vec!["b".to_string()]));
}

// ── after an undo ─────────────────────────────────────────────────────────────────────────

const FALSE_POSITIVE: TriageState = TriageState::FalsePositive;

/// One round of the task that empties the queue, as the desk of the app does it. Returns the rows
/// that gave way to a decision made elsewhere.
fn round(queue: &DecisionQueue, store: &Store) -> Vec<String> {
    let mut gave_way = Vec::new();
    if queue.availability() != Availability::Live {
        gave_way = read(queue, store).gave_way;
        if queue.availability() != Availability::Live {
            return gave_way;
        }
    }
    let changed = send(queue, store).changed;
    if !changed.is_empty() {
        gave_way.extend(read(queue, store).gave_way);
    }
    gave_way.extend(changed);
    gave_way
}

/// Rounds until nothing waits.
fn rounds(queue: &DecisionQueue, store: &Store) -> Vec<String> {
    let mut gave_way = Vec::new();
    for _ in 0..6 {
        gave_way.extend(round(queue, store));
        if queue.is_empty() {
            return gave_way;
        }
    }
    panic!("the queue never empties: {:?}", store.records.borrow());
}

/// The reviewer puts `state` on the row, `None` for taken back.
fn decide(queue: &DecisionQueue, state: Option<TriageState>, now: &str) {
    let rows: Vec<_> = state.into_iter().map(|s| ("a", s)).collect();
    queue.want(&screen(&rows), now);
}

/// A row the Queue shows as undecided although it has a record: merged in Review, or put back after
/// the engine threw it out.
fn undecided_with_a_record() -> [DecisionState; 2] {
    [
        DecisionState::MergedInto("b".into()),
        DecisionState::EngineRestored,
    ]
}

/// The reviewer decides such a row, takes that back, twice, and decides again: the record under it
/// is what each new decision is made over, so all of them are stored.
#[test]
fn a_decision_after_an_undo_is_stored_on_a_merged_and_on_a_restored_row() {
    for earlier in undecided_with_a_record() {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        store.record("a", earlier.clone(), "same cause");
        assert!(read(&queue, &store).shown.is_empty(), "shown as undecided");
        for state in [CONFIRMED, TriageState::TechDebt] {
            decide(&queue, Some(state), NOW);
            assert!(rounds(&queue, &store).is_empty(), "{earlier:?}");
            decide(&queue, None, NOW);
            assert!(rounds(&queue, &store).is_empty(), "{earlier:?}");
            assert_eq!(store.holds("a").0, Some(earlier.clone()));
        }
        decide(&queue, Some(FALSE_POSITIVE), NOW);
        assert!(rounds(&queue, &store).is_empty(), "{earlier:?}");
        assert_eq!(store.holds("a"), (Some(DecisionState::FalsePositive), 4));
        let seen: Vec<_> = store.posts.borrow().iter().map(seen_by).collect();
        assert_eq!(seen, ["dec-1", "dec-1", "dec-1"]);
    }
}

fn seen_by(post: &NewDecisionReq) -> String {
    post.seen_decision.clone().expect("the post says")
}

/// The same after the store was read in between, or the app was closed: an undo takes back the
/// reviewer's decision and leaves the merge or the restore.
#[test]
fn an_undo_after_a_read_leaves_the_merge_or_the_restore_under_it() {
    for earlier in undecided_with_a_record() {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        store.record("a", earlier.clone(), "same cause");
        store.record("a", DecisionState::Confirmed, "");
        assert_eq!(read(&queue, &store).shown, screen(&[("a", CONFIRMED)]));
        decide(&queue, None, NOW);
        assert!(rounds(&queue, &store).is_empty());
        assert_eq!(store.holds("a").0, Some(earlier.clone()));
        decide(&queue, Some(FALSE_POSITIVE), NOW);
        assert!(rounds(&queue, &store).is_empty(), "{earlier:?}");
        assert_eq!(store.holds("a").0, Some(DecisionState::FalsePositive));
    }
}

// ── a lost answer ─────────────────────────────────────────────────────────────────────────

const LATER: &str = "2026-12-22T09:01:00Z";

/// The row is Confirmed, the store has it and its answer is lost.
fn confirmed_with_the_answer_lost() -> (DecisionQueue, Store) {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    decide(&queue, Some(CONFIRMED), NOW);
    store.lose_the_next_answer();
    assert!(send(&queue, &store).unreachable.is_some());
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    (queue, store)
}

fn agree(queue: &DecisionQueue, store: &Store, state: Option<TriageState>) {
    let rows: Vec<_> = state.into_iter().map(|s| ("a", s)).collect();
    let known = queue.shows("a").map(|d| d.state);
    assert_eq!(known, state, "the screen");
    assert_eq!(read(queue, store).shown, screen(&rows), "the store");
    assert!(queue.is_empty());
}

/// Nothing changed since: the store is read first and has it, so it is not sent again.
#[test]
fn a_decision_whose_answer_was_lost_is_found_in_the_store() {
    let (queue, store) = confirmed_with_the_answer_lost();
    assert!(!queue.is_empty(), "nobody knows yet");
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.posted(), ["a"]);
    agree(&queue, &store, Some(CONFIRMED));
}

/// Taken back before anybody knew that the store has it.
#[test]
fn a_decision_whose_answer_was_lost_can_be_taken_back() {
    let (queue, store) = confirmed_with_the_answer_lost();
    decide(&queue, None, LATER);
    assert!(!queue.is_empty(), "the store may hold it");
    assert_eq!(queue.unsynced(&Shown::new()).len(), 1, "an export waits");
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (None, 1));
    agree(&queue, &store, None);
}

/// Another decision before anybody knew that the store has the first: it was made over that one.
#[test]
fn a_change_of_mind_after_a_lost_answer_is_stored() {
    let (queue, store) = confirmed_with_the_answer_lost();
    decide(&queue, Some(FALSE_POSITIVE), LATER);
    assert!(rounds(&queue, &store).is_empty(), "nobody else decided");
    assert_eq!(store.holds("a"), (Some(DecisionState::FalsePositive), 2));
    agree(&queue, &store, Some(FALSE_POSITIVE));
}

/// The reviewer changes their mind while the read that follows the lost answer is out.
#[test]
fn a_change_of_mind_during_the_read_after_a_lost_answer_is_stored() {
    for (mind, held) in [
        (None, None),
        (Some(FALSE_POSITIVE), Some(DecisionState::FalsePositive)),
    ] {
        let (queue, store) = confirmed_with_the_answer_lost();
        let looks = Cell::new(0);
        let rows: Vec<_> = mind.into_iter().map(|s| ("a", s)).collect();
        let on_screen = || {
            looks.set(looks.get() + 1);
            if looks.get() == 1 {
                return Some(screen(&[("a", CONFIRMED)]));
            }
            queue.want(&screen(&rows), LATER);
            Some(screen(&rows))
        };
        let shown = done(queue.read(&store, &DraftQueue::default(), on_screen)).shown;
        assert_eq!(shown, screen(&rows));
        assert!(rounds(&queue, &store).is_empty(), "{mind:?}");
        assert_eq!(store.holds("a").0, held);
        agree(&queue, &store, mind);
    }
}

/// The answer to an undo is lost and the row is decided again, the same way or another.
#[test]
fn a_decision_after_an_undo_whose_answer_was_lost_is_stored() {
    for (again, held) in [
        (CONFIRMED, DecisionState::Confirmed),
        (FALSE_POSITIVE, DecisionState::FalsePositive),
    ] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        store.record("a", DecisionState::Confirmed, "");
        read(&queue, &store);
        decide(&queue, None, NOW);
        store.lose_the_next_answer();
        assert!(send(&queue, &store).unreachable.is_some());
        assert_eq!(store.holds("a"), (None, 1));

        decide(&queue, Some(again), LATER);
        assert!(rounds(&queue, &store).is_empty(), "{again:?}");
        assert_eq!(store.holds("a"), (Some(held), 2));
        agree(&queue, &store, Some(again));
    }
}

/// One answer of a batch is lost: every row is stored once and none is reported.
#[test]
fn a_batch_with_one_lost_answer_stores_every_row_once() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    let rows = screen(&[("a", CONFIRMED), ("b", CONFIRMED), ("c", CONFIRMED)]);
    queue.want(&rows, NOW);
    store.holding.set(true);
    let mut run = Box::pin(queue.send(&store, str::to_string));
    assert!(step(&mut run).is_none());
    store.holding.set(false);
    store.lose_the_next_answer();
    assert!(step(&mut run).expect("it ends").unreachable.is_some());
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.posted(), ["a", "b", "c"]);
    assert_eq!(read(&queue, &store).shown, rows);
    assert_eq!(store.records.borrow().len(), 3);
}

/// The row was decided elsewhere on top of the decision whose answer was lost: that one stands.
#[test]
fn a_newer_decision_over_one_whose_answer_was_lost_stands() {
    for mind in [Some(CONFIRMED), Some(FALSE_POSITIVE), None] {
        let (queue, store) = confirmed_with_the_answer_lost();
        store.record("a", DecisionState::Ignored, "client accepts it");
        decide(&queue, mind, LATER);
        assert_eq!(rounds(&queue, &store), ["a"], "{mind:?}: said once");
        assert_eq!(store.holds("a"), (Some(DecisionState::Ignored), 2));
        assert_eq!(
            read(&queue, &store).shown["a"].state,
            TriageState::Ignored,
            "{mind:?}"
        );
    }
}

/// The request arrives after the sender gave up and read the store.
#[test]
fn a_request_that_arrives_late_is_still_known_as_the_queues_own() {
    for (mind, held) in [
        (Some(CONFIRMED), (Some(DecisionState::Confirmed), 1)),
        (
            Some(FALSE_POSITIVE),
            (Some(DecisionState::FalsePositive), 2),
        ),
        (None, (None, 1)),
    ] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        decide(&queue, Some(CONFIRMED), NOW);
        store.next.set(Fate::Late);
        send(&queue, &store);
        decide(&queue, mind, LATER);
        assert!(read(&queue, &store).gave_way.is_empty());
        store.land();
        read(&queue, &store);
        assert!(rounds(&queue, &store).is_empty(), "{mind:?}");
        assert_eq!(store.holds("a"), held, "{mind:?}");
        agree(&queue, &store, mind);
    }
}

/// The same between the read and the next decision: the refusal is not taken for somebody else's.
#[test]
fn a_refusal_because_of_a_late_request_is_not_final() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    decide(&queue, Some(CONFIRMED), NOW);
    store.next.set(Fate::Late);
    send(&queue, &store);
    decide(&queue, Some(FALSE_POSITIVE), LATER);
    read(&queue, &store);
    store.land();
    assert!(rounds(&queue, &store).is_empty(), "nobody else decided");
    assert_eq!(store.holds("a"), (Some(DecisionState::FalsePositive), 2));
}

/// The task that sent a decision is dropped with its answer on the way (the export's own run ends
/// with its screen): the queue finds out what became of it.
#[test]
fn a_run_that_is_dropped_leaves_no_decision_unknown() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    decide(&queue, Some(CONFIRMED), NOW);
    store.holding.set(true);
    let mut run = Box::pin(queue.send(&store, str::to_string));
    assert!(step(&mut run).is_none());
    let sent = store.posts.borrow()[0].clone();
    let _ = store.take(&sent);
    drop(run);
    store.holding.set(false);
    decide(&queue, None, LATER);
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (None, 1));
}

// ── a lost answer and a restart, or a second window ───────────────────────────────────────

/// The app after a restart, or a second window: a new queue over the saved draft.
fn opened_again(store: &Store, saved: &DraftQueue) -> DecisionQueue {
    let queue = DecisionQueue::default();
    done(queue.read(store, saved, || None));
    queue
}

/// The app is closed after a lost answer, with the first decision, another one or none on the row.
#[test]
fn a_restart_after_a_lost_answer_keeps_the_last_word() {
    for (mind, held) in [
        (Some(CONFIRMED), (Some(DecisionState::Confirmed), 1)),
        (
            Some(FALSE_POSITIVE),
            (Some(DecisionState::FalsePositive), 2),
        ),
        (None, (None, 1)),
    ] {
        let (queue, store) = confirmed_with_the_answer_lost();
        decide(&queue, mind, LATER);
        let rows: Vec<_> = mind.into_iter().map(|s| ("a", s)).collect();
        let restarted = opened_again(&store, &queue.draft(&screen(&rows)));
        assert!(rounds(&restarted, &store).is_empty(), "{mind:?}");
        assert_eq!(store.holds("a"), held, "{mind:?}");
        agree(&restarted, &store, mind);
    }
}

/// The app is closed while the first decision is on its way and the reviewer has changed it: the
/// draft that was saved then knows of the request.
#[test]
fn a_restart_during_a_request_keeps_the_last_word() {
    for (mind, held) in [
        (
            Some(FALSE_POSITIVE),
            (Some(DecisionState::FalsePositive), 2),
        ),
        (None, (None, 1)),
    ] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        decide(&queue, Some(CONFIRMED), NOW);
        store.holding.set(true);
        let mut run = Box::pin(queue.send(&store, str::to_string));
        assert!(step(&mut run).is_none());
        decide(&queue, mind, LATER);
        let rows: Vec<_> = mind.into_iter().map(|s| ("a", s)).collect();
        let saved = queue.draft(&screen(&rows));
        let sent = store.posts.borrow()[0].clone();
        let _ = store.take(&sent);
        store.holding.set(false);

        let restarted = opened_again(&store, &saved);
        assert!(rounds(&restarted, &store).is_empty(), "{mind:?}");
        assert_eq!(store.holds("a"), held, "{mind:?}");
        agree(&restarted, &store, mind);
    }
}

/// A second window opens on the saved draft while the first waits: the decision is stored once and
/// both show it.
#[test]
fn two_windows_with_the_same_waiting_decision_store_it_once() {
    let (first, store) = confirmed_with_the_answer_lost();
    let second = opened_again(&store, &first.draft(&screen(&[("a", CONFIRMED)])));
    assert!(rounds(&second, &store).is_empty());
    assert!(rounds(&first, &store).is_empty());
    assert_eq!(store.records.borrow().len(), 1);
    agree(&first, &store, Some(CONFIRMED));
    agree(&second, &store, Some(CONFIRMED));
}

/// The second window decides over the decision the first got no answer for, or takes it back. That
/// is the newer word: the first window says so and does not put its own back.
#[test]
fn the_other_windows_newer_word_stands_after_a_lost_answer() {
    for (word, held) in [
        (
            Some(FALSE_POSITIVE),
            (Some(DecisionState::FalsePositive), 2),
        ),
        (None, (None, 1)),
    ] {
        let (first, store) = confirmed_with_the_answer_lost();
        let second = opened_again(&store, &DraftQueue::default());
        decide(&second, word, LATER);
        assert!(rounds(&second, &store).is_empty());
        assert_eq!(rounds(&first, &store), ["a"], "{word:?}: said once");
        assert_eq!(store.holds("a"), held, "{word:?}");
        agree(&first, &store, word);
    }
}

/// An undo met no server and the reviewer decided the same again, so the store never needed to
/// change. When another window takes the decision back later, that is its word and not the old
/// undo: this window says so and does not put the decision back.
#[test]
fn another_windows_undo_is_not_taken_for_an_old_one_of_this_window() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let confirmed = store.record("a", DecisionState::Confirmed, "");
    read(&queue, &store);
    store.gone.set(true);
    decide(&queue, None, NOW);
    assert!(send(&queue, &store).unreachable.is_some());
    decide(&queue, Some(CONFIRMED), LATER);
    store.gone.set(false);
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));

    done(store.revoke(&confirmed, false)).unwrap();
    let seen = read(&queue, &store);
    assert_eq!((seen.gave_way, seen.settled), (vec!["a".to_string()], true));
    assert!(rounds(&queue, &store).is_empty(), "said once");
    assert_eq!(store.holds("a"), (None, 1));
    agree(&queue, &store, None);
}

/// The same with an earlier decision under it (#1805): the other window took back the last one, so
/// the earlier one is in force again. That is no work of this window, which says so and leaves it.
#[test]
fn another_windows_undo_down_to_an_earlier_decision_is_not_this_windows_work() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    store.record("a", DecisionState::Ignored, "accepted");
    let confirmed = store.record("a", DecisionState::Confirmed, "");
    read(&queue, &store);
    store.gone.set(true);
    decide(&queue, None, NOW);
    assert!(send(&queue, &store).unreachable.is_some());
    decide(&queue, Some(CONFIRMED), LATER);
    store.gone.set(false);
    assert!(rounds(&queue, &store).is_empty());

    done(store.revoke(&confirmed, false)).unwrap();
    let seen = read(&queue, &store);
    assert_eq!((seen.gave_way, seen.settled), (vec!["a".to_string()], true));
    assert_eq!(seen.shown["a"].state, TriageState::Ignored);
    assert!(rounds(&queue, &store).is_empty(), "said once");
    assert_eq!(store.holds("a"), (Some(DecisionState::Ignored), 2));
}

/// The server fails at one row (#1805): its words are said, the row beside it is stored, and the
/// failed one is sent again by itself until it is stored.
#[test]
fn a_row_the_server_fails_at_does_not_keep_the_next_one_back() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let old = store.record("c", DecisionState::Confirmed, "");
    read(&queue, &store);
    store.fails_at.set(Some("a"));
    queue.want(
        &screen(&[("a", CONFIRMED), ("b", CONFIRMED), ("c", CONFIRMED)]),
        NOW,
    );
    let out = send(&queue, &store);
    assert!(out.failed && out.unreachable.is_none());
    assert_eq!(store.posted(), ["a", "b"]);
    let said: Vec<&str> = out.refused.iter().map(|r| r.reason.as_str()).collect();
    assert_eq!(said, [FAILED]);
    assert!(!queue.is_empty(), "it is offered again");
    let wanted = queue.wanted.borrow().clone();
    assert_eq!(queue.unsynced(&wanted).len(), 1, "and holds an export");

    // The same for an undo it fails at.
    store.fails_at.set(Some("c"));
    queue.want(&screen(&[("a", CONFIRMED), ("b", CONFIRMED)]), LATER);
    read(&queue, &store);
    let out = send(&queue, &store);
    assert!(out.failed);
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert_eq!(
        store.holds("c"),
        (Some(DecisionState::Confirmed), 1),
        "{old}"
    );

    store.fails_at.set(None);
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("c"), (None, 1));
    assert!(queue.refused().is_empty());
}

/// A decision made over a stale one names it, also when it is sent much later (#798, #1713).
#[test]
fn a_waiting_decision_says_which_stale_one_it_replaces() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    store.stale.set(Some("dec-9"));
    read(&queue, &store);
    store.gone.set(true);
    decide(&queue, Some(CONFIRMED), NOW);
    send(&queue, &store);
    let saved = queue.draft(&queue.wanted.borrow());
    store.gone.set(false);
    // A newer one waits there by now: the one the screen showed is still the one that is named.
    store.stale.set(Some("dec-10"));
    let again = opened_again(&store, &saved);
    send(&again, &store);
    assert_eq!(store.posts.borrow()[0].replaces.as_deref(), Some("dec-9"));
}

/// "Tech debt, now" is changed to Confirmed and that answer is lost. The screen still has the "now"
/// and the store keeps none for Confirmed: they mean the same, so it is not stored again.
#[test]
fn a_bucket_the_store_does_not_keep_is_no_difference() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    let now_is = |state| {
        let row = Disposition {
            state,
            bucket: TechDebtBucket::Now,
            ..Disposition::default()
        };
        Shown::from([("a".to_string(), row)])
    };
    queue.want(&now_is(TriageState::TechDebt), NOW);
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (Some(DecisionState::TechDebtNow), 1));

    queue.want(&now_is(CONFIRMED), LATER);
    store.lose_the_next_answer();
    assert!(send(&queue, &store).unreachable.is_some());
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 2));

    // The bucket still counts where the store keeps it.
    queue.want(&screen(&[("a", TriageState::TechDebt)]), LATER);
    assert!(rounds(&queue, &store).is_empty());
    queue.want(&now_is(TriageState::TechDebt), LATER);
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (Some(DecisionState::TechDebtNow), 4));
}
