//! Waiting and Unfinished in the due decision (#492): what holds a slot that has come, and what
//! a stopped run of the claimed month shows. Helpers come from `schedule_due_tests.rs`.

use super::tests::{
    already, decide, dt, due_slot, facts, line, live, month, monthly, not_live, not_yet, outcome,
    run, written,
};
use super::*;

// ── Waiting and unfinished ───────────────────────────────────────────────────────────────────

#[test]
fn an_unreleased_re_inspection_holds_the_slot_with_the_waiting_reason() {
    let schedule = monthly(1, 9, 0);
    let now = dt(2026, 12, 1, 9, 0);
    let lines = vec![outcome("2026-11", Outcome::Released, Some("run-11"))];
    // Any re-inspection running or waiting for review, scheduled or started by hand.
    let unreleased = DueFacts {
        reinspection_unreleased: true,
        ..facts(dt(2026, 10, 15, 0, 0))
    };
    let got = decide(now, &schedule, &lines, &unreleased);
    assert_eq!(got, Decision::NotDue(NotDue::Waiting));
    let Decision::NotDue(reason) = got else {
        unreachable!()
    };
    assert_eq!(
        reason.sentence(),
        "Waiting: an earlier re-inspection is not released yet."
    );
    // Released, dismissed or skipped: nothing is unreleased any more, and the slot is due.
    let released = DueFacts {
        reinspection_unreleased: false,
        ..unreleased
    };
    assert_eq!(
        decide(now, &schedule, &lines, &released),
        due_slot("2026-12", Trigger::Monthly, &[])
    );
}

/// The decision for a December slot when November's scheduled slot ends on `event`.
fn after_november(event: Event, liveness: fn(&RunId) -> RunLiveness) -> Decision {
    let schedule = monthly(1, 9, 0);
    let lines = vec![
        line("2026-11", Event::Claimed, None),
        line("2026-11", event, Some("run-11")),
    ];
    let facts = DueFacts {
        run_liveness: &liveness,
        ..facts(dt(2026, 10, 15, 0, 0))
    };
    decide(dt(2026, 12, 1, 9, 0), &schedule, &lines, &facts)
}

#[test]
fn an_earlier_scheduled_slot_holds_or_frees_the_next_by_its_outcome() {
    use Outcome::*;
    let waiting = Decision::NotDue(NotDue::Waiting);
    let unfinished = Decision::NotDue(NotDue::Unfinished {
        slot: Slot::Month(month("2026-11")),
        run_id: Some(run("run-11")),
    });
    let due = due_slot("2026-12", Trigger::Monthly, &[]);
    let table: Vec<(Event, Decision, Decision)> = vec![
        // (November's latest event, with its run not live, with its run live)
        (Event::Claimed, unfinished.clone(), waiting.clone()),
        (Event::Outcome(Running), unfinished.clone(), waiting.clone()),
        (
            Event::Outcome(WaitingForReview),
            waiting.clone(),
            waiting.clone(),
        ),
        (Event::Outcome(SignedOff), waiting.clone(), waiting.clone()),
        (Event::Outcome(Released), due.clone(), due.clone()),
        (Event::Outcome(NothingChanged), due.clone(), due.clone()),
        (Event::Outcome(NotRun), due.clone(), due.clone()),
        (
            Event::Outcome(Paused),
            unfinished.clone(),
            unfinished.clone(),
        ),
        (
            Event::Outcome(Failed),
            unfinished.clone(),
            unfinished.clone(),
        ),
        (
            Event::Outcome(StoppedAtSpendLimit),
            unfinished.clone(),
            unfinished.clone(),
        ),
        (
            Event::Outcome(Stalled),
            unfinished.clone(),
            unfinished.clone(),
        ),
        (
            Event::Outcome(Interrupted),
            unfinished.clone(),
            unfinished.clone(),
        ),
        (Event::Outcome(Missed), due.clone(), due.clone()),
        (Event::Outcome(Skipped), due.clone(), due.clone()),
        (Event::Outcome(Dismissed), due.clone(), due.clone()),
    ];
    assert_eq!(
        table.len(),
        Outcome::ALL.len() + 1,
        "every event is in the table"
    );
    for (event, if_not_live, if_live) in table {
        assert_eq!(
            after_november(event, not_live),
            if_not_live,
            "{event:?}, not live"
        );
        assert_eq!(after_november(event, live), if_live, "{event:?}, live");
    }
}

#[test]
fn a_claim_with_no_run_is_never_live() {
    let schedule = monthly(1, 9, 0);
    let lines = vec![line("2026-11", Event::Claimed, None)];
    let facts = DueFacts {
        run_liveness: &live,
        ..facts(dt(2026, 10, 15, 0, 0))
    };
    assert_eq!(
        decide(dt(2026, 12, 1, 9, 0), &schedule, &lines, &facts),
        Decision::NotDue(NotDue::Unfinished {
            slot: Slot::Month(month("2026-11")),
            run_id: None,
        })
    );
}

#[test]
fn the_newest_unfinished_run_is_the_one_offered_and_waiting_comes_first() {
    let schedule = monthly(1, 9, 0);
    let lines = vec![
        outcome("2026-09", Outcome::Failed, Some("run-9")),
        outcome("2026-10", Outcome::Released, Some("run-10")),
        outcome("2026-11", Outcome::Stalled, Some("run-11")),
    ];
    let quiet = facts(dt(2026, 8, 15, 0, 0));
    let got = decide(dt(2026, 12, 1, 9, 0), &schedule, &lines, &quiet);
    assert_eq!(
        got,
        Decision::NotDue(NotDue::Unfinished {
            slot: Slot::Month(month("2026-11")),
            run_id: Some(run("run-11")),
        })
    );
    let Decision::NotDue(reason) = got else {
        unreachable!()
    };
    assert_eq!(
        reason.sentence(),
        "Not due: the scheduled run for 2026-11 did not finish. It is offered for resume."
    );
    let unreleased = DueFacts {
        reinspection_unreleased: true,
        ..quiet
    };
    assert_eq!(
        decide(dt(2026, 12, 1, 9, 0), &schedule, &lines, &unreleased),
        Decision::NotDue(NotDue::Waiting)
    );
}

#[test]
fn waiting_and_unfinished_only_hold_a_slot_that_has_come() {
    // Before December's slot time nothing holds December: the reason is November's claim and the
    // next time, whatever else is going on.
    let schedule = monthly(15, 9, 0);
    let lines = vec![outcome(
        "2026-11",
        Outcome::WaitingForReview,
        Some("run-11"),
    )];
    let unreleased = DueFacts {
        reinspection_unreleased: true,
        ..facts(dt(2026, 10, 1, 0, 0))
    };
    assert_eq!(
        decide(dt(2026, 12, 7, 9, 0), &schedule, &lines, &unreleased),
        already("2026-11", dt(2026, 12, 15, 9, 0))
    );
    // A schedule saved after November's slot with nothing in its history: the time.
    let saved = DueFacts {
        counting_from: dt(2026, 11, 20, 0, 0),
        ..unreleased
    };
    assert_eq!(
        decide(dt(2026, 12, 7, 9, 0), &schedule, &[], &saved),
        not_yet(dt(2026, 12, 15, 9, 0))
    );
}

/// The round 1 open question 2, ruled: when the claimed month's run stopped without finishing,
/// the reason is that run, offered for resume, rather than "already claimed". December's run
/// fails on 5 December and a check on 20 December says so, though January's slot time has not
/// come. While the run works, waits for review or is released, the reason stays the claim.
#[test]
fn a_stopped_run_of_the_claimed_month_shows_as_unfinished_not_already_claimed() {
    use Outcome::*;
    let schedule = monthly(1, 9, 0);
    let now = dt(2026, 12, 20, 12, 0);
    let unfinished = Decision::NotDue(NotDue::Unfinished {
        slot: Slot::Month(month("2026-12")),
        run_id: Some(run("run-12")),
    });
    let claimed = already("2026-12", dt(2027, 1, 1, 9, 0));
    type Liveness = fn(&RunId) -> RunLiveness;
    let table: Vec<(Outcome, Liveness, &Decision)> = vec![
        (Running, live, &claimed),
        (Running, not_live, &unfinished),
        (Failed, not_live, &unfinished),
        (Interrupted, not_live, &unfinished),
        (StoppedAtSpendLimit, not_live, &unfinished),
        (Stalled, not_live, &unfinished),
        (Paused, not_live, &unfinished),
        (WaitingForReview, not_live, &claimed),
        (NothingChanged, not_live, &claimed),
        (Released, not_live, &claimed),
    ];
    for (latest, liveness, expected) in table {
        let mut lines = vec![
            line("2026-12", Event::Claimed, None),
            outcome("2026-12", Running, Some("run-12")),
        ];
        if latest != Running {
            lines.push(outcome("2026-12", latest, Some("run-12")));
        }
        let facts = DueFacts {
            run_liveness: &liveness,
            ..facts(dt(2026, 10, 15, 0, 0))
        };
        assert_eq!(
            &decide(now, &schedule, &lines, &facts),
            expected,
            "December's latest line {latest:?}"
        );
    }
    let Decision::NotDue(reason) = unfinished else {
        unreachable!()
    };
    assert_eq!(
        reason.sentence(),
        "Not due: the scheduled run for 2026-12 did not finish. It is offered for resume."
    );
}

/// A claim with no run id may be one another process is starting the run for right now, and the
/// decision cannot tell (the #499 note on the round 1 review). So a bare claim of the claimed
/// month is never offered for resume: the reason stays "already claimed".
#[test]
fn a_bare_claim_of_the_claimed_month_stays_already_claimed() {
    let schedule = monthly(1, 9, 0);
    let lines = vec![line("2026-12", Event::Claimed, None)];
    assert_eq!(
        decide(
            dt(2026, 12, 20, 12, 0),
            &schedule,
            &lines,
            &facts(dt(2026, 10, 15, 0, 0))
        ),
        already("2026-12", dt(2027, 1, 1, 9, 0))
    );
}

#[test]
fn a_release_slot_in_the_history_counts_for_waiting_but_not_for_months() {
    let schedule = monthly(1, 9, 0);
    let tag = |event: Event| HistoryLine {
        slot: Slot::Release(crate::schedule_history::ReleaseTag::new("v1.4.0").unwrap()),
        trigger: Trigger::Release,
        at: written(),
        run_id: Some(run("run-tag")),
        event,
        reason: "Made up.".to_string(),
    };
    let facts = facts(dt(2026, 11, 15, 0, 0));
    let now = dt(2026, 12, 1, 9, 0);
    assert_eq!(
        decide(
            now,
            &schedule,
            &[tag(Event::Outcome(Outcome::Released))],
            &facts
        ),
        due_slot("2026-12", Trigger::Monthly, &[])
    );
    assert_eq!(
        decide(
            now,
            &schedule,
            &[tag(Event::Outcome(Outcome::WaitingForReview))],
            &facts
        ),
        Decision::NotDue(NotDue::Waiting)
    );
}
