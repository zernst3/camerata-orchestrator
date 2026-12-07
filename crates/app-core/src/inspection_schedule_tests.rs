//! Tests for the schedule record (#491). Made-up data only; every clock value is passed in.

use super::*;
use chrono::NaiveDate;

fn dt(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> NaiveDateTime {
    NaiveDate::from_ymd_opt(y, mo, d)
        .unwrap()
        .and_hms_opt(h, mi, 0)
        .unwrap()
}

fn nine() -> LocalTime {
    LocalTime::new(9, 0).unwrap()
}

fn monthly(day: u32) -> ScheduleInput {
    ScheduleInput {
        kind: RunKind::Monthly,
        day,
        time: nine(),
        release_tag_pattern: None,
    }
}

fn all_good() -> SaveFacts {
    SaveFacts {
        has_released_inspection: true,
        spend_limit_set: true,
        key_check: KeyCheck::Pass,
    }
}

fn saved(day: u32) -> ScheduleRecord {
    validate_save(&monthly(day), &all_good()).unwrap()
}

// ── One test per refusal sentence ─────────────────────────────────────────────

#[test]
fn no_released_inspection_is_refused_with_its_sentence() {
    let facts = SaveFacts {
        has_released_inspection: false,
        ..all_good()
    };
    let refusal = validate_save(&monthly(3), &facts).unwrap_err();
    assert_eq!(refusal, Refusal::NoReleasedInspection);
    assert_eq!(
        refusal.sentence(),
        "A schedule needs a released inspection first. Release this project's inspection, then set the schedule."
    );
}

#[test]
fn a_day_out_of_range_is_refused_with_its_sentence() {
    let refusal = validate_save(&monthly(29), &all_good()).unwrap_err();
    assert_eq!(refusal, Refusal::DayOutOfRange);
    assert_eq!(refusal.sentence(), "Not saved: pick a day from 1 to 28.");
}

#[test]
fn no_spend_limit_is_refused_with_its_sentence() {
    let facts = SaveFacts {
        spend_limit_set: false,
        ..all_good()
    };
    let refusal = validate_save(&monthly(3), &facts).unwrap_err();
    assert_eq!(refusal, Refusal::SpendLimitNotSet);
    assert_eq!(
        refusal.sentence(),
        "Not saved: set the scheduled inspection spend limit first."
    );
}

#[test]
fn a_key_that_needs_a_prompt_is_refused_with_its_sentence() {
    let facts = SaveFacts {
        key_check: KeyCheck::PromptNeeded,
        ..all_good()
    };
    let refusal = validate_save(&monthly(3), &facts).unwrap_err();
    assert_eq!(refusal, Refusal::KeyNeedsPrompt);
    assert_eq!(
        refusal.sentence(),
        "Not saved: Camerata cannot read its API key without a keychain prompt."
    );
}

#[test]
fn no_stored_key_is_refused_with_its_sentence() {
    let facts = SaveFacts {
        key_check: KeyCheck::NoKeyStored,
        ..all_good()
    };
    let refusal = validate_save(&monthly(3), &facts).unwrap_err();
    assert_eq!(refusal, Refusal::NoKeyStored);
    assert_eq!(refusal.sentence(), "Not saved: no API key is stored.");
}

#[test]
fn a_missing_key_reader_is_refused_with_its_provisional_sentence() {
    // The flow gives #505's row sentence but no save sentence for this case. The refusal itself
    // is not in doubt (fail closed); the wording is raised as an open point on the PR.
    let facts = SaveFacts {
        key_check: KeyCheck::ReaderNotInstalled,
        ..all_good()
    };
    let refusal = validate_save(&monthly(3), &facts).unwrap_err();
    assert_eq!(refusal, Refusal::KeyReaderNotInstalled);
    assert_eq!(
        refusal.sentence(),
        "Not saved: the key reader is not installed at its stable path."
    );
}

#[test]
fn after_each_release_is_refused_with_its_sentence() {
    let input = ScheduleInput {
        kind: RunKind::AfterEachRelease,
        release_tag_pattern: Some("v*".to_string()),
        ..monthly(3)
    };
    let refusal = validate_save(&input, &all_good()).unwrap_err();
    assert_eq!(refusal, Refusal::ReleaseTriggerNotAvailable);
    assert_eq!(
        refusal.sentence(),
        "Not saved: the release trigger is not available yet."
    );
}

#[test]
fn both_is_refused_as_the_release_trigger_is_not_available() {
    let input = ScheduleInput {
        kind: RunKind::Both,
        release_tag_pattern: Some("v*".to_string()),
        ..monthly(3)
    };
    assert_eq!(
        validate_save(&input, &all_good()),
        Err(Refusal::ReleaseTriggerNotAvailable)
    );
}

#[test]
fn every_refusal_is_displayed_as_its_sentence() {
    for r in [
        Refusal::NoReleasedInspection,
        Refusal::ReleaseTriggerNotAvailable,
        Refusal::DayOutOfRange,
        Refusal::SpendLimitNotSet,
        Refusal::KeyNeedsPrompt,
        Refusal::NoKeyStored,
        Refusal::KeyReaderNotInstalled,
    ] {
        assert_eq!(r.to_string(), r.sentence());
        assert!(!r.sentence().contains('\u{2014}'), "no em dash: {r:?}");
    }
}

#[test]
fn the_unreadable_sentence_is_word_for_word() {
    assert_eq!(
        UNREADABLE_SENTENCE,
        "The saved schedule could not be read. It is treated as no schedule. Set it again."
    );
}

// ── Order: the first failing check is the one reported ─────────────────────────

#[test]
fn checks_run_in_the_documented_order() {
    let nothing = SaveFacts {
        has_released_inspection: false,
        spend_limit_set: false,
        key_check: KeyCheck::PromptNeeded,
    };
    let bad_release = ScheduleInput {
        kind: RunKind::Both,
        day: 31,
        ..monthly(3)
    };
    assert_eq!(
        validate_save(&bad_release, &nothing),
        Err(Refusal::NoReleasedInspection)
    );
    let released = SaveFacts {
        has_released_inspection: true,
        ..nothing
    };
    assert_eq!(
        validate_save(&bad_release, &released),
        Err(Refusal::ReleaseTriggerNotAvailable)
    );
    assert_eq!(
        validate_save(&monthly(31), &released),
        Err(Refusal::DayOutOfRange)
    );
    assert_eq!(
        validate_save(&monthly(3), &released),
        Err(Refusal::SpendLimitNotSet)
    );
    let limited = SaveFacts {
        spend_limit_set: true,
        ..released
    };
    assert_eq!(
        validate_save(&monthly(3), &limited),
        Err(Refusal::KeyNeedsPrompt)
    );
}

// ── Day bounds ────────────────────────────────────────────────────────────────

#[test]
fn days_zero_twenty_nine_and_thirty_one_are_refused() {
    for day in [0, 29, 31] {
        assert_eq!(
            validate_save(&monthly(day), &all_good()),
            Err(Refusal::DayOutOfRange),
            "day {day}"
        );
    }
}

#[test]
fn days_one_and_twenty_eight_are_accepted() {
    for day in [1, 28] {
        let record = validate_save(&monthly(day), &all_good()).unwrap();
        assert_eq!(record.day, day);
    }
}

// ── The saved record ──────────────────────────────────────────────────────────

#[test]
fn a_save_gives_the_exact_record() {
    let record = saved(3);
    assert_eq!(
        record,
        ScheduleRecord {
            kind: RunKind::Monthly,
            day: 3,
            time: nine(),
            release_tag_pattern: None,
            paused: false,
        }
    );
    assert!(record.is_well_formed());
}

#[test]
fn a_monthly_save_drops_a_stray_tag_pattern() {
    let input = ScheduleInput {
        release_tag_pattern: Some("v*".to_string()),
        ..monthly(3)
    };
    let record = validate_save(&input, &all_good()).unwrap();
    assert_eq!(record.release_tag_pattern, None);
}

#[test]
fn run_kinds_know_their_triggers() {
    assert!(!RunKind::Monthly.uses_release_trigger());
    assert!(RunKind::AfterEachRelease.uses_release_trigger());
    assert!(RunKind::Both.uses_release_trigger());
    assert!(RunKind::Monthly.is_monthly());
    assert!(!RunKind::AfterEachRelease.is_monthly());
    assert!(RunKind::Both.is_monthly());
}

#[test]
fn well_formed_rejects_each_broken_shape() {
    let good = saved(3);
    assert!(good.is_well_formed());
    for day in [0, 29] {
        let r = ScheduleRecord {
            day,
            ..good.clone()
        };
        assert!(!r.is_well_formed(), "day {day}");
    }
    for day in [1, 28] {
        let r = ScheduleRecord {
            day,
            ..good.clone()
        };
        assert!(r.is_well_formed(), "day {day}");
    }
    let monthly_with_pattern = ScheduleRecord {
        release_tag_pattern: Some("v*".to_string()),
        ..good.clone()
    };
    assert!(!monthly_with_pattern.is_well_formed());
    let release_without_pattern = ScheduleRecord {
        kind: RunKind::AfterEachRelease,
        ..good.clone()
    };
    assert!(!release_without_pattern.is_well_formed());
    let release_blank_pattern = ScheduleRecord {
        kind: RunKind::Both,
        release_tag_pattern: Some("  ".to_string()),
        ..good.clone()
    };
    assert!(!release_blank_pattern.is_well_formed());
    let release_with_pattern = ScheduleRecord {
        kind: RunKind::Both,
        release_tag_pattern: Some("v*".to_string()),
        ..good
    };
    assert!(release_with_pattern.is_well_formed());
}

// ── Local time ────────────────────────────────────────────────────────────────

#[test]
fn local_time_bounds() {
    assert!(LocalTime::new(0, 0).is_some());
    assert!(LocalTime::new(23, 59).is_some());
    assert!(LocalTime::new(24, 0).is_none());
    assert!(LocalTime::new(23, 60).is_none());
    let t = LocalTime::new(7, 45).unwrap();
    assert_eq!((t.hour(), t.minute()), (7, 45));
}

#[test]
fn local_time_parses_exactly_hh_mm() {
    assert_eq!(LocalTime::parse("09:00"), LocalTime::new(9, 0));
    assert_eq!(LocalTime::parse("23:59"), LocalTime::new(23, 59));
    assert_eq!(LocalTime::parse("00:00"), LocalTime::new(0, 0));
    for bad in [
        "9:00", "09:0", "0900", "24:00", "12:60", "", "ab:cd", " 9:00", "09:00 ", "+9:00", "09:+5",
        "09-00", "099:00",
    ] {
        assert_eq!(LocalTime::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn local_time_displays_and_serializes_as_hh_mm() {
    let t = LocalTime::new(7, 5).unwrap();
    assert_eq!(t.to_string(), "07:05");
    assert_eq!(serde_json::to_string(&t).unwrap(), "\"07:05\"");
    assert_eq!(serde_json::from_str::<LocalTime>("\"07:05\"").unwrap(), t);
    assert!(serde_json::from_str::<LocalTime>("\"25:00\"").is_err());
}

// ── The record's keys are a closed set ────────────────────────────────────────

#[test]
fn the_record_serializes_exactly_the_allowed_keys() {
    let value = serde_json::to_value(saved(3)).unwrap();
    let mut keys: Vec<&str> = value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        ["day", "kind", "paused", "release_tag_pattern", "time"]
    );
    assert_eq!(value["kind"], "monthly");
    assert_eq!(value["time"], "09:00");
}

#[test]
fn an_unknown_key_fails_to_load() {
    let text = r#"{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false,"spend_limit":10}"#;
    assert!(serde_json::from_str::<ScheduleRecord>(text).is_err());
    let ok =
        r#"{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}"#;
    assert_eq!(
        serde_json::from_str::<ScheduleRecord>(ok).unwrap(),
        saved(3)
    );
}

// ── Resume and pause ──────────────────────────────────────────────────────────

#[test]
fn resume_is_refused_for_each_failing_key_check() {
    let paused = pause(&saved(3));
    for (check, refusal) in [
        (KeyCheck::PromptNeeded, Refusal::KeyNeedsPrompt),
        (KeyCheck::NoKeyStored, Refusal::NoKeyStored),
        (KeyCheck::ReaderNotInstalled, Refusal::KeyReaderNotInstalled),
    ] {
        assert_eq!(validate_resume(&paused, check), Err(refusal), "{check:?}");
    }
}

#[test]
fn resume_with_a_passing_key_clears_paused_only() {
    let paused = pause(&saved(3));
    assert!(paused.paused);
    let resumed = validate_resume(&paused, KeyCheck::Pass).unwrap();
    assert_eq!(resumed, saved(3));
}

#[test]
fn pause_sets_paused_and_keeps_the_rest() {
    let record = saved(17);
    let paused = pause(&record);
    assert_eq!(
        paused,
        ScheduleRecord {
            paused: true,
            ..record
        }
    );
    assert_eq!(pause(&paused), paused);
}

#[test]
fn check_key_passes_only_on_pass() {
    assert_eq!(check_key(KeyCheck::Pass), Ok(()));
    assert_eq!(
        check_key(KeyCheck::PromptNeeded),
        Err(Refusal::KeyNeedsPrompt)
    );
    assert_eq!(check_key(KeyCheck::NoKeyStored), Err(Refusal::NoKeyStored));
    assert_eq!(
        check_key(KeyCheck::ReaderNotInstalled),
        Err(Refusal::KeyReaderNotInstalled)
    );
}

// ── Next due time ─────────────────────────────────────────────────────────────

#[test]
fn the_monthly_string_is_the_routine_format() {
    let record = ScheduleRecord {
        time: LocalTime::new(7, 5).unwrap(),
        ..saved(3)
    };
    assert_eq!(monthly_schedule_string(&record), "monthly day 3 07:05");
}

#[test]
fn next_due_before_the_slot_is_this_month() {
    let record = saved(3);
    assert_eq!(
        next_due(&record, dt(2026, 12, 2, 23, 0)),
        Some(dt(2026, 12, 3, 9, 0))
    );
    assert_eq!(
        next_due(&record, dt(2026, 12, 3, 8, 59)),
        Some(dt(2026, 12, 3, 9, 0))
    );
}

#[test]
fn next_due_after_the_slot_is_next_month() {
    let record = saved(3);
    assert_eq!(
        next_due(&record, dt(2026, 12, 3, 9, 0)),
        Some(dt(2027, 1, 3, 9, 0))
    );
    assert_eq!(
        next_due(&record, dt(2026, 12, 20, 12, 0)),
        Some(dt(2027, 1, 3, 9, 0))
    );
}

#[test]
fn a_paused_schedule_has_no_next_due_time() {
    assert_eq!(next_due(&pause(&saved(3)), dt(2026, 12, 2, 0, 0)), None);
}

#[test]
fn a_release_only_schedule_has_no_monthly_next_due_time() {
    let record = ScheduleRecord {
        kind: RunKind::AfterEachRelease,
        release_tag_pattern: Some("v*".to_string()),
        ..saved(3)
    };
    assert_eq!(next_due(&record, dt(2026, 12, 2, 0, 0)), None);
    let both = ScheduleRecord {
        kind: RunKind::Both,
        ..record
    };
    assert_eq!(
        next_due(&both, dt(2026, 12, 2, 0, 0)),
        Some(dt(2026, 12, 3, 9, 0))
    );
}

#[test]
fn a_malformed_record_has_no_next_due_time() {
    let record = ScheduleRecord {
        day: 31,
        ..saved(3)
    };
    assert_eq!(next_due(&record, dt(2026, 12, 2, 0, 0)), None);
}
