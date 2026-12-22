//! The queue against a store whose answers the test holds back.

use std::future::{poll_fn, Future};
use std::pin::Pin;
use std::task::{Context, Poll, Waker};

use camerata_api_types::decisions::{
    latest_on_row, Decision, DecisionState, DecisionsResp, MigrateDraftReq, NewDecisionReq, Scope,
};

use super::*;
use crate::decision_sync::{OpError, Stored};
use crate::triage::TriageState;

const NOW: &str = "2026-12-22T09:00:00Z";

/// A store that keeps what it takes and refuses a change made over another decision, as the
/// server does.
#[derive(Default)]
struct Store {
    records: RefCell<Vec<Decision>>,
    gone: Cell<bool>,
    /// While set, a post waits for its answer.
    holding: Cell<bool>,
    posts: RefCell<Vec<NewDecisionReq>>,
}

impl Store {
    fn record(&self, key: &str, state: DecisionState, reason: &str) -> String {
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
            decided_at: NOW.into(),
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

    fn posted(&self) -> Vec<String> {
        self.posts.borrow().iter().map(|p| p.key.clone()).collect()
    }
}

impl DecisionTransport for Store {
    async fn fetch(&self) -> Option<DecisionsResp> {
        (!self.gone.get()).then(|| DecisionsResp {
            decisions: self.records.borrow().clone(),
            standings: Vec::new(),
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
        poll_fn(|_| match self.holding.get() {
            true => Poll::Pending,
            false => Poll::Ready(()),
        })
        .await;
        let live = latest_on_row(&self.records.borrow(), &req.key).map(|d| d.id.clone());
        if req
            .seen_decision
            .as_ref()
            .is_some_and(|seen| *seen != live.unwrap_or_default())
        {
            return Err(OpError::Changed);
        }
        Ok(Stored {
            id: self.record(&req.key, req.state.clone(), &req.reason),
            replaced: false,
        })
    }
    async fn revoke(&self, id: &str) -> Result<(), OpError> {
        if self.gone.get() {
            return Err(OpError::Unreachable("gone".into()));
        }
        for d in self.records.borrow_mut().iter_mut().filter(|d| d.id == id) {
            d.revoked_at = Some(NOW.into());
        }
        Ok(())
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
    done(store.revoke(&old)).unwrap();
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
