//! Refusals and kinds in the due decision (#492): an unreadable history line, a record that is
//! not well formed, the schedule kinds, the sentences and the slot time. Helpers come from
//! `schedule_due_tests.rs`.

use super::tests::{decide, dt, due_slot, facts, month, monthly, outcome};
use super::*;
use crate::inspection_schedule::RunKind;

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
