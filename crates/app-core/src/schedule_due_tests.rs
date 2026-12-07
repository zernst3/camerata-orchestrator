//! Tests for the due decision (#492). Made-up data only. Every time is passed in: no test reads
//! the clock.

use std::path::PathBuf;

use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};

use super::*;
use crate::inspection_schedule::{LocalTime, RunKind};

// ── Made-up data ─────────────────────────────────────────────────────────────────────────────

fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

fn month(text: &str) -> MonthSlot {
    MonthSlot::parse(text).unwrap()
}

fn monthly(day: u32, hour: u32, minute: u32) -> ScheduleRecord {
    ScheduleRecord {
        kind: RunKind::Monthly,
        day,
        time: LocalTime::new(hour, minute).unwrap(),
        release_tag_pattern: None,
        paused: false,
    }
}

/// The UTC time a line is written. The decision never reads it.
fn written() -> HistoryTime {
    HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, 3, 9, 0, 0).unwrap())
}

fn run(id: &str) -> RunId {
    RunId::new(id).unwrap()
}

fn not_live(_: &RunId) -> RunLiveness {
    RunLiveness::NotLive
}

fn live(_: &RunId) -> RunLiveness {
    RunLiveness::Live
}

/// Facts for a schedule saved at `counting_from`, nothing unreleased, no run live.
fn facts(counting_from: NaiveDateTime) -> DueFacts<'static> {
    DueFacts {
        counting_from,
        reinspection_unreleased: false,
        run_liveness: &not_live,
    }
}

/// A line of `slot` recording `event`, with `run_id`.
fn line(slot: &str, event: Event, run_id: Option<&str>) -> HistoryLine {
    HistoryLine {
        slot: Slot::Month(month(slot)),
        trigger: Trigger::Monthly,
        at: written(),
        run_id: run_id.map(run),
        event,
        reason: "Made up.".to_string(),
    }
}

fn outcome(slot: &str, o: Outcome, run_id: Option<&str>) -> HistoryLine {
    line(slot, Event::Outcome(o), run_id)
}

fn decide(
    now: NaiveDateTime,
    schedule: &ScheduleRecord,
    lines: &[HistoryLine],
    facts: &DueFacts<'_>,
) -> Decision {
    let history = DueHistory {
        lines,
        unreadable: None,
    };
    due(now, schedule, &history, facts).expect("a clean history is decided")
}

fn due_slot(slot: &str, trigger: Trigger, missed: &[&str]) -> Decision {
    Decision::Due(Due {
        slot: month(slot),
        trigger,
        missed: missed.iter().map(|m| month(m)).collect(),
    })
}

fn already(slot: &str, next: NaiveDateTime) -> Decision {
    Decision::NotDue(NotDue::AlreadyClaimed {
        slot: month(slot),
        next: Some(next),
    })
}

fn not_yet(next: NaiveDateTime) -> Decision {
    Decision::NotDue(NotDue::NotYetTime { next: Some(next) })
}

/// Record a due decision the way the run-due command will: the Missed lines, then the claim.
fn record(lines: &mut Vec<HistoryLine>, decision: &Decision) {
    if let Decision::Due(d) = decision {
        lines.extend(d.lines(written()));
    }
}

/// Walk `checks` in order over one history, recording every due decision, and compare each
/// decision with the table.
fn walk(
    schedule: &ScheduleRecord,
    facts: &DueFacts<'_>,
    lines: &mut Vec<HistoryLine>,
    checks: &[(NaiveDateTime, Decision)],
) {
    for (now, expected) in checks {
        let got = decide(*now, schedule, lines, facts);
        assert_eq!(&got, expected, "the check at {now}");
        record(lines, &got);
    }
}

fn claims_of(lines: &[HistoryLine], slot: &str) -> usize {
    let slot = Slot::Month(month(slot));
    lines
        .iter()
        .filter(|l| l.slot == slot && l.event == Event::Claimed)
        .count()
}

// ── Acceptance: due exactly once, then not due ───────────────────────────────────────────────

#[test]
fn a_passed_unclaimed_slot_is_due_exactly_once() {
    let schedule = monthly(3, 9, 0);
    let facts = facts(dt(2026, 10, 20, 12, 0));
    let mut lines = Vec::new();
    walk(
        &schedule,
        &facts,
        &mut lines,
        &[
            (dt(2026, 11, 3, 8, 59), not_yet(dt(2026, 11, 3, 9, 0))),
            (
                dt(2026, 11, 3, 9, 0),
                due_slot("2026-11", Trigger::Monthly, &[]),
            ),
            (
                dt(2026, 11, 3, 9, 0),
                already("2026-11", dt(2026, 12, 3, 9, 0)),
            ),
            (
                dt(2026, 11, 3, 9, 1),
                already("2026-11", dt(2026, 12, 3, 9, 0)),
            ),
            (
                dt(2026, 11, 30, 23, 59),
                already("2026-11", dt(2026, 12, 3, 9, 0)),
            ),
        ],
    );
    // November's run finds nothing changed.
    lines.push(outcome("2026-11", Outcome::NothingChanged, None));
    walk(
        &schedule,
        &facts,
        &mut lines,
        &[
            (
                dt(2026, 12, 3, 8, 59),
                already("2026-11", dt(2026, 12, 3, 9, 0)),
            ),
            (
                dt(2026, 12, 3, 9, 0),
                due_slot("2026-12", Trigger::Monthly, &[]),
            ),
            (
                dt(2026, 12, 3, 10, 0),
                already("2026-12", dt(2027, 1, 3, 9, 0)),
            ),
        ],
    );
    assert_eq!(claims_of(&lines, "2026-11"), 1);
    assert_eq!(claims_of(&lines, "2026-12"), 1);
    assert_eq!(lines.len(), 3, "two claims and one outcome: {lines:#?}");
}

#[test]
fn a_slot_with_any_line_is_never_due_again() {
    let schedule = monthly(1, 9, 0);
    let now = dt(2026, 11, 20, 12, 0);
    let mut events = vec![Event::Claimed];
    events.extend(Outcome::ALL.map(Event::Outcome));
    for event in events {
        for liveness in [not_live as fn(&RunId) -> RunLiveness, live] {
            let lines = vec![line("2026-11", event, Some("run-1"))];
            let facts = DueFacts {
                run_liveness: &liveness,
                ..facts(dt(2026, 10, 1, 0, 0))
            };
            assert_eq!(
                decide(now, &schedule, &lines, &facts),
                already("2026-11", dt(2026, 12, 1, 9, 0)),
                "the slot's line is {event:?}"
            );
        }
    }
}

#[test]
fn the_claim_line_and_the_missed_lines_are_the_first_lines_of_their_slots() {
    let d = Due {
        slot: month("2026-11"),
        trigger: Trigger::CatchUp,
        missed: vec![month("2026-09"), month("2026-10")],
    };
    let claim = d.claim_line(written());
    assert_eq!(claim.slot, Slot::Month(month("2026-11")));
    assert_eq!(claim.trigger, Trigger::CatchUp);
    assert_eq!(claim.at, written());
    assert_eq!(claim.run_id, None);
    assert_eq!(claim.event, Event::Claimed);
    assert_eq!(claim.reason, CATCH_UP_CLAIM_REASON);

    let missed = d.missed_lines(written());
    assert_eq!(missed.len(), 2);
    for (l, slot) in missed.iter().zip(["2026-09", "2026-10"]) {
        assert_eq!(l.slot, Slot::Month(month(slot)));
        assert_eq!(l.trigger, Trigger::Monthly);
        assert_eq!(l.at, written());
        assert_eq!(l.run_id, None);
        assert_eq!(l.event, Event::Outcome(Outcome::Missed));
        assert_eq!(
            l.reason,
            "Missed: this slot passed without a run. The catch-up for 2026-11 covers its changes."
        );
    }

    let in_order: Vec<(Slot, Event)> = d
        .lines(written())
        .into_iter()
        .map(|l| (l.slot, l.event))
        .collect();
    assert_eq!(
        in_order,
        vec![
            (
                Slot::Month(month("2026-09")),
                Event::Outcome(Outcome::Missed)
            ),
            (
                Slot::Month(month("2026-10")),
                Event::Outcome(Outcome::Missed)
            ),
            (Slot::Month(month("2026-11")), Event::Claimed),
        ],
        "the Missed lines first, the claim last"
    );

    let monthly_claim = Due {
        trigger: Trigger::Monthly,
        missed: Vec::new(),
        ..d
    };
    assert_eq!(
        monthly_claim.claim_line(written()).reason,
        MONTHLY_CLAIM_REASON
    );
    assert!(monthly_claim.missed_lines(written()).is_empty());
}

// ── Acceptance: missed months give one catch-up ──────────────────────────────────────────────

#[test]
fn three_missed_months_give_one_catch_up_and_two_missed() {
    let schedule = monthly(1, 9, 0);
    let facts = facts(dt(2026, 7, 15, 0, 0));
    let mut lines = vec![
        line("2026-08", Event::Claimed, None),
        outcome("2026-08", Outcome::Running, Some("run-8")),
        outcome("2026-08", Outcome::WaitingForReview, Some("run-8")),
        outcome("2026-08", Outcome::SignedOff, Some("run-8")),
        outcome("2026-08", Outcome::Released, Some("run-8")),
    ];
    // The machine was off from August to 20 November: September, October and November passed.
    walk(
        &schedule,
        &facts,
        &mut lines,
        &[
            (
                dt(2026, 11, 20, 12, 0),
                due_slot("2026-11", Trigger::CatchUp, &["2026-09", "2026-10"]),
            ),
            (
                dt(2026, 11, 20, 12, 5),
                already("2026-11", dt(2026, 12, 1, 9, 0)),
            ),
        ],
    );
    let recorded: Vec<(String, Event)> = lines[5..]
        .iter()
        .map(|l| (l.slot.to_string(), l.event))
        .collect();
    assert_eq!(
        recorded,
        vec![
            ("2026-09".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-10".to_string(), Event::Outcome(Outcome::Missed)),
            ("2026-11".to_string(), Event::Claimed),
        ]
    );
}

#[test]
fn one_passed_slot_is_monthly_and_two_are_a_catch_up_with_one_missed() {
    let schedule = monthly(1, 9, 0);
    let facts = facts(dt(2026, 9, 15, 0, 0));
    let lines = vec![outcome("2026-09", Outcome::Released, Some("run-9"))];
    assert_eq!(
        decide(dt(2026, 10, 1, 9, 0), &schedule, &lines, &facts),
        due_slot("2026-10", Trigger::Monthly, &[])
    );
    assert_eq!(
        decide(dt(2026, 11, 1, 9, 0), &schedule, &lines, &facts),
        due_slot("2026-11", Trigger::CatchUp, &["2026-10"])
    );
    // A late check of the one passed slot is still Monthly: nothing else was missed.
    assert_eq!(
        decide(dt(2026, 10, 31, 23, 0), &schedule, &lines, &facts),
        due_slot("2026-10", Trigger::Monthly, &[])
    );
}

#[test]
fn missed_months_run_across_the_turn_of_the_year() {
    let schedule = monthly(1, 9, 0);
    let facts = facts(dt(2026, 10, 15, 0, 0));
    let lines = vec![outcome("2026-11", Outcome::Released, Some("run-11"))];
    assert_eq!(
        decide(dt(2027, 2, 2, 9, 0), &schedule, &lines, &facts),
        due_slot("2027-02", Trigger::CatchUp, &["2026-12", "2027-01"])
    );
    assert_eq!(
        decide(dt(2027, 1, 1, 8, 0), &schedule, &lines, &facts),
        due_slot("2026-12", Trigger::Monthly, &[])
    );
    let claimed = vec![line("2026-12", Event::Claimed, None)];
    assert_eq!(
        decide(dt(2026, 12, 20, 9, 0), &schedule, &claimed, &facts),
        already("2026-12", dt(2027, 1, 1, 9, 0))
    );
}

#[test]
fn a_new_schedule_never_runs_or_misses_a_slot_from_before_it_was_saved() {
    let schedule = monthly(1, 9, 0);
    let facts = facts(dt(2026, 12, 7, 10, 0));
    assert_eq!(
        decide(dt(2026, 12, 7, 10, 5), &schedule, &[], &facts),
        not_yet(dt(2027, 1, 1, 9, 0))
    );
    assert_eq!(
        decide(dt(2027, 1, 1, 9, 0), &schedule, &[], &facts),
        due_slot("2027-01", Trigger::Monthly, &[])
    );
    // A slot time exactly at the save does not count; one minute after it does.
    let saved_at_the_slot = DueFacts {
        counting_from: dt(2026, 12, 1, 9, 0),
        ..facts
    };
    assert_eq!(
        decide(dt(2026, 12, 1, 9, 30), &schedule, &[], &saved_at_the_slot),
        not_yet(dt(2027, 1, 1, 9, 0))
    );
    let saved_a_minute_before = DueFacts {
        counting_from: dt(2026, 12, 1, 8, 59),
        ..facts
    };
    assert_eq!(
        decide(
            dt(2026, 12, 1, 9, 30),
            &schedule,
            &[],
            &saved_a_minute_before
        ),
        due_slot("2026-12", Trigger::Monthly, &[])
    );
}

// ── Acceptance: paused ───────────────────────────────────────────────────────────────────────

#[test]
fn a_paused_schedule_has_nothing_due_and_nothing_missed() {
    let mut schedule = monthly(1, 9, 0);
    schedule.paused = true;
    let lines = vec![outcome("2026-08", Outcome::Released, Some("run-8"))];
    let facts = facts(dt(2026, 7, 15, 0, 0));
    for now in [
        dt(2026, 9, 1, 9, 0),
        dt(2026, 11, 20, 12, 0),
        dt(2027, 6, 1, 9, 0),
    ] {
        let got = decide(now, &schedule, &lines, &facts);
        assert_eq!(got, Decision::NotDue(NotDue::Paused));
        let mut after = lines.clone();
        record(&mut after, &got);
        assert_eq!(after, lines, "a paused check records nothing");
    }
    // Resumed on 20 November: the paused months are not missed, and the next slot is December.
    schedule.paused = false;
    let resumed = DueFacts {
        counting_from: dt(2026, 11, 20, 10, 0),
        ..facts
    };
    assert_eq!(
        decide(dt(2026, 11, 20, 11, 0), &schedule, &lines, &resumed),
        not_yet(dt(2026, 12, 1, 9, 0))
    );
    assert_eq!(
        decide(dt(2026, 12, 1, 9, 0), &schedule, &lines, &resumed),
        due_slot("2026-12", Trigger::Monthly, &[])
    );
}

// ── Acceptance: the clock moves ──────────────────────────────────────────────────────────────

#[test]
fn the_clock_moving_back_an_hour_across_the_slot_time_gives_no_second_run() {
    let schedule = monthly(1, 9, 0);
    let facts = facts(dt(2026, 11, 15, 0, 0));
    let mut lines = Vec::new();
    walk(
        &schedule,
        &facts,
        &mut lines,
        &[
            (
                dt(2026, 12, 1, 9, 10),
                due_slot("2026-12", Trigger::Monthly, &[]),
            ),
            // The clock is set back an hour, to before the slot time, and runs forward again.
            (
                dt(2026, 12, 1, 8, 10),
                already("2026-12", dt(2027, 1, 1, 9, 0)),
            ),
            (
                dt(2026, 12, 1, 8, 59),
                already("2026-12", dt(2027, 1, 1, 9, 0)),
            ),
            (
                dt(2026, 12, 1, 9, 0),
                already("2026-12", dt(2027, 1, 1, 9, 0)),
            ),
            (
                dt(2026, 12, 1, 9, 10),
                already("2026-12", dt(2027, 1, 1, 9, 0)),
            ),
        ],
    );
    assert_eq!(claims_of(&lines, "2026-12"), 1);
    assert_eq!(lines.len(), 1);
}

#[test]
fn a_daylight_saving_change_makes_no_second_slot() {
    // Clocks fall back at 02:00 on Sunday 1 November 2026 in much of North America, so 01:30
    // happens twice. Both checks read the same wall-clock time; the second finds the claim.
    let fall_back = monthly(1, 1, 30);
    let facts = facts(dt(2026, 10, 15, 0, 0));
    let mut lines = Vec::new();
    walk(
        &fall_back,
        &facts,
        &mut lines,
        &[
            (
                dt(2026, 11, 1, 1, 30),
                due_slot("2026-11", Trigger::Monthly, &[]),
            ),
            (
                dt(2026, 11, 1, 1, 30),
                already("2026-11", dt(2026, 12, 1, 1, 30)),
            ),
        ],
    );
    assert_eq!(claims_of(&lines, "2026-11"), 1);

    // Clocks spring forward from 02:00 to 03:00 on Sunday 8 March 2026, so 02:30 never happens.
    // The first check after it still finds the slot due, once.
    let spring_forward = monthly(8, 2, 30);
    let facts = DueFacts {
        counting_from: dt(2026, 2, 15, 0, 0),
        ..facts
    };
    let mut lines = Vec::new();
    walk(
        &spring_forward,
        &facts,
        &mut lines,
        &[
            (dt(2026, 3, 8, 1, 59), not_yet(dt(2026, 3, 8, 2, 30))),
            (
                dt(2026, 3, 8, 3, 0),
                due_slot("2026-03", Trigger::Monthly, &[]),
            ),
            (
                dt(2026, 3, 8, 3, 1),
                already("2026-03", dt(2026, 4, 8, 2, 30)),
            ),
        ],
    );
    assert_eq!(claims_of(&lines, "2026-03"), 1);
}

#[test]
fn a_clock_corrected_back_a_month_never_runs_the_earlier_month() {
    // The clock ran a month fast and January was claimed; once corrected to December, December
    // is never due: a month before the newest month in the history is never run.
    let schedule = monthly(1, 9, 0);
    let facts = facts(dt(2026, 10, 15, 0, 0));
    let lines = vec![
        outcome("2026-11", Outcome::Released, Some("run-11")),
        line("2027-01", Event::Claimed, None),
    ];
    assert_eq!(
        decide(dt(2026, 12, 5, 9, 0), &schedule, &lines, &facts),
        already("2027-01", dt(2027, 2, 1, 9, 0))
    );
    assert_eq!(
        decide(dt(2026, 12, 5, 9, 0), &schedule, &lines, &facts),
        decide(dt(2027, 1, 20, 9, 0), &schedule, &lines, &facts)
    );
}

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
    // Before December's slot time the reason is November's claim and the next time, whatever
    // else is going on.
    let schedule = monthly(15, 9, 0);
    let lines = vec![outcome("2026-11", Outcome::Failed, Some("run-11"))];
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

// ── Refusals and kinds ───────────────────────────────────────────────────────────────────────

#[test]
fn an_unreadable_history_line_refuses_the_decision_and_names_the_file_and_line() {
    let unreadable = UnreadableHistory {
        file: PathBuf::from("/data/camerata/schedule-history/acme-shop.jsonl"),
        line_number: 2,
    };
    let lines = vec![outcome("2026-10", Outcome::Released, Some("run-10"))];
    let history = DueHistory {
        lines: &lines,
        unreadable: Some(unreadable.clone()),
    };
    let mut paused = monthly(1, 9, 0);
    paused.paused = true;
    for schedule in [monthly(1, 9, 0), paused] {
        let refused = due(
            dt(2026, 12, 1, 9, 0),
            &schedule,
            &history,
            &facts(dt(2026, 9, 15, 0, 0)),
        )
        .unwrap_err();
        assert_eq!(refused, DueRefused::UnreadableHistory(unreadable.clone()));
        assert_eq!(
            refused.to_string(),
            "Not decided: line 2 of the schedule history /data/camerata/schedule-history/acme-shop.jsonl cannot be read. It may have been a claim, so nothing is claimed for this project until that line is fixed."
        );
    }
}

#[test]
fn a_record_that_is_not_well_formed_is_refused_as_unreadable() {
    let schedule = monthly(29, 9, 0);
    let refused = due(
        dt(2026, 12, 1, 9, 0),
        &schedule,
        &DueHistory {
            lines: &[],
            unreadable: None,
        },
        &facts(dt(2026, 9, 15, 0, 0)),
    )
    .unwrap_err();
    assert_eq!(refused, DueRefused::ScheduleNotWellFormed);
    assert_eq!(refused.sentence(), UNREADABLE_SENTENCE);
}

#[test]
fn only_a_schedule_with_a_monthly_part_has_monthly_slots() {
    let release_only = ScheduleRecord {
        kind: RunKind::AfterEachRelease,
        release_tag_pattern: Some("v*".to_string()),
        ..monthly(1, 9, 0)
    };
    let both = ScheduleRecord {
        kind: RunKind::Both,
        ..release_only.clone()
    };
    let facts = facts(dt(2026, 11, 15, 0, 0));
    let now = dt(2026, 12, 1, 9, 0);
    assert_eq!(
        decide(now, &release_only, &[], &facts),
        Decision::NotDue(NotDue::NoMonthlySlot)
    );
    assert_eq!(
        decide(now, &both, &[], &facts),
        due_slot("2026-12", Trigger::Monthly, &[])
    );
}

#[test]
fn each_reason_has_its_sentence_and_its_next_time() {
    let next = Some(dt(2027, 1, 1, 9, 0));
    let table: Vec<(NotDue, &str, Option<NaiveDateTime>)> = vec![
        (NotDue::Paused, "Not due: the schedule is paused.", None),
        (
            NotDue::NoMonthlySlot,
            "Not due: this schedule runs after each release, and the release trigger is not available yet.",
            None,
        ),
        (
            NotDue::AlreadyClaimed {
                slot: month("2026-12"),
                next,
            },
            "Not due: the 2026-12 slot is already claimed.",
            next,
        ),
        (NotDue::Waiting, WAITING_SENTENCE, None),
        (
            NotDue::Unfinished {
                slot: Slot::Month(month("2026-11")),
                run_id: None,
            },
            "Not due: the scheduled run for 2026-11 did not finish. It is offered for resume.",
            None,
        ),
        (NotDue::NotYetTime { next }, "Not due yet.", next),
    ];
    for (reason, sentence, next) in table {
        assert_eq!(reason.sentence(), sentence, "{reason:?}");
        assert_eq!(reason.next(), next, "{reason:?}");
    }
}

#[test]
fn the_slot_time_is_the_day_and_time_in_that_month() {
    assert_eq!(
        slot_time(&monthly(28, 23, 59), month("2027-02")),
        dt(2027, 2, 28, 23, 59)
    );
    assert_eq!(
        slot_time(&monthly(1, 0, 0), month("2026-12")),
        dt(2026, 12, 1, 0, 0)
    );
}

// ── The sweep: at most one claim per slot ────────────────────────────────────────────────────

/// A small deterministic generator, so the sweep needs no new dependency and every run is the
/// same run.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// For generated lists of check times (mostly forward, sometimes set back as a clock correction
/// or a daylight saving change does), with runs that finish in every way and re-inspections
/// started by hand, no slot is ever claimed twice and no slot gets two first lines.
#[test]
fn for_any_list_of_check_times_each_slot_is_claimed_at_most_once() {
    let mut total_claims = 0;
    let mut total_catch_ups = 0;
    for seed in 0..200u64 {
        let mut rng = Lcg(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let schedule = monthly(
            1 + rng.below(28) as u32,
            rng.below(24) as u32,
            rng.below(60) as u32,
        );
        let start =
            dt(2026, 1, 1, 0, 0) + chrono::Duration::minutes(rng.below(60 * 24 * 60) as i64);
        let facts = facts(start);
        let mut lines: Vec<HistoryLine> = Vec::new();
        let mut now = start;
        let mut run_counter = 0;
        for _ in 0..120 {
            now = match rng.below(10) {
                // Set back up to two hours.
                0 => now - chrono::Duration::minutes(1 + rng.below(120) as i64),
                // A long gap: the machine was off for up to four months.
                1 => now + chrono::Duration::days(1 + rng.below(120) as i64),
                _ => now + chrono::Duration::minutes(1 + rng.below(60 * 24 * 12) as i64),
            };
            let decision = decide(now, &schedule, &lines, &facts);
            if let Decision::Due(d) = &decision {
                for slot in d.missed.iter().chain([&d.slot]) {
                    let slot = Slot::Month(*slot);
                    assert!(
                        lines.iter().all(|l| l.slot != slot),
                        "seed {seed}: {slot} was due but already has a line"
                    );
                }
                total_claims += 1;
                if d.trigger == Trigger::CatchUp {
                    total_catch_ups += 1;
                }
                record(&mut lines, &decision);
                // The run: sometimes it ends cleanly, sometimes it stops and the owner skips it.
                run_counter += 1;
                let run_id = format!("run-{run_counter}");
                let slot = d.slot.to_string();
                lines.push(outcome(&slot, Outcome::Running, Some(&run_id)));
                let ends: &[Outcome] = match rng.below(4) {
                    0 => &[Outcome::NothingChanged],
                    1 => &[Outcome::Failed, Outcome::Skipped],
                    2 => &[Outcome::WaitingForReview, Outcome::Dismissed],
                    _ => &[
                        Outcome::WaitingForReview,
                        Outcome::SignedOff,
                        Outcome::Released,
                    ],
                };
                for end in ends {
                    lines.push(outcome(&slot, *end, Some(&run_id)));
                }
            }
        }
        // A last check well after every other: every month whose slot time came after the
        // schedule began counting now has a line. No month was lost, even when the clock was set
        // back or the machine was off.
        let last = now.max(start) + chrono::Duration::days(400);
        let decision = decide(last, &schedule, &lines, &facts);
        record(&mut lines, &decision);
        let mut m = MonthSlot::of_date(start.date()).unwrap();
        while slot_time(&schedule, m) <= last {
            if slot_time(&schedule, m) > start {
                assert!(
                    lines.iter().any(|l| l.slot == Slot::Month(m)),
                    "seed {seed}: {m} was lost"
                );
            }
            m = next_month(m).unwrap();
        }
        let mut slots: Vec<&Slot> = lines.iter().map(|l| &l.slot).collect();
        slots.sort();
        slots.dedup();
        for slot in slots {
            let first_lines = lines
                .iter()
                .filter(|l| {
                    l.slot == *slot
                        && matches!(l.event, Event::Claimed | Event::Outcome(Outcome::Missed))
                })
                .count();
            assert_eq!(
                first_lines, 1,
                "seed {seed}: {slot} has {first_lines} first lines"
            );
            assert!(
                crate::schedule_history::first_refusal(&lines, slot).is_none(),
                "seed {seed}: {slot} broke the history's transitions"
            );
        }
    }
    // The sweep is not vacuous: it claimed many slots and caught up after gaps.
    assert!(total_claims > 1000, "{total_claims} claims");
    assert!(total_catch_ups > 50, "{total_catch_ups} catch-ups");
}

#[test]
fn the_facts_print_what_they_hold_but_the_liveness_function() {
    let shown = format!(
        "{:?}",
        DueFacts {
            reinspection_unreleased: true,
            ..facts(dt(2026, 12, 7, 10, 5))
        }
    );
    assert_eq!(
        shown,
        "DueFacts { counting_from: 2026-12-07T10:05:00, reinspection_unreleased: true, .. }"
    );
}
