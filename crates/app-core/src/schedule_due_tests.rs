//! Tests for the due decision (#492): the shared made-up data and the acceptance tables for a
//! slot due once, missed months and a paused schedule. Made-up data only. Every time is passed
//! in: no test reads the clock. The other topics have their own files beside this one: the
//! clock moving (`schedule_due_clock_tests.rs`), Waiting and Unfinished
//! (`schedule_due_held_tests.rs`), refusals and kinds (`schedule_due_refusal_tests.rs`) and the
//! sweep (`schedule_due_sweep_tests.rs`).

use chrono::{NaiveDate, NaiveDateTime, TimeZone, Utc};

use super::*;
use crate::inspection_schedule::{LocalTime, RunKind};

// ── Made-up data ─────────────────────────────────────────────────────────────────────────────

pub(super) fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

pub(super) fn month(text: &str) -> MonthSlot {
    MonthSlot::parse(text).unwrap()
}

pub(super) fn monthly(day: u32, hour: u32, minute: u32) -> ScheduleRecord {
    ScheduleRecord {
        kind: RunKind::Monthly,
        day,
        time: LocalTime::new(hour, minute).unwrap(),
        release_tag_pattern: None,
        paused: false,
    }
}

/// The UTC time a line is written. The decision never reads it.
pub(super) fn written() -> HistoryTime {
    HistoryTime::new(Utc.with_ymd_and_hms(2026, 11, 3, 9, 0, 0).unwrap())
}

pub(super) fn run(id: &str) -> RunId {
    RunId::new(id).unwrap()
}

pub(super) fn not_live(_: &RunId) -> RunLiveness {
    RunLiveness::NotLive
}

pub(super) fn live(_: &RunId) -> RunLiveness {
    RunLiveness::Live
}

/// Facts for a schedule saved at `counting_from`, nothing unreleased, no run live.
pub(super) fn facts(counting_from: NaiveDateTime) -> DueFacts<'static> {
    DueFacts {
        counting_from,
        reinspection_unreleased: false,
        run_liveness: &not_live,
    }
}

/// A line of `slot` recording `event`, with `run_id`.
pub(super) fn line(slot: &str, event: Event, run_id: Option<&str>) -> HistoryLine {
    HistoryLine {
        slot: Slot::Month(month(slot)),
        trigger: Trigger::Monthly,
        at: written(),
        run_id: run_id.map(run),
        event,
        reason: "Made up.".to_string(),
    }
}

pub(super) fn outcome(slot: &str, o: Outcome, run_id: Option<&str>) -> HistoryLine {
    line(slot, Event::Outcome(o), run_id)
}

pub(super) fn decide(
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

pub(super) fn due_slot(slot: &str, trigger: Trigger, missed: &[&str]) -> Decision {
    Decision::Due(Due {
        slot: month(slot),
        trigger,
        missed: missed.iter().map(|m| month(m)).collect(),
    })
}

pub(super) fn already(slot: &str, next: NaiveDateTime) -> Decision {
    Decision::NotDue(NotDue::AlreadyClaimed {
        slot: month(slot),
        next: Some(next),
    })
}

pub(super) fn not_yet(next: NaiveDateTime) -> Decision {
    Decision::NotDue(NotDue::NotYetTime { next: Some(next) })
}

/// Record a due decision the way the run-due command will: the Missed lines, then the claim.
pub(super) fn record(lines: &mut Vec<HistoryLine>, decision: &Decision) {
    if let Decision::Due(d) = decision {
        lines.extend(d.lines(written()));
    }
}

/// Walk `checks` in order over one history, recording every due decision, and compare each
/// decision with the table.
pub(super) fn walk(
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

pub(super) fn claims_of(lines: &[HistoryLine], slot: &str) -> usize {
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
            // Never due again. A stopped run of the slot is offered for resume instead of
            // "already claimed" (round 1 ruling); see `schedule_due_held_tests.rs`.
            let stopped = match event {
                Event::Claimed => false,
                Event::Outcome(Outcome::Running) => liveness(&run("run-1")) == RunLiveness::NotLive,
                Event::Outcome(o) => matches!(
                    o,
                    Outcome::Interrupted
                        | Outcome::Failed
                        | Outcome::StoppedAtSpendLimit
                        | Outcome::Stalled
                        | Outcome::Paused
                ),
            };
            let expected = if stopped {
                Decision::NotDue(NotDue::Unfinished {
                    slot: Slot::Month(month("2026-11")),
                    run_id: Some(run("run-1")),
                })
            } else {
                already("2026-11", dt(2026, 12, 1, 9, 0))
            };
            assert_eq!(
                decide(now, &schedule, &lines, &facts),
                expected,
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
