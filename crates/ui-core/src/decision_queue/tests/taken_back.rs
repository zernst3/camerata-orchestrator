//! What the reviewer takes back, and what is over by itself: a request the server refuses is never
//! there for good, and one that was taken back does not come back when it arrives late.

use camerata_api_types::decisions::{KeptRow, UnsyncedKind};

use super::whole::{decide_on, group, held, said, waits, GROUP};
use super::*;

const LATER: &str = "2026-12-22T09:05:00Z";
const IGNORED: DecisionState = DecisionState::Ignored;

/// Press the only button there is on the lines, and answer what was said.
fn press_take_back(queue: &DecisionQueue) -> (String, String) {
    let lines = queue.not_taken(str::to_string);
    let [line] = &lines[..] else {
        panic!("{lines:?}");
    };
    let label = line.take_back.clone().expect("a button");
    let done = queue.take_back(&line.request, LATER, str::to_string);
    let again = queue.take_back(&line.request, LATER, str::to_string);
    assert_eq!(again, None, "pressed twice");
    (label, done.expect("it was there"))
}

/// Nothing waits, nothing holds an export, and the row takes the next decision.
fn free(queue: &DecisionQueue, store: &Store, key: &str) {
    assert!(held(queue).is_empty() && queue.is_empty() && said(queue).is_empty());
    assert!(queue.waiting_rows().is_empty());
    let next = decide_on(key, DecisionState::MergedInto("z".into()));
    assert_eq!(queue.in_the_way(&next), None);
    assert_eq!(queue.part_of_an_ask(key), None);
    // Also after a restart: the draft holds nothing that would be sent and refused again.
    let shown = queue.wanted.borrow().clone();
    let again = opened_again(store, &queue.draft(&shown));
    rounds(&again, store);
    assert!(said(&again).is_empty() && held(&again).is_empty());
}

/// Two rows with decisions of their own, a group decision beside them, and its apply to both.
fn apply_to_two(store: &Store) -> (String, ApplyKeptReq) {
    let own = ["a", "b"].map(|key| KeptRow {
        key: key.into(),
        decision: store.record(key, DecisionState::Confirmed, ""),
        severity: String::new(),
    });
    let node = store.take(&group(IGNORED, &[("c", "")])).unwrap().id;
    let req = ApplyKeptReq {
        fix: None,
        seen: Some(own.to_vec()),
        decided_at: NOW.to_string(),
    };
    (node, req)
}

/// An apply waits, and its group decision is taken back elsewhere: it is over, with a line that
/// says so, also when the server's refusal is the first to say it.
#[test]
fn an_apply_whose_group_decision_was_taken_back_ends_by_itself_and_says_so() {
    for refused_first in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        let (node, req) = apply_to_two(&store);
        read(&queue, &store);
        queue.keep_apply(&node, &req);
        if refused_first {
            read(&queue, &store);
        }
        done(store.revoke(&node, false)).unwrap();
        if refused_first {
            let out = send(&queue, &store);
            assert!(out.asks_over, "the store is to be read");
        }
        let seen = read(&queue, &store);
        let ended = seen.asks_ended.iter();
        let ended: Vec<_> = ended.map(|w| w.ended_text(&str::to_string)).collect();
        assert_eq!(
            ended,
            [
                "Your group decision Ignored for 2 rows with decisions of their own was not \
                 stored, because that group decision was taken back meanwhile. The rows keep the \
                 decisions they had."
            ]
        );
        assert!(seen.settled, "the page is read again");
        free(&queue, &store, "a");
        assert_eq!(store.holds("a").0, Some(DecisionState::Confirmed));
        assert!(store.applied.borrow().is_empty());
    }
}

/// An apply the server refuses for any other reason is taken back from the line that says so.
#[test]
fn a_refused_apply_is_taken_back_from_its_line() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let (node, req) = apply_to_two(&store);
    read(&queue, &store);
    queue.keep_apply(&node, &req);
    store.refuses.set(Some("This Fix was split."));
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(
        said(&queue),
        [
            "Your group decision Ignored for 2 rows with decisions of their own was not stored: \
             This Fix was split. It stays in your saved review and an export waits for it. Take it \
             back here to decide the rows again."
        ]
    );
    let next = decide_on("a", DecisionState::FalsePositive);
    assert_eq!(queue.in_the_way(&next), Some(NOT_TAKEN_BACK));
    assert_eq!(queue.part_of_an_ask("a"), Some(NOT_TAKEN_BACK));
    assert_eq!(held(&queue).len(), 2);

    let (label, done) = press_take_back(&queue);
    assert_eq!(label, "Take back Ignored on 2 rows");
    assert_eq!(
        done,
        "Your group decision Ignored for 2 rows with decisions of their own was taken back. The \
         rows show what is stored."
    );
    store.refuses.set(None);
    free(&queue, &store, "a");
}

/// Pressed again, a refused apply is asked again; once the server applied it, its line is gone.
#[test]
fn a_refused_apply_gives_way_to_the_same_one_again() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let (node, req) = apply_to_two(&store);
    read(&queue, &store);
    let refused = || {
        queue.keep_apply(&node, &req);
        store.refuses.set(Some("Not now."));
        rounds(&queue, &store);
        assert_eq!(said(&queue).len(), 1);
        store.refuses.set(None);
    };
    refused();
    queue.over_with_apply("another");
    assert_eq!(said(&queue).len(), 1);
    queue.over_with_apply(&node);
    assert!(said(&queue).is_empty() && held(&queue).is_empty());
    refused();
    queue.keep_apply(&node, &req);
    // Pressed once more while it waits: it is the same one, and the first press counts.
    let later = ApplyKeptReq {
        decided_at: LATER.to_string(),
        ..req.clone()
    };
    queue.keep_apply(&node, &later);
    rounds(&queue, &store);
    assert_eq!(*store.applied.borrow(), [(node.clone(), req.clone())]);
    assert!(said(&queue).is_empty() && held(&queue).is_empty());
}

/// A group decision, a merge, a row put back and an undo that the server refuses for good: none is
/// there for good.
#[test]
fn whatever_the_server_refuses_can_be_taken_back() {
    let merge = decide_on("a", DecisionState::MergedInto("b".into()));
    let put_back = decide_on("a", DecisionState::EngineRestored);
    let rows = [("a", ""), ("b", "")];
    for (req, label) in [
        (group(IGNORED, &rows), "Take back Ignored on 2 rows"),
        (merge, "Take back Merged on a"),
        (put_back, "Take back Put back on a"),
    ] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        queue.keep_ask(&req);
        store
            .refuses
            .set(Some("This group is not in the latest inspection."));
        rounds(&queue, &store);
        assert!(said(&queue)[0].contains("This group is not in the latest inspection."));
        assert_eq!(press_take_back(&queue).0, label);
        free(&queue, &store, "a");
        assert_eq!(store.holds("a"), (None, 0));
    }
}

/// The same for the decision on one row and its undo: the row shows what the store holds again.
#[test]
fn a_refused_change_of_one_row_can_be_taken_back() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let first = store.record("a", DecisionState::Confirmed, "");
    read(&queue, &store);
    let mut req = decide_on("a", DecisionState::FalsePositive);
    req.seen_decision = Some(first.clone());
    assert!(queue.keep(&req, true));
    // The screen that knew what was there before it is gone.
    queue.before.borrow_mut().clear();
    store.refuses.set(Some("Not this one."));
    assert!(rounds(&queue, &store).is_empty());
    let (label, done) = press_take_back(&queue);
    assert_eq!(label, "Take back False positive on a");
    assert_eq!(
        done,
        "Your decision on a was taken back. The row shows what is stored."
    );
    store.refuses.set(None);
    rounds(&queue, &store);
    free(&queue, &store, "a");
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert_eq!(queue.shows("a").unwrap().state, CONFIRMED);
}

/// The server fails at one, so it may have it all the same. A decision can be taken back, and is
/// looked for; an apply and an undo are only sent again.
#[test]
fn one_the_server_fails_at_is_taken_back_only_when_it_can_be_looked_for() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.fails_at.set(Some("a"));
    queue.keep_ask(&decide_on("a", DecisionState::MergedInto("b".into())));
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(
        said(&queue),
        [
            "Your decision Merged on a was not stored yet: The decisions could not be written to \
             disk. It is sent again by itself and an export waits for it."
        ]
    );
    press_take_back(&queue);
    store.fails_at.set(None);
    rounds(&queue, &store);
    free(&queue, &store, "a");
    assert_eq!(store.holds("a").0, None);

    let first = store.record("a", DecisionState::Confirmed, "");
    let second = store.record("a", IGNORED, "accepted");
    read(&queue, &store);
    queue.keep_undo_ask(&second, false);
    store.fails_at.set(Some("a"));
    read(&queue, &store);
    send(&queue, &store);
    let lines = queue.not_taken(str::to_string);
    assert_eq!(lines[0].take_back, None);
    assert_eq!(
        queue.take_back(&lines[0].request, LATER, str::to_string),
        None
    );
    store.fails_at.set(None);
    rounds(&queue, &store);
    assert_eq!(
        latest_on_row(&store.records.borrow(), "a").unwrap().id,
        first
    );
}

/// Taken back while nobody knew what became of it; the store is read and does not have it; then the
/// request arrives after all. Its record is taken back too, whatever it decides and also when the
/// app was closed in between. For a row this holds already
/// ([`super::a_request_that_arrives_late_is_still_known_as_the_queues_own`]).
#[test]
fn one_that_was_taken_back_does_not_come_back_when_it_arrives_late() {
    let rows = [("a", ""), ("b", "")];
    for req in [
        group(IGNORED, &rows),
        decide_on("a", DecisionState::MergedInto("b".into())),
        decide_on("a", DecisionState::EngineRestored),
    ] {
        for restarted in [false, true] {
            let (mut queue, store) = (DecisionQueue::default(), Store::default());
            read(&queue, &store);
            queue.keep_ask(&req);
            assert!(queue.undo_ask(name_of(&req)).is_some());
            assert!(rounds(&queue, &store).is_empty());
            // Nothing is said of it any more, and nothing waits for it.
            free(&queue, &store, "a");
            assert_eq!(queue.undo_ask(name_of(&req)), None);
            if restarted {
                let draft = queue.draft(&Shown::new());
                let text = serde_json::to_string(&draft.asks).unwrap();
                assert!(!text.contains("seen_members\":["), "only its name: {text}");
                let asks = serde_json::from_str(&text).unwrap();
                queue = opened_again(&store, &DraftQueue { asks, ..draft });
            }
            store.take(&req).unwrap();
            assert_eq!(store.holds("a").0, Some(req.state.clone()), "it arrived");
            let seen = read(&queue, &store);
            assert!(seen.settled, "the page is read again");
            assert_eq!(held(&queue)[0].1, UnsyncedKind::Undo, "an export is told");
            assert_eq!(waits(&queue, "a"), Some(None), "undecided at once");
            rounds(&queue, &store);
            assert_eq!((store.holds("a").0, store.holds("b").0), (None, None));
            free(&queue, &store, "a");
        }
    }
}

/// Decided again after it was taken back, the group has a decision of its own time, and that stands
/// however late the first one arrives.
#[test]
fn the_same_decided_again_stands_when_the_first_one_arrives_late() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    let first = group(IGNORED, &[("a", "")]);
    queue.keep_ask(&first);
    queue.undo_ask(GROUP);
    rounds(&queue, &store);
    let mut again = first.clone();
    again.decided_at = LATER.to_string();
    queue.keep_ask(&again);
    // The first one arrives before the second one, which was made over an undecided row.
    let late = store.take(&first).unwrap().id;
    rounds(&queue, &store);
    let records = store.records.borrow();
    assert!(!records.iter().any(|d| d.id == late && d.is_active()));
    drop(records);
    // The reviewer's second decision was refused over it, and is made again.
    queue.keep_ask(&again);
    rounds(&queue, &store);
    assert_eq!(store.holds("a").0, Some(IGNORED));
    let records = store.records.borrow();
    let live = latest_on_row(&records, "a").unwrap();
    assert_eq!(live.decided_at, LATER);
}

/// Taken back while its request is on its way and the server takes it: its record goes again.
/// Refused, there is nothing to take back and nothing to say.
#[test]
fn one_taken_back_while_it_is_on_its_way_is_taken_back_in_the_store_too() {
    for refused in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        queue.keep_ask(&group(IGNORED, &[("a", ""), ("b", "")]));
        read(&queue, &store);
        store.holding.set(true);
        store.refuses.set(refused.then_some("Not now."));
        let mut run = Box::pin(queue.send(&store, str::to_string));
        assert!(step(&mut run).is_none(), "it is out");
        assert!(queue.undo_ask(GROUP).is_some());
        store.holding.set(false);
        let out = step(&mut run).expect("answered");
        drop(run);
        assert_eq!(out.stored_any, !refused);
        assert!(said(&queue).is_empty() && out.told.is_empty());
        assert_eq!(held(&queue).is_empty(), refused, "an export is told");
        store.refuses.set(None);
        rounds(&queue, &store);
        assert_eq!((store.holds("a").0, store.holds("b").0), (None, None));
        free(&queue, &store, "a");
    }
}

/// The store was read and does not have it, and it was not sent again yet when it is taken back.
/// Then nothing is sent, and nothing is left that waits.
#[test]
fn one_taken_back_after_a_read_leaves_nothing_behind() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.keep_ask(&group(IGNORED, &[("a", "")]));
    read(&queue, &store);
    assert_eq!(queue.availability(), Availability::Live);
    queue.undo_ask(GROUP);
    assert_ne!(
        queue.availability(),
        Availability::Live,
        "the store is read before anything else is sent"
    );
    rounds(&queue, &store);
    assert!(store.posted().is_empty());
    free(&queue, &store, "a");
}

/// The server took the next decision on a group whose last one it had refused: that one is over.
#[test]
fn a_refused_request_gives_way_to_the_next_decision_on_the_same_group() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.refuses.set(Some("Not now."));
    queue.keep_ask(&group(IGNORED, &[("a", ""), ("b", "")]));
    rounds(&queue, &store);
    let mut next = group(DecisionState::Confirmed, &[("a", ""), ("b", "")]);
    assert_eq!(queue.in_the_way(&next), None, "it takes the place of that");
    queue.over_with(&decide_on("a", DecisionState::Confirmed));
    assert_eq!(said(&queue).len(), 1, "not of a decision on one row");
    next.decided_at = LATER.to_string();
    queue.over_with(&next);
    free(&queue, &store, "a");
}

/// A decision got no answer, was sent again and refused, and the reviewer took the line back. The
/// first one arrives after all: it is taken back too, also after a restart.
#[test]
fn a_refused_decision_that_was_taken_back_does_not_stay_when_its_first_request_arrives() {
    let mut merge = decide_on("a", DecisionState::MergedInto("b".into()));
    merge.reason = "same cause".into();
    for sent in [group(IGNORED, &[("a", ""), ("b", "")]), merge] {
        for restart in [false, true] {
            let (mut queue, store) = (DecisionQueue::default(), Store::default());
            read(&queue, &store);
            queue.keep_ask(&sent);
            store.refuses.set(Some("Not now."));
            rounds(&queue, &store);
            press_take_back(&queue);
            store.refuses.set(None);
            free(&queue, &store, "a");
            if restart {
                let shown = queue.wanted.borrow().clone();
                queue = opened_again(&store, &queue.draft(&shown));
            }
            store.take(&sent).unwrap();
            assert!(store.holds("a").0.is_some());
            read(&queue, &store);
            rounds(&queue, &store);
            assert_eq!(store.holds("a").0, None, "restart: {restart}");
            assert!(held(&queue).is_empty() && said(&queue).is_empty());
        }
    }
}

/// A row that the reviewer had decided on the row itself keeps that while a group decision waits.
#[test]
fn a_waiting_group_decision_leaves_a_row_with_a_decision_of_its_own_alone() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let own = store.record("a", DecisionState::Confirmed, "");
    let older = store
        .take(&{
            let mut req = group(DecisionState::Confirmed, &[("b", "")]);
            req.scope = Scope::Node("rule:SEC-1".into());
            req
        })
        .unwrap()
        .id;
    assert_eq!(older, "dec-2");
    read(&queue, &store);
    queue.keep_ask(&group(IGNORED, &[("a", &own), ("b", "dec-3"), ("c", "")]));
    assert_eq!(waits(&queue, "a"), None);
    assert_eq!(waits(&queue, "b"), Some(Some(IGNORED)));
    assert_eq!(waits(&queue, "c"), Some(Some(IGNORED)));
}

/// The table says which earlier decision a new one replaces. It is that one that is sent, not the
/// one that waits on the row by then.
#[test]
fn a_waiting_decision_replaces_the_earlier_one_its_screen_showed() {
    for sent in [true, false] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        store.stale.set(Some("dec-now"));
        read(&queue, &store);
        let mut req = decide_on("a", DecisionState::Confirmed);
        req.replaces = Some("dec-shown".into());
        assert!(queue.keep(&req, sent));
        rounds(&queue, &store);
        let posts = store.posts.borrow();
        assert_eq!(posts[0].replaces.as_deref(), Some("dec-shown"));
    }
}

/// A group of 5,000 rows among 30,000 records: taking it back, and deciding a refused one again,
/// look at the records once and not once for each row.
#[test]
fn a_large_group_is_taken_back_and_decided_again_at_once() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    for n in 0..30_000 {
        store.record(&format!("row {n}"), DecisionState::Confirmed, "");
    }
    for d in store.records.borrow_mut().iter_mut() {
        d.inherited_from = None;
    }
    read(&queue, &store);
    let keys: Vec<String> = (0..5_000).map(|n| format!("new {n}")).collect();
    let rows: Vec<(&str, &str)> = keys.iter().map(|k| (k.as_str(), "")).collect();
    let req = group(IGNORED, &rows);
    let started = std::time::Instant::now();
    queue.keep_ask(&req);
    queue.undo_ask(GROUP);
    store.refuses.set(Some("Not now."));
    queue.keep_ask(&req);
    read(&queue, &store);
    send(&queue, &store);
    let ids: Vec<String> = keys.iter().map(|k| waiting_id(k)).collect();
    let shown: Vec<(&str, &str)> = keys
        .iter()
        .map(String::as_str)
        .zip(ids.iter().map(String::as_str))
        .collect();
    let mut again = group(DecisionState::Confirmed, &shown);
    queue.prepare(&mut again);
    let seen = again.seen_members.as_ref().unwrap();
    assert!(
        seen.iter().all(|m| m.decision.is_empty()),
        "nothing is there"
    );
    let took = started.elapsed();
    assert!(took.as_secs() < 4, "{took:?}");
}

/// The same decision made again within one second is another one, for the server too.
#[test]
fn the_same_decision_again_has_a_moment_of_its_own() {
    let mut moments = Moments::default();
    let a = decide_on("a", DecisionState::Confirmed);
    let b = decide_on("b", DecisionState::Confirmed);
    let mut other = a.clone();
    other.state = DecisionState::TechDebtNow;
    assert_eq!(moments.of(&a, 100), 100);
    assert_eq!(moments.of(&b, 100), 100, "another row");
    assert_eq!(moments.of(&other, 100), 100, "another decision");
    assert_eq!(moments.of(&a, 100), 101);
    assert_eq!(moments.of(&a, 100), 102);
    assert_eq!(moments.of(&a, 101), 103);
    assert_eq!(moments.of(&a, 200), 200, "the time went on");
}

/// Before the store was ever read nobody knows what it holds, and a lost answer changes nothing
/// about that.
#[test]
fn a_store_that_was_never_read_does_not_count_as_read() {
    let queue = DecisionQueue::default();
    queue.keep_ask(&group(IGNORED, &[("a", "")]));
    assert_eq!(queue.availability(), Availability::Unknown);
    assert!(!queue.keep(&decide_on("c", DecisionState::Confirmed), true));
}
