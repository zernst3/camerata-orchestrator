//! Tests for the schedule history model (#493). Made-up data only; every time is passed in.

use std::collections::BTreeSet;

use chrono::{TimeZone, Utc};

use super::*;

fn at(day: u32, hour: u32) -> HistoryTime {
    HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, day, hour, 0, 0).unwrap())
}

fn month(text: &str) -> Slot {
    Slot::Month(MonthSlot::parse(text).unwrap())
}

fn run(id: &str) -> RunId {
    RunId::new(id).unwrap()
}

fn line(slot: &Slot, event: Event, day: u32, run_id: Option<&str>, reason: &str) -> HistoryLine {
    HistoryLine {
        slot: slot.clone(),
        trigger: Trigger::Monthly,
        at: at(day, 9),
        run_id: run_id.map(run),
        event,
        reason: reason.to_string(),
    }
}

fn outcome(o: Outcome) -> Event {
    Event::Outcome(o)
}

/// Every event, the claim first.
fn every_event() -> Vec<Event> {
    std::iter::once(Event::Claimed)
        .chain(Outcome::ALL.into_iter().map(Event::Outcome))
        .collect()
}

/// Every state a slot can be in.
fn every_state() -> Vec<SlotState> {
    [SlotState::Unclaimed, SlotState::Claimed]
        .into_iter()
        .chain(Outcome::ALL.into_iter().map(SlotState::Outcome))
        .collect()
}

/// The events that may follow `state`.
fn successors(state: SlotState) -> Vec<Event> {
    every_event()
        .into_iter()
        .filter(|e| transition(state, *e).is_ok())
        .collect()
}

// ── The transition table ─────────────────────────────────────────────────────────────────────

/// The whole table, written out: every (state, event) pair is either listed here and allowed, or
/// refused. A change to the table changes this test on purpose.
#[test]
fn the_transition_table_is_exactly_the_documented_one() {
    use Outcome::*;
    let allowed: Vec<(SlotState, Vec<Event>)> = vec![
        (SlotState::Unclaimed, vec![Event::Claimed, outcome(Missed)]),
        (
            SlotState::Claimed,
            vec![
                outcome(Running),
                outcome(NothingChanged),
                outcome(NotRun),
                outcome(Failed),
                outcome(Interrupted),
            ],
        ),
        (
            SlotState::Outcome(Running),
            vec![
                outcome(WaitingForReview),
                outcome(NothingChanged),
                outcome(Paused),
                outcome(Failed),
                outcome(StoppedAtSpendLimit),
                outcome(Stalled),
                outcome(Interrupted),
            ],
        ),
        (
            SlotState::Outcome(WaitingForReview),
            vec![outcome(SignedOff), outcome(Dismissed)],
        ),
        // Signed off may be signed off again: a row changed after the sign-off is signed off
        // anew (#501).
        (
            SlotState::Outcome(SignedOff),
            vec![outcome(SignedOff), outcome(Released)],
        ),
        (
            SlotState::Outcome(Paused),
            vec![outcome(Running), outcome(Skipped)],
        ),
        (
            SlotState::Outcome(Failed),
            vec![outcome(Running), outcome(Skipped)],
        ),
        (
            SlotState::Outcome(StoppedAtSpendLimit),
            vec![outcome(Running), outcome(Skipped)],
        ),
        (
            SlotState::Outcome(Stalled),
            vec![outcome(Running), outcome(Skipped)],
        ),
        (
            SlotState::Outcome(Interrupted),
            vec![outcome(Running), outcome(Skipped)],
        ),
        // Not run keeps the slot open: the flow's Not run rows offer Run again and Skip this
        // slot (#496, #502).
        (
            SlotState::Outcome(NotRun),
            vec![outcome(Running), outcome(Skipped)],
        ),
        // Missed keeps the slot open: the flow's Missed item offers Dismiss, with a reason that
        // goes to the history (#502).
        (SlotState::Outcome(Missed), vec![outcome(Dismissed)]),
        (SlotState::Outcome(Released), vec![]),
        (SlotState::Outcome(NothingChanged), vec![]),
        (SlotState::Outcome(Skipped), vec![]),
        (SlotState::Outcome(Dismissed), vec![]),
    ];
    assert_eq!(allowed.len(), every_state().len(), "every state is listed");
    for (state, events) in &allowed {
        for event in every_event() {
            let got = transition(*state, event);
            if events.contains(&event) {
                assert_eq!(
                    got,
                    Ok(SlotState::of_event(event)),
                    "{state:?} then {event:?} is allowed"
                );
            } else {
                assert_eq!(
                    got,
                    Err(TransitionRefused {
                        from: *state,
                        event
                    }),
                    "{state:?} then {event:?} is refused"
                );
            }
        }
    }
}

#[test]
fn a_slot_is_claimed_once() {
    for state in every_state() {
        let claim = transition(state, Event::Claimed);
        assert_eq!(
            claim.is_ok(),
            state == SlotState::Unclaimed,
            "{state:?}: only an unclaimed slot may be claimed"
        );
    }
}

#[test]
fn a_refusal_names_both_ends_in_one_sentence() {
    let refused = transition(
        SlotState::Outcome(Outcome::Released),
        outcome(Outcome::Running),
    )
    .unwrap_err();
    assert_eq!(refused.to_string(), "Running cannot follow Released.");
}

// ── The walk ─────────────────────────────────────────────────────────────────────────────────

/// Every path from a claim reaches exactly one outcome that closes the slot. The graph has loops
/// (a failed run runs again), so every path is walked up to a depth that covers each loop twice:
/// along every path the closing outcome appears at most once and is last, and from every state
/// on a path a closing outcome can still be reached.
#[test]
fn every_path_from_a_claim_reaches_exactly_one_closing_outcome() {
    // States from which a closing outcome is reachable.
    let mut can_close: BTreeSet<usize> = BTreeSet::new();
    let states = every_state();
    let index = |s: SlotState| states.iter().position(|x| *x == s).unwrap();
    loop {
        let before = can_close.len();
        for state in &states {
            let reaches = successors(*state).into_iter().any(|e| {
                let next = SlotState::of_event(e);
                e.outcome().is_some_and(Outcome::closes_the_slot)
                    || can_close.contains(&index(next))
            });
            if reaches {
                can_close.insert(index(*state));
            }
        }
        if can_close.len() == before {
            break;
        }
    }

    const DEPTH: usize = 9;
    let mut paths = 0usize;
    // A slot starts with its claim or, when it passed with no check, with Missed.
    let mut stack: Vec<Vec<SlotState>> = vec![
        vec![SlotState::Claimed],
        vec![SlotState::Outcome(Outcome::Missed)],
    ];
    while let Some(path) = stack.pop() {
        let last = *path.last().unwrap();
        let closes = |s: &SlotState| matches!(s, SlotState::Outcome(o) if o.closes_the_slot());
        assert!(
            path.iter().filter(|s| closes(s)).count() <= 1,
            "two closing outcomes on {path:?}"
        );
        if closes(&last) {
            assert!(
                successors(last).is_empty(),
                "{last:?} closes the slot, so nothing may follow it"
            );
            paths += 1;
            continue;
        }
        assert!(
            can_close.contains(&index(last)),
            "from {last:?} on {path:?} no closing outcome can be reached"
        );
        let next = successors(last);
        assert!(!next.is_empty(), "{path:?} ends without an outcome");
        if path.len() == DEPTH {
            paths += 1;
            continue;
        }
        for event in next {
            let mut longer = path.clone();
            longer.push(SlotState::of_event(event));
            stack.push(longer);
        }
    }
    assert!(paths > 20, "the walk covered {paths} paths");
}

#[test]
fn the_closing_outcomes_are_the_documented_four() {
    use Outcome::*;
    let closing: Vec<Outcome> = Outcome::ALL
        .into_iter()
        .filter(|o| o.closes_the_slot())
        .collect();
    assert_eq!(closing, vec![Released, NothingChanged, Skipped, Dismissed]);
    for o in Outcome::ALL {
        assert_eq!(
            o.closes_the_slot(),
            successors(SlotState::Outcome(o)).is_empty(),
            "{o:?}: closing means nothing follows"
        );
    }
}

#[test]
fn only_running_keeps_the_run_working() {
    for o in Outcome::ALL {
        assert_eq!(o.ends_the_run(), o != Outcome::Running, "{o:?}");
    }
}

#[test]
fn the_complete_outcomes_are_the_four_that_did_all_the_work() {
    use Outcome::*;
    let complete: Vec<Outcome> = Outcome::ALL
        .into_iter()
        .filter(|o| o.is_complete())
        .collect();
    assert_eq!(
        complete,
        vec![WaitingForReview, SignedOff, Released, NothingChanged]
    );
}

// ── Latest line, refusals ────────────────────────────────────────────────────────────────────

#[test]
fn a_slots_outcome_is_its_latest_line() {
    let nov = month("2026-11");
    let oct = month("2026-10");
    let history = vec![
        line(&oct, Event::Claimed, 1, None, "claimed"),
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(
            &nov,
            outcome(Outcome::Running),
            3,
            Some("run-nov"),
            "started",
        ),
        line(&oct, outcome(Outcome::Missed), 4, None, "missed"),
        line(
            &nov,
            outcome(Outcome::WaitingForReview),
            4,
            Some("run-nov"),
            "draft",
        ),
    ];
    assert_eq!(latest_line(&history, &nov).unwrap().reason, "draft");
    assert_eq!(latest_line(&history, &oct).unwrap().reason, "missed");
    assert_eq!(latest_line(&history, &month("2026-09")), None);
    assert_eq!(latest_line(&[], &nov), None);
}

#[test]
fn a_line_that_does_not_follow_the_one_before_is_found() {
    let nov = month("2026-11");
    let good = vec![
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(&nov, outcome(Outcome::Running), 3, Some("r"), "started"),
        line(&nov, outcome(Outcome::Failed), 3, Some("r"), "failed"),
    ];
    assert_eq!(first_refusal(&good, &nov), None);
    let mut bad = good.clone();
    bad.push(line(
        &nov,
        outcome(Outcome::Released),
        4,
        Some("r"),
        "released",
    ));
    bad.push(line(&nov, Event::Claimed, 5, None, "claimed again"));
    assert_eq!(
        first_refusal(&bad, &nov),
        Some(TransitionRefused {
            from: SlotState::Outcome(Outcome::Failed),
            event: outcome(Outcome::Released),
        })
    );
    // Another slot's lines never count.
    assert_eq!(first_refusal(&bad, &month("2026-10")), None);
}

/// The lines the flow's buttons write follow the table: Run again and Skip this slot on a Not
/// run row, Dismiss on a Missed item and a second sign-off after a row changed (#271: #496,
/// #501, #502). None of them is a line out of order.
#[test]
fn the_lines_the_flows_buttons_write_are_never_out_of_order() {
    let run_again = month("2026-09");
    let skipped = month("2026-10");
    let dismissed = month("2026-08");
    let re_signed = month("2026-11");
    let history = vec![
        line(&run_again, Event::Claimed, 1, None, "claimed"),
        line(
            &run_again,
            outcome(Outcome::NotRun),
            1,
            None,
            "Not run: the estimate is above the scheduled inspection spend limit.",
        ),
        line(
            &run_again,
            outcome(Outcome::Running),
            2,
            Some("r1"),
            "run again",
        ),
        line(&skipped, Event::Claimed, 3, None, "claimed"),
        line(
            &skipped,
            outcome(Outcome::NotRun),
            3,
            None,
            "Not run: the clone has local changes.",
        ),
        line(
            &skipped,
            outcome(Outcome::Skipped),
            4,
            None,
            "Skipped: the client paused work.",
        ),
        line(&dismissed, outcome(Outcome::Missed), 5, None, "missed"),
        line(
            &dismissed,
            outcome(Outcome::Dismissed),
            6,
            None,
            "Dismissed: the Mac was off on purpose.",
        ),
        line(&re_signed, Event::Claimed, 7, None, "claimed"),
        line(
            &re_signed,
            outcome(Outcome::Running),
            7,
            Some("r2"),
            "started",
        ),
        line(
            &re_signed,
            outcome(Outcome::WaitingForReview),
            8,
            Some("r2"),
            "draft",
        ),
        line(
            &re_signed,
            outcome(Outcome::SignedOff),
            9,
            Some("r2"),
            "signed",
        ),
        line(
            &re_signed,
            outcome(Outcome::SignedOff),
            10,
            Some("r2"),
            "A row changed after the sign-off. Signed off again.",
        ),
        line(
            &re_signed,
            outcome(Outcome::Released),
            11,
            Some("r2"),
            "released",
        ),
    ];
    for slot in [&run_again, &skipped, &dismissed, &re_signed] {
        assert_eq!(first_refusal(&history, slot), None, "{slot}");
    }
    assert!(rows(&history).iter().all(|r| r.refused.is_none()));
}

#[test]
fn a_run_with_no_claim_is_refused() {
    let nov = month("2026-11");
    let history = vec![line(
        &nov,
        outcome(Outcome::Running),
        3,
        Some("r"),
        "started",
    )];
    assert_eq!(
        first_refusal(&history, &nov),
        Some(TransitionRefused {
            from: SlotState::Unclaimed,
            event: outcome(Outcome::Running),
        })
    );
}

// ── The interrupted rule ─────────────────────────────────────────────────────────────────────

fn live(_: &RunId) -> RunLiveness {
    RunLiveness::Live
}

fn not_live(_: &RunId) -> RunLiveness {
    RunLiveness::NotLive
}

#[test]
fn a_claim_with_no_outcome_and_no_live_run_becomes_interrupted_and_starts_nothing() {
    let nov = month("2026-11");
    let mut history = vec![line(&nov, Event::Claimed, 3, None, "claimed")];
    let check = check_claim(&history, &nov, live, at(3, 10));
    let ClaimCheck::Interrupted {
        line: added,
        resume,
    } = check
    else {
        panic!("a claim with no run is never live: {check:?}");
    };
    assert_eq!(resume, None, "no run existed, so there is none to resume");
    assert_eq!(
        added,
        HistoryLine {
            slot: nov.clone(),
            trigger: Trigger::Monthly,
            at: at(3, 10),
            run_id: None,
            event: outcome(Outcome::Interrupted),
            reason: INTERRUPTED_BEFORE_RUN.to_string(),
        }
    );
    // The line is a legal next step, and once it is written the next check records nothing
    // more: no second Interrupted line and no second run.
    assert_eq!(
        transition(SlotState::Claimed, added.event),
        Ok(SlotState::Outcome(Outcome::Interrupted))
    );
    history.push(added);
    assert_eq!(
        check_claim(&history, &nov, not_live, at(3, 11)),
        ClaimCheck::Settled(Outcome::Interrupted)
    );
}

#[test]
fn a_running_slot_whose_run_is_not_live_is_offered_for_resume() {
    let nov = month("2026-11");
    let mut history = vec![
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(
            &nov,
            outcome(Outcome::Running),
            3,
            Some("run-nov"),
            "started",
        ),
    ];
    let check = check_claim(&history, &nov, not_live, at(4, 9));
    let ClaimCheck::Interrupted {
        line: added,
        resume,
    } = check
    else {
        panic!("{check:?}");
    };
    assert_eq!(resume, Some(run("run-nov")));
    assert_eq!(added.run_id, Some(run("run-nov")));
    assert_eq!(added.event, outcome(Outcome::Interrupted));
    assert_eq!(added.reason, INTERRUPTED_RUN);
    assert_eq!(added.at, at(4, 9));
    history.push(added);
    assert_eq!(
        check_claim(&history, &nov, not_live, at(4, 10)),
        ClaimCheck::Settled(Outcome::Interrupted)
    );
}

#[test]
fn the_liveness_asked_is_the_slots_own_run() {
    let nov = month("2026-11");
    let history = vec![
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(
            &nov,
            outcome(Outcome::Running),
            3,
            Some("run-nov"),
            "started",
        ),
    ];
    let only_nov_live = |id: &RunId| {
        if id.as_str() == "run-nov" {
            RunLiveness::Live
        } else {
            RunLiveness::NotLive
        }
    };
    assert_eq!(
        check_claim(&history, &nov, only_nov_live, at(3, 10)),
        ClaimCheck::InFlight
    );
}

#[test]
fn a_live_run_is_left_alone_and_a_settled_slot_is_not_touched() {
    let nov = month("2026-11");
    let running = vec![
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(&nov, outcome(Outcome::Running), 3, Some("r"), "started"),
    ];
    assert_eq!(
        check_claim(&running, &nov, live, at(3, 10)),
        ClaimCheck::InFlight
    );
    for o in Outcome::ALL.into_iter().filter(|o| *o != Outcome::Running) {
        let mut settled = running.clone();
        settled.push(line(&nov, outcome(o), 4, Some("r"), "done"));
        for liveness in [live as fn(&RunId) -> RunLiveness, not_live] {
            assert_eq!(
                check_claim(&settled, &nov, liveness, at(4, 10)),
                ClaimCheck::Settled(o),
                "{o:?}"
            );
        }
    }
    assert_eq!(
        check_claim(&[], &nov, not_live, at(3, 10)),
        ClaimCheck::NotClaimed
    );
}

#[test]
fn the_newest_run_id_is_the_one_offered() {
    let nov = month("2026-11");
    let history = vec![
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(&nov, outcome(Outcome::Running), 3, Some("first"), "started"),
        line(&nov, outcome(Outcome::Failed), 3, Some("first"), "failed"),
        line(
            &nov,
            outcome(Outcome::Running),
            4,
            Some("second"),
            "run again",
        ),
    ];
    let ClaimCheck::Interrupted {
        resume,
        line: added,
    } = check_claim(&history, &nov, not_live, at(5, 9))
    else {
        panic!("not live");
    };
    assert_eq!(resume, Some(run("second")));
    assert_eq!(added.trigger, Trigger::Monthly);
}

// ── Rows ─────────────────────────────────────────────────────────────────────────────────────

#[test]
fn rows_are_one_per_slot_newest_first_with_the_latest_outcome() {
    let sep = month("2026-09");
    let oct = month("2026-10");
    let nov = month("2026-11");
    let history = vec![
        line(&sep, Event::Claimed, 1, None, "claimed"),
        line(
            &sep,
            outcome(Outcome::Running),
            1,
            Some("run-sep"),
            "started",
        ),
        line(
            &sep,
            outcome(Outcome::WaitingForReview),
            2,
            Some("run-sep"),
            "draft",
        ),
        line(
            &sep,
            outcome(Outcome::SignedOff),
            5,
            Some("run-sep"),
            "signed",
        ),
        line(
            &sep,
            outcome(Outcome::Released),
            6,
            Some("run-sep"),
            "Released to the client.",
        ),
        line(&oct, outcome(Outcome::Missed), 7, None, "No check ran."),
        line(&nov, Event::Claimed, 8, None, "claimed"),
        line(
            &nov,
            outcome(Outcome::Running),
            8,
            Some("run-nov"),
            "started",
        ),
        line(
            &nov,
            outcome(Outcome::Failed),
            9,
            Some("run-nov"),
            "Stopped by a provider outage.",
        ),
    ];
    let got = rows(&history);
    assert_eq!(
        got.iter().map(|r| r.slot.to_string()).collect::<Vec<_>>(),
        vec!["2026-11", "2026-10", "2026-09"]
    );
    assert_eq!(got[0].latest, outcome(Outcome::Failed));
    assert_eq!(got[0].reason, "Stopped by a provider outage.");
    assert_eq!(got[0].claimed_at, Some(at(8, 9)));
    assert_eq!(got[0].released_at, None);
    assert_eq!(got[0].run_id, Some(run("run-nov")));
    assert_eq!(got[0].refused, None);

    assert_eq!(got[1].latest, outcome(Outcome::Missed));
    assert_eq!(got[1].claimed_at, None, "a missed slot was never claimed");
    assert_eq!(got[1].run_id, None);

    assert_eq!(got[2].latest, outcome(Outcome::Released));
    assert_eq!(got[2].released_at, Some(at(6, 9)));
    assert_eq!(got[2].claimed_at, Some(at(1, 9)));
}

#[test]
fn rows_follow_the_file_not_the_clock() {
    let nov = month("2026-11");
    let tag = Slot::Release(ReleaseTag::new("v1.4.0").unwrap());
    // The tag's claim is written later in the file but carries an earlier time (a clock moved
    // back): the file order wins.
    let mut first = line(&nov, Event::Claimed, 9, None, "claimed");
    first.at = at(9, 9);
    let mut second = line(&tag, Event::Claimed, 1, None, "claimed");
    second.trigger = Trigger::Release;
    let got = rows(&[first, second]);
    assert_eq!(got[0].slot, tag);
    assert_eq!(got[0].trigger, Trigger::Release);
    assert_eq!(got[0].latest, Event::Claimed);
    assert_eq!(got[1].slot, nov);
}

#[test]
fn a_row_shows_a_line_that_broke_the_rules_and_still_its_latest_line() {
    let nov = month("2026-11");
    let history = vec![
        line(&nov, Event::Claimed, 3, None, "claimed"),
        line(&nov, outcome(Outcome::Released), 4, None, "released"),
    ];
    let got = rows(&history);
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].latest, outcome(Outcome::Released));
    assert_eq!(
        got[0].refused,
        Some(TransitionRefused {
            from: SlotState::Claimed,
            event: outcome(Outcome::Released),
        })
    );
}

/// A release written at 01:10 UTC on 7 November is the evening of 6 November for an owner five
/// hours west of UTC, and the morning of 7 November east of it.
#[test]
fn the_release_date_is_read_in_the_owners_zone() {
    let released = HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, 7, 1, 10, 0).unwrap());
    let west = chrono::FixedOffset::west_opt(5 * 3600).unwrap();
    let east = chrono::FixedOffset::east_opt(9 * 3600).unwrap();
    assert_eq!(
        released.date_in(&west),
        NaiveDate::from_ymd_opt(2026, 11, 6).unwrap()
    );
    assert_eq!(
        released.date_in(&east),
        NaiveDate::from_ymd_opt(2026, 11, 7).unwrap()
    );
    assert_eq!(
        released.date_in(&Utc),
        NaiveDate::from_ymd_opt(2026, 11, 7).unwrap()
    );
}

#[test]
fn no_history_is_no_rows() {
    assert!(rows(&[]).is_empty());
}

// ── On disk ──────────────────────────────────────────────────────────────────────────────────

#[test]
fn a_line_round_trips_in_the_documented_shape() {
    let l = HistoryLine {
        slot: month("2026-11"),
        trigger: Trigger::CatchUp,
        at: at(3, 9),
        run_id: Some(run("run-1")),
        event: outcome(Outcome::StoppedAtSpendLimit),
        reason: "Stopped at the spend limit.".to_string(),
    };
    let text = serde_json::to_string(&l).unwrap();
    assert_eq!(
        text,
        r#"{"slot":{"month":"2026-11"},"trigger":"catch_up","at":"2026-11-03T09:00:00Z","run_id":"run-1","event":"stopped_at_spend_limit","reason":"Stopped at the spend limit."}"#
    );
    assert_eq!(serde_json::from_str::<HistoryLine>(&text).unwrap(), l);

    let claim = line(
        &Slot::Release(ReleaseTag::new("2026-11").unwrap()),
        Event::Claimed,
        3,
        None,
        "c",
    );
    let text = serde_json::to_string(&claim).unwrap();
    assert!(text.contains(r#""slot":{"release":"2026-11"}"#), "{text}");
    assert!(!text.contains("run_id"), "{text}");
    assert!(text.contains(r#""event":"claimed""#), "{text}");
    let back: HistoryLine = serde_json::from_str(&text).unwrap();
    assert_eq!(back, claim, "a tag that looks like a month stays a tag");
}

#[test]
fn every_event_name_reads_back() {
    let mut names = BTreeSet::new();
    for event in every_event() {
        let text = serde_json::to_string(&event).unwrap();
        assert!(names.insert(text.clone()), "{text} is used twice");
        assert_eq!(serde_json::from_str::<Event>(&text).unwrap(), event);
    }
    assert!(serde_json::from_str::<Event>(r#""run_now""#).is_err());
    for trigger in Trigger::ALL {
        let text = serde_json::to_string(&trigger).unwrap();
        assert_eq!(serde_json::from_str::<Trigger>(&text).unwrap(), trigger);
    }
    assert!(serde_json::from_str::<Trigger>(r#""run_now""#).is_err());
}

#[test]
fn the_labels_are_the_flows_words() {
    assert_eq!(
        Outcome::ALL.map(Outcome::label),
        [
            "Running",
            "Waiting for review",
            "Signed off",
            "Released",
            "Nothing changed",
            "Not run",
            "Paused",
            "Failed",
            "Stopped at the spend limit",
            "Stalled",
            "Interrupted",
            "Missed",
            "Skipped",
            "Dismissed",
        ]
    );
    assert_eq!(
        Trigger::ALL.map(Trigger::label),
        ["Monthly", "Release", "Catch-up"]
    );
}

#[test]
fn a_month_is_exactly_four_digits_a_dash_and_two_digits() {
    for good in ["2026-01", "2026-12", "1999-07"] {
        assert_eq!(MonthSlot::parse(good).unwrap().to_string(), good);
    }
    let m = MonthSlot::parse("2026-11").unwrap();
    assert_eq!((m.year(), m.month()), (2026, 11));
    for bad in [
        "",
        "2026",
        "2026-1",
        "2026-13",
        "2026-00",
        "26-11",
        "2026-11-03",
        " 2026-11",
        "2026-11 ",
        "2026/11",
        "+026-11",
        "2026-+1",
        "２０２６-11",
        "0999-11",
    ] {
        assert!(MonthSlot::parse(bad).is_err(), "{bad:?} is not a month");
    }
    assert!(serde_json::from_str::<MonthSlot>(r#""2026-13""#).is_err());
    assert_eq!(
        MonthSlot::of_date(NaiveDate::from_ymd_opt(2026, 2, 28).unwrap()).unwrap(),
        MonthSlot::new(2026, 2).unwrap()
    );
}

#[test]
fn a_tag_and_a_run_id_refuse_what_cannot_be_one() {
    assert!(ReleaseTag::new("v1.4.0").is_ok());
    for bad in [
        "",
        "v1 4",
        "v1\t4",
        "v1\n",
        &"v".repeat(ReleaseTag::MAX_LEN + 1),
    ] {
        assert!(ReleaseTag::new(bad).is_err(), "{bad:?}");
    }
    assert!(ReleaseTag::new("v".repeat(ReleaseTag::MAX_LEN)).is_ok());
    assert!(RunId::new("").is_err());
    assert!(RunId::new("  ").is_err());
    assert!(serde_json::from_str::<RunId>(r#""""#).is_err());
}

#[test]
fn the_plain_forms_are_the_values_themselves() {
    let tag = ReleaseTag::new("v1.4.0").unwrap();
    assert_eq!(tag.as_str(), "v1.4.0");
    assert_eq!(Slot::Release(tag).to_string(), "v1.4.0");
    assert_eq!(month("2026-11").to_string(), "2026-11");
    assert_eq!(run("run-7").to_string(), "run-7");
    assert_eq!(
        at(6, 23).date_in(&Utc),
        NaiveDate::from_ymd_opt(2026, 11, 6).unwrap()
    );
    assert_eq!(at(6, 23).to_string(), "2026-11-06T23:00:00Z");
    assert_eq!(
        MonthSlot::parse("2026-13").unwrap_err().to_string(),
        "\"2026-13\" is not a month written YYYY-MM"
    );
    assert_eq!(
        ReleaseTag::new("v 1").unwrap_err().to_string(),
        "\"v 1\" is not a release tag"
    );
    assert_eq!(
        RunId::new("").unwrap_err().to_string(),
        "a run id cannot be empty"
    );
}
