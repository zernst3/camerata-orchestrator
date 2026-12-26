//! Decisions the one table sent itself and got no answer to.

use super::*;

/// The request the table sends for the row `key`, which it shows with the decision `seen`.
fn request(key: &str, state: DecisionState, reason: &str, seen: &str) -> NewDecisionReq {
    let mut req = crate::tree::batch::site_decision_request(key, state, reason, "insp-1");
    req.seen_decision = Some(seen.to_string());
    req.decided_at = NOW.to_string();
    req
}

fn confirm(key: &str) -> NewDecisionReq {
    request(key, DecisionState::Confirmed, "", "")
}

fn shown(queue: &DecisionQueue) -> Option<TriageState> {
    let rows = queue.waiting_rows();
    let state = rows.get("a")?.as_ref().map(|d| {
        assert_eq!(waiting_key(&d.id), Some("a"));
        assert_eq!(d.decided_at, NOW);
        d.state.clone()
    });
    Some(match state {
        None => TriageState::Unresolved,
        Some(DecisionState::Confirmed) => TriageState::Confirmed,
        Some(DecisionState::TechDebtNow) => TriageState::TechDebt,
        Some(other) => panic!("{other:?}"),
    })
}

/// The server was away: the decision waits, shows on its row and is stored once.
#[test]
fn one_that_never_arrived_is_sent_when_the_server_is_back() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.gone.set(true);
    assert!(queue.keep(&confirm("a"), true));
    assert_eq!(shown(&queue), Some(CONFIRMED));
    assert!(!queue.is_empty());
    assert_eq!(queue.unsynced(&queue.wanted.borrow().clone()).len(), 1);

    store.gone.set(false);
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert!(queue.is_empty());
    assert_eq!(shown(&queue), None, "the store has it: the row shows that");
}

/// Only the answer was lost: the store is read first, and nothing is sent a second time.
#[test]
fn one_whose_answer_was_lost_is_found_and_not_sent_again() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.take(&confirm("a")).expect("stored");
    assert!(queue.keep(&confirm("a"), true));
    let found = read(&queue, &store);
    assert!(found.gave_way.is_empty() && found.settled);
    send(&queue, &store);
    assert_eq!(store.posted(), Vec::<String>::new());
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert!(queue.is_empty());
}

/// The row was decided elsewhere before the lost one could be: the newer word stands.
#[test]
fn one_made_on_an_old_row_gives_way() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    assert!(queue.keep(&confirm("a"), true));
    store.record("a", DecisionState::FalsePositive, "called by reflection");
    read(&queue, &store);
    assert_eq!(send(&queue, &store).changed, ["a"]);
    assert_eq!(store.holds("a"), (Some(DecisionState::FalsePositive), 1));
}

/// Taken back, or changed, before anybody knew that it was stored.
#[test]
fn the_last_word_on_a_waiting_row_is_what_the_store_ends_with() {
    for (last, ends) in [
        (None, None),
        (
            Some(DecisionState::TechDebtNow),
            Some(DecisionState::TechDebtNow),
        ),
    ] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        store.take(&confirm("a")).expect("stored");
        queue.keep(&confirm("a"), true);
        match last {
            None => queue.unresolve_waiting("a", NOW),
            Some(state) => {
                let id = waiting_id("a");
                assert!(queue.keep(&request("a", state, "", &id), false));
            }
        }
        let on_screen = if ends.is_none() {
            TriageState::Unresolved
        } else {
            TriageState::TechDebt
        };
        assert_eq!(shown(&queue), Some(on_screen));
        read(&queue, &store);
        let out = send(&queue, &store);
        assert!(out.changed.is_empty(), "nobody else decided it: {out:?}");
        assert_eq!(store.holds("a").0, ends);
        assert!(queue.is_empty());
    }
}

/// Undo on a waiting decision gives the row back what it showed before, stored or not.
#[test]
fn undo_on_a_waiting_decision_takes_back_that_one_only() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let first = store.record("a", DecisionState::Confirmed, "");
    read(&queue, &store);
    store.gone.set(true);
    assert!(queue.keep(&request("a", DecisionState::TechDebtNow, "", &first), true));
    assert_eq!(shown(&queue), Some(TriageState::TechDebt));
    queue.undo_waiting("a", NOW);
    store.gone.set(false);
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert_eq!(queue.stored_on("a"), first);
    assert!(queue.is_empty());
}

/// An undo without an answer waits too, and is not done twice when it had arrived.
#[test]
fn an_undo_without_an_answer_waits() {
    for arrived in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        let id = store.record("a", DecisionState::Confirmed, "");
        read(&queue, &store);
        if arrived {
            done(store.revoke(&id)).unwrap();
        }
        assert_eq!(queue.keep_undo(&id), Some("a".to_string()));
        assert_eq!(shown(&queue), Some(TriageState::Unresolved));
        assert!(read(&queue, &store).gave_way.is_empty());
        let out = send(&queue, &store);
        assert!(out.changed.is_empty(), "{out:?}");
        assert_eq!(store.holds("a"), (None, 1));
        assert!(queue.is_empty());
    }
}

/// What cannot wait here is refused, so the table says that it was not saved: an undo that would
/// take back more than its own record, a merge, and anything before the store was ever read.
#[test]
fn what_cannot_wait_is_refused() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    assert!(!queue.keep(&confirm("a"), true), "nothing was read yet");
    store.record("a", DecisionState::Confirmed, "");
    let second = store.record("a", DecisionState::Ignored, "accepted");
    read(&queue, &store);
    assert_eq!(queue.keep_undo(&second), None);
    assert_eq!(queue.keep_undo("a record nobody knows"), None);
    let merge = DecisionState::MergedInto("b".into());
    assert!(!queue.keep(&request("a", merge, "same", ""), true));
    let mut answers = confirm("a");
    answers.needed_me = Some(true);
    assert!(!queue.keep(&answers, true));
    assert!(queue.is_empty());
}
