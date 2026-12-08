//! The due decision when the clock moves (#492): set back an hour across the slot time, both
//! daylight saving changes and a clock corrected back a month. Helpers come from
//! `schedule_due_tests.rs`.

use super::tests::{
    already, claims_of, decide, dt, due_slot, facts, line, monthly, not_yet, outcome, walk,
};
use super::*;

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
