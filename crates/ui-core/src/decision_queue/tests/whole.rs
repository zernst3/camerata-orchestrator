//! What waits as it was sent: group decisions, merges, rows put back, the undo of a decision with
//! another one under it.

use camerata_api_types::decisions::{KeptRow, SeenMember, UnsyncedKind};

use super::*;

pub(super) const GROUP: &str = "area:auth";

/// The table decides the group over what it showed on its rows.
pub(super) fn group(state: DecisionState, rows: &[(&str, &str)]) -> NewDecisionReq {
    let mut req = decide_on(GROUP, state);
    req.key = String::new();
    req.scope = Scope::Node(GROUP.to_string());
    req.seen_decision = None;
    req.seen_members = Some(
        rows.iter()
            .map(|(key, decision)| SeenMember {
                decision: (*decision).to_string(),
                ..SeenMember::undecided(*key, false)
            })
            .collect(),
    );
    req
}

pub(super) fn decide_on(key: &str, state: DecisionState) -> NewDecisionReq {
    let mut req = crate::tree::batch::site_decision_request(
        &SeenMember::undecided(key, false),
        state,
        "same cause",
        "insp-1",
    );
    req.decided_at = NOW.to_string();
    req
}

/// The state on the row that waits; `None` when the row does not wait.
pub(super) fn waits(queue: &DecisionQueue, key: &str) -> Option<Option<DecisionState>> {
    let rows = queue.waiting_rows();
    rows.get(key).map(|d| d.as_ref().map(|d| d.state.clone()))
}

pub(super) fn held(queue: &DecisionQueue) -> Vec<(String, UnsyncedKind)> {
    let wanted = queue.wanted.borrow().clone();
    let waits = queue.unsynced(&wanted).into_iter();
    waits.map(|c| (c.key, c.change)).collect()
}

/// When each change that holds an export was decided, as the export says it.
pub(super) fn held_since(queue: &DecisionQueue) -> Vec<String> {
    let waits = queue.unsynced_here().into_iter();
    waits.map(|c| c.decided_at).collect()
}

/// What the screen says about the ones the server did not take.
pub(super) fn said(queue: &DecisionQueue) -> Vec<String> {
    let lines = queue.not_taken(str::to_string).into_iter();
    lines.map(|line| line.text).collect()
}

/// A group decision, a merge and a row put back without an answer each stay on their rows, hold an
/// export and are stored once, whether or not the server had them already.
#[test]
fn each_way_to_decide_waits_and_is_stored_once() {
    let ignored = DecisionState::Ignored;
    for (req, rows, shown) in [
        (
            group(ignored.clone(), &[("a", ""), ("b", "")]),
            vec!["a", "b"],
            Some(ignored),
        ),
        (
            decide_on("a", DecisionState::MergedInto("b".into())),
            vec!["a"],
            Some(DecisionState::MergedInto("b".into())),
        ),
        (
            decide_on("a", DecisionState::EngineRestored),
            vec!["a"],
            None,
        ),
    ] {
        for arrived in [false, true] {
            let (queue, store) = (DecisionQueue::default(), Store::default());
            read(&queue, &store);
            assert!(!queue.keep(&req, true), "it is no plain decision");
            if arrived {
                store.take(&req).unwrap();
            }
            queue.keep_ask(&req);
            for key in &rows {
                assert_eq!(waits(&queue, key), Some(shown.clone()), "{key} of {rows:?}");
            }
            let keys: Vec<_> = held(&queue).into_iter().map(|(key, _)| key).collect();
            assert_eq!(keys, rows);
            assert!(held_since(&queue).iter().all(|at| at == NOW));
            assert!(!queue.is_empty());

            assert!(rounds(&queue, &store).is_empty());
            for key in &rows {
                assert_eq!(store.holds(key), (Some(req.state.clone()), 1));
                assert_eq!(waits(&queue, key), None);
            }
            assert!(held(&queue).is_empty());
            assert_eq!(store.posted().len(), usize::from(!arrived), "sent once");
        }
    }
}

/// A restart in between: the saved draft has it, and the next session stores it.
#[test]
fn a_restart_goes_on_with_a_waiting_group_decision() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.keep_ask(&group(DecisionState::Ignored, &[("a", ""), ("b", "")]));
    let draft = queue.draft(&Shown::new());
    let text = serde_json::to_string(&draft.asks).unwrap();
    let saved = DraftQueue {
        asks: serde_json::from_str(&text).unwrap(),
        ..draft
    };
    let again = opened_again(&store, &saved);
    assert_eq!(waits(&again, "b"), Some(Some(DecisionState::Ignored)));
    rounds(&again, &store);
    assert_eq!(store.holds("b"), (Some(DecisionState::Ignored), 1));
}

/// A row of the group was decided elsewhere meanwhile: that stands, nothing of the group decision
/// is stored, and the server's words are passed on.
#[test]
fn a_waiting_group_decision_gives_way_with_the_servers_words() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.keep_ask(&group(DecisionState::Ignored, &[("a", ""), ("b", "")]));
    store.record("b", DecisionState::Confirmed, "");
    read(&queue, &store);
    let out = send(&queue, &store);
    assert_eq!(
        out.told,
        ["Your decision Ignored on 2 rows was not stored. This group changed since you opened it."]
    );
    assert!(out.asks_over && queue.is_empty() && held(&queue).is_empty());
    assert_eq!(store.holds("a"), (None, 0));
    assert_eq!(store.holds("b"), (Some(DecisionState::Confirmed), 1));
}

/// Taken back elsewhere after it was stored and before anybody here knew that.
#[test]
fn one_that_was_stored_and_taken_back_elsewhere_is_not_stored_again() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    let req = group(DecisionState::Ignored, &[("a", "")]);
    let id = store.take(&req).unwrap().id;
    queue.keep_ask(&req);
    done(store.revoke(&id, false)).unwrap();
    let seen = read(&queue, &store);
    assert_eq!(seen.asks_taken_back.len(), 1);
    assert!(rounds(&queue, &store).is_empty());
    assert_eq!(store.holds("a"), (None, 1));
}

/// Undo on a waiting group decision: the rows show what they showed before, and the store ends
/// without it whether or not it had arrived.
#[test]
fn undo_takes_a_waiting_group_decision_back() {
    for arrived in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        // It came with an earlier decision on another group, so this one goes over it.
        let mut older = group(DecisionState::Confirmed, &[("a", "")]);
        older.scope = Scope::Node("rule:SEC-1".into());
        older.decided_at = "2026-12-20T09:00:00Z".into();
        store.take(&older).unwrap();
        let before = latest_on_row(&store.records.borrow(), "a")
            .unwrap()
            .id
            .clone();
        read(&queue, &store);
        let req = group(DecisionState::Ignored, &[("a", &before), ("b", "")]);
        if arrived {
            store.take(&req).unwrap();
        }
        queue.keep_ask(&req);
        assert_eq!(waits(&queue, "a"), Some(Some(DecisionState::Ignored)));
        assert_eq!(
            queue.undo_ask(GROUP).as_deref(),
            Some(&["a".to_string(), "b".into()][..])
        );
        assert_eq!(waits(&queue, "a"), Some(Some(DecisionState::Confirmed)));
        assert_eq!(waits(&queue, "b"), Some(None));
        assert_eq!(held(&queue)[0].1, UnsyncedKind::Undo);
        assert_eq!(
            held_since(&queue)[0],
            "",
            "the decision's moment is not the undo's"
        );
        rounds(&queue, &store);
        assert_eq!(store.holds("a").0, Some(DecisionState::Confirmed));
        assert_eq!(store.holds("b").0, None);
        assert!(queue.waiting_rows().is_empty());
        assert_eq!(queue.undo_ask(GROUP), None);
    }
}

/// The undo of a decision with an earlier one under it waits too: the row shows the earlier one.
#[test]
fn an_undo_down_to_an_earlier_decision_waits() {
    for arrived in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        store.record("a", DecisionState::Confirmed, "");
        let second = store.record("a", DecisionState::Ignored, "accepted");
        read(&queue, &store);
        assert_eq!(
            queue.keep_undo(&second, false, NOW),
            None,
            "not a plain one"
        );
        if arrived {
            done(store.revoke(&second, false)).unwrap();
        }
        assert_eq!(queue.keep_undo_ask(&second, false), ["a"]);
        assert_eq!(waits(&queue, "a"), Some(Some(DecisionState::Confirmed)));
        assert_eq!(held(&queue), [("a".to_string(), UnsyncedKind::Undo)]);
        rounds(&queue, &store);
        assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 2));
        assert!(queue.waiting_rows().is_empty());
    }
    // An undo of a record nobody read yet holds an export as well.
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    assert!(queue.keep_undo_ask("dec-7", false).is_empty());
    assert_eq!(held(&queue).len(), 1);
    rounds(&queue, &store);
    assert!(held(&queue).is_empty());
}

/// The whole row back to Unresolved, with an earlier decision on it.
#[test]
fn a_whole_row_taken_back_waits() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    store.record("a", DecisionState::Confirmed, "");
    let second = store.record("a", DecisionState::Ignored, "accepted");
    read(&queue, &store);
    assert_eq!(queue.keep_undo(&second, true, NOW).as_deref(), Some("a"));
    assert_eq!(waits(&queue, "a"), Some(None));
    rounds(&queue, &store);
    assert_eq!(store.holds("a"), (None, 2));
}

/// The server fails at one, or refuses one: the next goes on, and the words are said on the rows.
#[test]
fn one_that_cannot_be_stored_says_why_and_keeps_nothing_back() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.fails_at.set(Some("a"));
    queue.keep_ask(&decide_on("a", DecisionState::MergedInto("b".into())));
    queue.keep_ask(&decide_on("c", DecisionState::MergedInto("b".into())));
    read(&queue, &store);
    let out = send(&queue, &store);
    assert!(out.failed);
    assert!(said(&queue)[0].contains("could not be written to disk"));
    assert_eq!(queue.refused()["a"], FAILED);
    assert!(store.holds("c").0.is_some());
    assert!(!queue.is_empty());
    store.fails_at.set(None);
    rounds(&queue, &store);
    assert!(store.holds("a").0.is_some());

    // Refused: it stays and holds an export, and is not sent again by itself.
    store.refuses.set(Some("The project is locked."));
    queue.keep_ask(&group(DecisionState::Ignored, &[("d", "")]));
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(
        said(&queue),
        [
            "Your decision Ignored on d was not stored: The project is locked. It stays in your \
             saved review and an export waits for it. Take it back here to decide the row again."
        ]
    );
    assert!(queue.is_empty(), "nothing goes on by itself");
    assert_eq!(held(&queue).len(), 1);
    // Decided again it takes the place of the refused one.
    let again = group(DecisionState::Confirmed, &[("d", "")]);
    assert_eq!(queue.in_the_way(&again), None);
    queue.undo_ask(GROUP);
    assert!(held(&queue).is_empty());
}

/// Nothing goes over a decision that waits, and a group decision leaves out a row whose own
/// decision waits.
#[test]
fn nothing_is_decided_over_what_waits() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.keep_ask(&group(DecisionState::Ignored, &[("a", ""), ("b", "")]));
    let blocks = |req: &NewDecisionReq| queue.in_the_way(req) == Some(STILL_WAITS);
    assert!(blocks(&decide_on("a", DecisionState::Confirmed)));
    assert!(blocks(&group(DecisionState::Confirmed, &[("a", "")])));
    assert!(!blocks(&decide_on("c", DecisionState::Confirmed)));
    assert!(queue.part_of_an_ask("a").is_some() && queue.part_of_an_ask("c").is_none());

    let own = decide_on("c", DecisionState::Confirmed);
    assert!(queue.keep(&own, true));
    assert!(blocks(&decide_on(
        "c",
        DecisionState::MergedInto("d".into())
    )));
    let mut other = group(
        DecisionState::Ignored,
        &[("c", &waiting_id("c")), ("d", "")],
    );
    other.scope = Scope::Node("area:db".into());
    queue.prepare(&mut other);
    assert_eq!(other.except, ["c"]);
    assert!(!blocks(&other));
}

/// The screen can still show the id a decision had while it waited.
#[test]
fn what_waited_is_named_by_its_record_once_it_is_stored() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    queue.keep_ask(&group(DecisionState::Ignored, &[("a", "")]));
    rounds(&queue, &store);
    assert_eq!(queue.stored_on(GROUP).as_deref(), Some("dec-1"));
    read(&queue, &store);
    assert_eq!(queue.stored_on("a").as_deref(), Some("dec-2"));
    let mut next = decide_on("a", DecisionState::Confirmed);
    next.seen_decision = Some(waiting_id("a"));
    queue.prepare(&mut next);
    assert_eq!(next.seen_decision.as_deref(), Some("dec-2"));
    // Decided elsewhere since: it is not taken for the reviewer's own.
    store.record("a", DecisionState::FalsePositive, "called by reflection");
    read(&queue, &store);
    assert_eq!(queue.stored_on("a"), None);
}

/// A group decision applied to the rows with a decision of their own waits with what was offered.
#[test]
fn an_apply_to_kept_rows_waits() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let own = store.record("a", DecisionState::Confirmed, "");
    let node = store
        .take(&group(DecisionState::Ignored, &[("b", "")]))
        .unwrap()
        .id;
    read(&queue, &store);
    let req = ApplyKeptReq {
        fix: None,
        seen: Some(vec![KeptRow {
            key: "a".into(),
            decision: own,
            severity: String::new(),
        }]),
        decided_at: NOW.to_string(),
    };
    assert_eq!(queue.keep_apply(&node, &req), ["a"]);
    assert_eq!(waits(&queue, "a"), Some(Some(DecisionState::Ignored)));
    assert_eq!(held_since(&queue), [NOW]);
    rounds(&queue, &store);
    assert_eq!(*store.applied.borrow(), [(node, req)]);
    assert!(queue.waiting_rows().is_empty());
}

/// The table stored a group decision and the store was not read since. The undo that then gets no
/// answer finds its rows, and an undo that was stored is known too.
#[test]
fn a_decision_the_table_stored_itself_is_known_before_the_next_read() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    let req = group(DecisionState::Ignored, &[("a", ""), ("b", "")]);
    let id = store.take(&req).unwrap().id;
    let node = store.records.borrow().iter().find(|d| d.id == id).cloned();
    queue.note_stored(&node.unwrap());
    assert!(queue.record_on("a").is_some());

    let mut rows = queue.keep_undo_ask(&id, false);
    rows.sort();
    assert_eq!(rows, ["a", "b"]);
    assert_eq!(waits(&queue, "a"), Some(None), "undecided at once");

    queue.note_taken_back(&[id], "2026-12-22T12:00:00Z");
    assert_eq!(queue.record_on("a"), None);
}

/// A group confirmed with no reason waits like any other, over a restart too, and is stored once.
#[test]
fn a_group_confirmed_without_a_reason_waits_and_is_stored_once() {
    let mut req = group(DecisionState::Confirmed, &[("a", ""), ("b", "")]);
    req.reason = String::new();
    for arrived in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        if arrived {
            store.take(&req).unwrap();
        }
        queue.keep_ask(&req);
        let again = opened_again(&store, &queue.draft(&Shown::new()));
        let waiting = (!arrived).then_some(Some(DecisionState::Confirmed));
        assert_eq!(waits(&again, "b"), waiting, "one that arrived is known");
        rounds(&again, &store);
        assert_eq!(store.holds("b"), (Some(DecisionState::Confirmed), 1));
        assert_eq!(store.posted().len(), usize::from(!arrived), "sent once");
    }
}
