//! Decisions the one table sent itself and got no answer to.

use super::*;

/// The request the table sends for the row `key`, which it shows with the decision `seen`.
fn request(key: &str, state: DecisionState, reason: &str, seen: &str) -> NewDecisionReq {
    let mut req = crate::tree::batch::site_decision_request(
        &camerata_api_types::decisions::SeenMember::undecided(key, false),
        state,
        reason,
        "insp-1",
    );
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
    assert_eq!(super::whole::held_since(&queue), [confirm("a").decided_at]);

    store.gone.set(false);
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert!(queue.is_empty());
    assert_eq!(shown(&queue), None, "the store has it: the row shows that");
    assert_eq!(queue.stored_on("a").as_deref(), Some("dec-1"));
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
    assert_eq!(queue.stored_on("a").as_deref(), Some("dec-1"), "its own");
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
    // A screen that still shows the waiting one must not be taken to mean the other window's.
    assert_eq!(queue.stored_on("a"), None);
    read(&queue, &store);
    assert_eq!(queue.stored_on("a"), None);
}

/// The queue stored it, and another window decided the row after that.
#[test]
fn a_record_that_was_replaced_elsewhere_is_not_answered_as_the_queues_own() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.gone.set(true);
    assert!(queue.keep(&confirm("a"), true));
    store.gone.set(false);
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(queue.stored_on("a").as_deref(), Some("dec-1"));
    store.record("a", DecisionState::Ignored, "accepted");
    read(&queue, &store);
    assert_eq!(queue.stored_on("a"), None);
}

/// The server came back and refused the decision that waited. It is not sent again by itself, the
/// row has the reason, and the same decision pressed again is sent again.
#[test]
fn one_the_server_refuses_says_why_and_is_sent_again_only_when_asked() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    assert!(queue.keep(&confirm("a"), true));
    assert!(queue.refused().is_empty());
    store.refuses.set(Some("The project is locked."));
    read(&queue, &store);
    send(&queue, &store);
    // The page reads the store again after a refusal. That sent it again, and so on for ever.
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(store.posted(), ["a"], "once");
    assert_eq!(queue.refused()["a"], "The project is locked.");
    assert_eq!(shown(&queue), Some(CONFIRMED), "it still waits");
    assert_eq!(queue.unsynced(&queue.wanted.borrow().clone()).len(), 1);

    store.refuses.set(None);
    let again = request("a", DecisionState::Confirmed, "", &waiting_id("a"));
    assert!(queue.keep(&again, false));
    assert!(queue.refused().is_empty());
    send(&queue, &store);
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
    assert!(queue.is_empty() && queue.waiting_rows().is_empty());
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
    assert_eq!(queue.stored_on("a"), None, "{first} is not the queue's own");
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
            done(store.revoke(&id, false)).unwrap();
        }
        assert_eq!(queue.keep_undo(&id, false, NOW), Some("a".to_string()));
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
    assert_eq!(queue.keep_undo(&second, false, NOW), None);
    assert_eq!(queue.keep_undo("a record nobody knows", false, NOW), None);
    let merge = DecisionState::MergedInto("b".into());
    assert!(!queue.keep(&request("a", merge, "same", ""), true));
    let mut answers = confirm("a");
    answers.needed_me = Some(true);
    assert!(!queue.keep(&answers, true));
    assert!(queue.is_empty());
}

/// Refused because there was no finished inspection yet: the next read asks again by itself.
#[test]
fn one_refused_for_want_of_an_inspection_is_sent_again_after_a_read() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    store.no_rows.set(true);
    assert!(queue.keep(&confirm("a"), true));
    read(&queue, &store);
    send(&queue, &store);
    send(&queue, &store);
    assert_eq!(store.posted().len(), 1);
    assert_eq!(queue.refused()["a"], "no inspection yet");
    store.no_rows.set(false);
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 1));
}

/// How severe the screen showed the row waits with the decision and is sent with it, also after the
/// app was closed: the server compares it when the decision arrives at last.
#[test]
fn one_that_waited_still_says_how_severe_the_row_was_shown() {
    let member = camerata_api_types::decisions::SeenMember {
        severity: "medium".into(),
        ..camerata_api_types::decisions::SeenMember::undecided("a", false)
    };
    let mut req =
        crate::tree::batch::site_decision_request(&member, DecisionState::Confirmed, "", "insp-1");
    req.decided_at = NOW.to_string();
    let mut bridge = crate::decisions::DecisionBridge::from_decisions(&[]);
    let confirmed = crate::triage::Disposition {
        state: CONFIRMED,
        ..Default::default()
    };
    bridge.decision_unanswered(&req, &confirmed);
    let pending = HashMap::from([("a".to_string(), confirmed)]);
    let saved = serde_json::to_string(&bridge.draft_queue(&pending).stamps).expect("a draft");
    let read: HashMap<String, crate::decisions::Stamp> = serde_json::from_str(&saved).expect("it");
    let mut next = crate::decisions::DecisionBridge::from_decisions(&[]);
    next.restore_stamps(&read, &pending);
    let ops = next.next_ops(&pending);
    let [crate::decisions::BridgeOp::Post { request, .. }] = ops.as_slice() else {
        panic!("one decision goes out: {ops:?}")
    };
    assert_eq!(request.seen_severity.as_deref(), Some("medium"));
}

/// The group's Confirmed does not count for the row any more, and the reviewer confirms the row while
/// the server is away. The stored one looks the same, but it is not this decision: it arrives once
/// and names the earlier record. Before that press nothing is sent, whether the queue read the row
/// as decided or as open.
#[test]
fn the_same_decision_over_one_that_stopped_counting_arrives() {
    for read_before_it_stopped in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        let of_group = store.record_at("a", DecisionState::Confirmed, "", ELSEWHERE);
        if read_before_it_stopped {
            let shown = read(&queue, &store).shown;
            assert_eq!(shown["a"].state, CONFIRMED);
        }
        *store.stopped.borrow_mut() = Some(of_group.clone());
        if !read_before_it_stopped {
            assert!(!read(&queue, &store).shown.contains_key("a"), "it is open");
            send(&queue, &store);
            assert!(store.posted().is_empty() && queue.is_empty());
        }

        store.gone.set(true);
        assert!(queue.keep(&request("a", DecisionState::Confirmed, "", &of_group), true));
        assert_eq!(shown(&queue), Some(CONFIRMED));
        store.gone.set(false);
        read(&queue, &store);
        send(&queue, &store);
        assert_eq!(store.posted(), ["a"]);
        assert_eq!(store.posts.borrow()[0].seen_decision, Some(of_group));
        assert_eq!(store.holds("a"), (Some(DecisionState::Confirmed), 2));
        read(&queue, &store);
        send(&queue, &store);
        assert_eq!(store.posted().len(), 1, "once");
        assert!(queue.is_empty());
    }
}

/// A row that stops counting while the queue shows it as decided is open at the next read. The
/// queue neither sends the old decision again nor takes it back.
#[test]
fn a_decision_that_stops_counting_is_not_sent_again_by_itself() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    let of_group = store.record_at("a", DecisionState::Ignored, "accepted", ELSEWHERE);
    read(&queue, &store);
    *store.stopped.borrow_mut() = Some(of_group);
    assert!(!read(&queue, &store).shown.contains_key("a"));
    send(&queue, &store);
    assert!(store.posted().is_empty() && queue.is_empty());
    assert_eq!(store.holds("a"), (Some(DecisionState::Ignored), 1));
}

/// `state` on the row `a`, whose screen shows it as severe as `severity` says.
fn shown_as(severity: &str, state: DecisionState) -> NewDecisionReq {
    let mut req = request("a", state, "", &waiting_id("a"));
    req.seen_severity = Some(severity.to_string());
    req
}

/// The severity the last decision was sent with.
fn sent_with(store: &Store) -> Option<String> {
    store.posts.borrow().last()?.seen_severity.clone()
}

/// The reviewer changed the decision while it waited, or took the change back. What is sent says how
/// severe the row was shown when that decision was made, also after the app was closed.
#[test]
fn one_changed_while_it_waited_says_how_severe_the_row_was_shown() {
    for (undone, closed, says) in [
        (false, false, "high"),
        (false, true, "high"),
        (true, false, "medium"),
        (true, true, "medium"),
    ] {
        let (mut queue, store) = (DecisionQueue::default(), Store::default());
        read(&queue, &store);
        store.gone.set(true);
        assert!(queue.keep(&shown_as("medium", DecisionState::Confirmed), true));
        assert!(queue.keep(&shown_as("high", DecisionState::TechDebtNow), false));
        if undone {
            queue.undo_waiting("a", NOW);
        }
        if closed {
            let on_screen = queue.wanted.borrow().clone();
            queue = super::opened_again(&store, &queue.draft(&on_screen));
        }
        store.gone.set(false);
        read(&queue, &store);
        send(&queue, &store);
        let case = format!("undone: {undone}, closed: {closed}");
        assert_eq!(sent_with(&store).as_deref(), Some(says), "{case}");
    }
}

/// Refused because the row is more severe by now, and pressed again on the row as it is.
#[test]
fn one_pressed_again_after_a_refusal_says_how_severe_the_row_is_shown_now() {
    let (queue, store) = (DecisionQueue::default(), Store::default());
    read(&queue, &store);
    assert!(queue.keep(&shown_as("medium", DecisionState::Confirmed), true));
    store.refuses.set(Some("a is critical now and was medium"));
    read(&queue, &store);
    send(&queue, &store);
    assert_eq!(sent_with(&store).as_deref(), Some("medium"));
    store.refuses.set(None);
    assert!(queue.keep(&shown_as("critical", DecisionState::Confirmed), false));
    send(&queue, &store);
    assert_eq!(sent_with(&store).as_deref(), Some("critical"));
    assert!(queue.is_empty());
}

/// The decision on a row whose group decision stopped counting was stored and its answer was lost.
/// Undo takes back that decision only, also after the app was closed: the group's record is there as
/// it was. Move to Unresolved takes back everything on the row.
#[test]
fn an_undo_after_a_lost_answer_leaves_the_decision_that_stopped_counting() {
    for (closed, whole_row, left) in [
        (false, false, Some(DecisionState::Confirmed)),
        (true, false, Some(DecisionState::Confirmed)),
        (false, true, None),
    ] {
        let (mut queue, store) = (DecisionQueue::default(), Store::default());
        let of_group = store.record_at("a", DecisionState::Confirmed, "", ELSEWHERE);
        *store.stopped.borrow_mut() = Some(of_group.clone());
        read(&queue, &store);
        let req = request("a", DecisionState::TechDebtNow, "", &of_group);
        store.take(&req).expect("stored");
        assert!(queue.keep(&req, true));
        match whole_row {
            true => queue.unresolve_waiting("a", NOW),
            false => queue.undo_waiting("a", NOW),
        }
        if closed {
            let on_screen = queue.wanted.borrow().clone();
            queue = super::opened_again(&store, &queue.draft(&on_screen));
        }
        for _ in 0..2 {
            read(&queue, &store);
            let out = send(&queue, &store);
            assert!(out.changed.is_empty(), "nobody else decided it: {out:?}");
        }
        let case = format!("closed: {closed}, whole row: {whole_row}");
        assert_eq!(store.holds("a"), (left, 2), "{case}");
        assert!(queue.is_empty() && store.posted().is_empty(), "{case}");
        assert!(!read(&queue, &store).shown.contains_key("a"), "it is open");
    }
}

/// The app closed and opened again: a new queue over the draft that was saved.
fn close_and_open(queue: &DecisionQueue, store: &Store) -> DecisionQueue {
    let on_screen = queue.wanted.borrow().clone();
    super::opened_again(store, &queue.draft(&on_screen))
}

/// A decision was moved to Unresolved and that waits. The next decision and its Undo bring back what
/// the row showed, and the decision that was taken back never comes back.
#[test]
fn an_undo_after_move_to_unresolved_brings_back_no_decision_that_was_taken_back() {
    for answer_lost in [false, true] {
        for hands_over in [false, true] {
            let case = format!("answer lost: {answer_lost}, screen hands over: {hands_over}");
            let (queue, store) = (DecisionQueue::default(), Store::default());
            let first = store.record("a", DecisionState::FalsePositive, "fine");
            read(&queue, &store);
            // What the app does after every press.
            let screen_after = || {
                if hands_over {
                    let on_screen = queue.wanted.borrow().clone();
                    queue.want(&on_screen, NOW);
                }
            };
            let req = request("a", DecisionState::TechDebtNow, "", &first);
            if answer_lost {
                store.take(&req).expect("stored");
            }
            assert!(queue.keep(&req, answer_lost));
            screen_after();
            queue.unresolve_waiting("a", NOW);
            screen_after();
            assert!(queue.keep(&request("a", DecisionState::Confirmed, "", &first), false));
            screen_after();
            queue.undo_waiting("a", NOW);
            screen_after();
            assert!(queue.shows("a").is_none(), "{case}: the row shows none");

            let gave_way = super::rounds(&queue, &store);
            assert!(gave_way.is_empty(), "{case}: nobody else touched it");
            assert_eq!(store.holds("a").0, None, "{case}");
            assert!(read(&queue, &store).shown.is_empty(), "{case}");
        }
    }
}

/// Move to Unresolved waits on a row that the reviewer decided twice. Both decisions go, and nobody
/// is told that another window took them back. When another window did decide after them, that
/// stands and is told.
#[test]
fn a_row_decided_twice_goes_back_to_unresolved_without_a_word_of_another_window() {
    for elsewhere in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        store.record("a", DecisionState::FalsePositive, "fine");
        let last = store.record("a", DecisionState::Confirmed, "");
        read(&queue, &store);
        assert!(queue.keep_undo(&last, true, NOW).is_some());
        read(&queue, &store);
        if elsewhere {
            store.record("a", DecisionState::TechDebtNow, "");
        }
        let changed = send(&queue, &store).changed;
        match elsewhere {
            true => assert_eq!(changed, ["a"], "it is told"),
            false => assert!(changed.is_empty(), "nobody else touched it: {changed:?}"),
        }
        let left = elsewhere.then_some(DecisionState::TechDebtNow);
        assert_eq!(store.holds("a").0, left);
    }
}

/// An Undo that leaves the group's record waits, the row is decided again and that is undone too,
/// also when the app was closed in between: the group's record is still left.
#[test]
fn a_second_undo_leaves_the_same_record_as_the_first() {
    for closed in [false, true] {
        let (mut queue, store) = (DecisionQueue::default(), Store::default());
        let of_group = store.record_at("a", DecisionState::Confirmed, "", ELSEWHERE);
        *store.stopped.borrow_mut() = Some(of_group.clone());
        read(&queue, &store);
        let req = request("a", DecisionState::TechDebtNow, "", &of_group);
        store.take(&req).expect("stored");
        assert!(queue.keep(&req, true));
        queue.undo_waiting("a", NOW);
        if closed {
            queue = close_and_open(&queue, &store);
        }
        assert!(queue.keep(&request("a", DecisionState::Confirmed, "", "dec-2"), false));
        queue.undo_waiting("a", NOW);
        super::rounds(&queue, &store);
        let left = (Some(DecisionState::Confirmed), 2);
        assert_eq!(store.holds("a"), left, "closed: {closed}");
        assert!(read(&queue, &store).shown.is_empty(), "it is open");
    }
}

/// Numbers for a random test, the same ones each time, so that a failure comes again.
fn numbers() -> impl FnMut(u64) -> u64 {
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    move |of| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 32) % of
    }
}

/// One row, undecided, decided or with a decision that stopped counting, and then presses, Undo,
/// Move to Unresolved, closing the app, lost answers and reads in any order: at the end the store
/// says what the screen showed last.
#[test]
fn whatever_is_pressed_the_row_ends_as_it_was_shown() {
    let mut pick = numbers();
    let states = [
        (DecisionState::Confirmed, TriageState::Confirmed),
        (DecisionState::TechDebtNow, TriageState::TechDebt),
        (DecisionState::FalsePositive, TriageState::FalsePositive),
    ];
    for run in 0..RANDOM_RUNS {
        let store = Store::default();
        let mut steps = vec![["undecided", "decided", "stopped"][pick(3) as usize].to_string()];
        if steps[0] != "undecided" {
            let id = store.record("a", DecisionState::FalsePositive, "");
            *store.stopped.borrow_mut() = (steps[0] == "stopped").then_some(id);
        }
        // Move to Unresolved takes back the whole row.
        let mut whole_row = false;
        let mut queue = DecisionQueue::default();
        read(&queue, &store);
        let hands_over = pick(2) == 0;
        for _ in 0..2 + pick(7) {
            let waits = queue.waits_alone("a");
            match pick(6) {
                0 | 1 => {
                    let state = &states[pick(3) as usize].0;
                    let seen = latest_on_row(&store.records.borrow(), "a")
                        .map(|d| d.id.clone())
                        .unwrap_or_default();
                    let mut req = request("a", state.clone(), "", &seen);
                    req.decided_at = format!("2026-07-02T10:00:{:02}Z", steps.len());
                    let lost = !waits && pick(2) == 0;
                    if lost {
                        store.take(&req).expect("stored");
                    }
                    steps.push(format!("{state:?}, answer lost: {lost}"));
                    assert!(queue.keep(&req, lost), "{steps:?}");
                }
                // The screen has one Undo for each decision, until it is used or the app is closed.
                2 if waits && queue.before.borrow().contains_key("a") => {
                    steps.push("Undo".into());
                    queue.undo_waiting("a", NOW);
                }
                3 if waits => {
                    steps.push("Move to Unresolved".into());
                    queue.unresolve_waiting("a", NOW);
                    whole_row = true;
                }
                4 => {
                    steps.push("closed and opened".into());
                    queue = close_and_open(&queue, &store);
                }
                5 => {
                    steps.push("one round, the answer is lost".into());
                    store.lose_the_next_answer();
                    super::round(&queue, &store);
                    store.next.set(Fate::Answered);
                }
                _ => {}
            }
            if hands_over {
                let on_screen = queue.wanted.borrow().clone();
                queue.want(&on_screen, NOW);
            }
        }
        let shows = queue.wanted.borrow().get("a").map(|d| d.state);
        let gave_way = super::rounds(&queue, &store);
        let counts = match store.stopped_on_a() {
            Some(_) => None,
            None => store.holds("a").0,
        };
        let ends = counts.map(|held| states.iter().find(|s| s.0 == held).expect("one of them").1);
        let case = format!("run {run}, screen hands over: {hands_over}: {steps:?}");
        assert_eq!(ends, shows, "{case}");
        assert!(gave_way.is_empty(), "nobody else touched it: {case}");
        if steps[0] == "stopped" && shows.is_none() && !whole_row {
            assert!(store.stopped_on_a().is_some(), "the group's record: {case}");
        }
    }
}

const RANDOM_RUNS: usize = 20_000;

/// The server answers and fails at every write. Another window decides the row, and the reviewer,
/// who still sees their own waiting decision, changes it, undoes it or moves it to Unresolved. The
/// other decision stands and is told, also when the app was closed in between.
#[test]
fn a_change_of_a_waiting_decision_leaves_one_made_elsewhere_meanwhile() {
    for closed in [false, true] {
        for change in ["another", "undo", "unresolved"] {
            let case = format!("{change}, closed: {closed}");
            let (mut queue, store) = (DecisionQueue::default(), Store::default());
            let first = store.record("a", DecisionState::Confirmed, "");
            read(&queue, &store);
            store.fails_at.set(Some("a"));
            let req = request("a", DecisionState::TechDebtNow, "", &first);
            assert!(queue.keep(&req, true));
            store.record("a", DecisionState::FalsePositive, "theirs");
            super::round(&queue, &store);
            if closed {
                queue = close_and_open(&queue, &store);
            }
            match change {
                "another" => {
                    let req = request("a", DecisionState::Confirmed, "mine", &first);
                    assert!(queue.keep(&req, false));
                }
                "undo" => queue.undo_waiting("a", NOW),
                _ => queue.unresolve_waiting("a", NOW),
            }
            store.fails_at.set(None);
            assert_eq!(super::rounds(&queue, &store), ["a"], "{case}: it is told");
            let theirs = (Some(DecisionState::FalsePositive), 2);
            assert_eq!(store.holds("a"), theirs, "{case}");
        }
    }
}

/// The undo of a stored decision gets no answer and never arrived. Another window decides the row
/// before the store is read again: that decision stands and is told.
#[test]
fn an_undo_without_an_answer_leaves_a_decision_made_elsewhere_meanwhile() {
    for whole_row in [false, true] {
        let (queue, store) = (DecisionQueue::default(), Store::default());
        let mine = store.record("a", DecisionState::Confirmed, "");
        read(&queue, &store);
        assert!(queue.keep_undo(&mine, whole_row, NOW).is_some());
        store.record("a", DecisionState::FalsePositive, "theirs");
        assert_eq!(super::rounds(&queue, &store), ["a"], "it is told");
        assert_eq!(store.holds("a").0, Some(DecisionState::FalsePositive));
    }
}

/// The same row with another window that decides it at any moment, and a server that also fails at
/// writes: a decision made elsewhere goes only when the screen has shown it.
#[test]
fn whatever_is_pressed_a_decision_made_elsewhere_goes_only_after_it_was_shown() {
    let mut pick = numbers();
    let states = [
        DecisionState::Confirmed,
        DecisionState::TechDebtNow,
        DecisionState::FalsePositive,
    ];
    let mut theirs_met = 0;
    for run in 0..RANDOM_RUNS {
        let store = Store::default();
        let mut steps = vec![["undecided", "decided"][pick(2) as usize].to_string()];
        if steps[0] == "decided" {
            store.record_at("a", DecisionState::FalsePositive, "", NOW);
        }
        let mut queue = DecisionQueue::default();
        read(&queue, &store);
        let hands_over = pick(2) == 0;
        let (mut shown, mut told) = (std::collections::HashSet::new(), false);
        for _ in 0..3 + pick(7) {
            let waits = queue.waits_alone("a");
            let on_row = queue.bridge.borrow().last_live("a");
            if !waits {
                shown.insert(on_row.clone());
            }
            let decided = queue.shows("a").is_some();
            match pick(8) {
                0 | 1 => {
                    let state = states[pick(3) as usize].clone();
                    let mut req = request("a", state.clone(), "", &on_row);
                    req.decided_at = format!("2026-07-02T10:00:{:02}Z", steps.len());
                    let arrives = !waits && pick(2) == 0;
                    if arrives {
                        let _ = store.take(&req);
                    }
                    steps.push(format!("{state:?}, no answer, arrives: {arrives}"));
                    assert!(queue.keep(&req, !waits), "{steps:?}");
                }
                2 if waits && queue.before.borrow().contains_key("a") => {
                    steps.push("Undo".into());
                    queue.undo_waiting("a", NOW);
                }
                3 if waits => {
                    steps.push("Move to Unresolved".into());
                    queue.unresolve_waiting("a", NOW);
                }
                3 if decided => {
                    steps.push("Move to Unresolved, no answer, never arrives".into());
                    assert!(queue.keep_undo(&on_row, true, NOW).is_some(), "{steps:?}");
                }
                4 => {
                    steps.push("closed and opened".into());
                    queue = close_and_open(&queue, &store);
                }
                5 => {
                    steps.push("one round, the write fails".into());
                    store.fails_at.set(Some("a"));
                    told |= !super::round(&queue, &store).is_empty();
                    store.fails_at.set(None);
                }
                6 => {
                    steps.push("one round".into());
                    told |= !super::round(&queue, &store).is_empty();
                }
                7 => {
                    let state = states[pick(3) as usize].clone();
                    steps.push(format!("{state:?} elsewhere"));
                    store.record("a", state, "theirs");
                }
                _ => {}
            }
            if hands_over {
                let on_screen = queue.wanted.borrow().clone();
                queue.want(&on_screen, NOW);
            }
        }
        told |= !super::rounds(&queue, &store).is_empty();
        let records = store.records.borrow();
        let is_theirs = |d: &&Decision| d.reason == "theirs";
        let case = format!("run {run}, screen hands over: {hands_over}: {steps:?}");
        theirs_met += usize::from(records.iter().any(|d| is_theirs(&d)));
        assert!(!told || records.iter().any(|d| is_theirs(&d)), "{case}");
        for (at, d) in records.iter().enumerate().filter(|(_, d)| is_theirs(d)) {
            let next = records.get(at + 1);
            if next.is_some_and(|d| is_theirs(&d)) {
                continue; // That window replaced its own.
            }
            let gone = !d.is_active() || next.is_some();
            assert!(
                !gone || shown.contains(&d.id),
                "{} went unseen: {case}",
                d.id
            );
        }
    }
    assert!(theirs_met > RANDOM_RUNS / 4, "{theirs_met}");
}
