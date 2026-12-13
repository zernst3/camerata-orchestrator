//! Tests for `camerata schedule set | show | pause | resume` (#491), in process over a temp data
//! folder with made-up projects. The key check is a stand-in: no test runs the key reader.

use std::cell::Cell;

use camerata_api_types::limits::LimitKey;
use camerata_app_core::inspection_schedule::{Refusal, UNREADABLE_SENTENCE};
use camerata_server::inspections::{
    InspectionEntry, InspectionKind, InspectionStore, PackageRecord,
};
use camerata_server::project::ProjectStore;
use chrono::NaiveDate;
use serde_json::json;
use tempfile::TempDir;

use super::*;

/// 2026-12-08 10:00, local time.
fn now() -> NaiveDateTime {
    NaiveDate::from_ymd_opt(2026, 12, 8)
        .unwrap()
        .and_hms_opt(10, 0, 0)
        .unwrap()
}

/// What a project can be when a schedule is set.
#[derive(Clone, Copy)]
struct Seed {
    released: bool,
    spend: Option<u64>,
}

const READY: Seed = Seed {
    released: true,
    spend: Some(250),
};

/// A data folder with one project, `proj-1` ("Acme shop"), seeded as `seed` says.
fn data(seed: Seed) -> (TempDir, ScheduleDirs, String) {
    let tmp = TempDir::new().unwrap();
    let camerata = tmp.path().join("camerata");
    std::fs::create_dir_all(&camerata).unwrap();
    let projects = ProjectStore::load_or_new(camerata.join("projects.json"));
    let project = projects
        .create("Acme shop", vec!["acme/shop".to_string()])
        .unwrap();
    if let Some(dollars) = seed.spend {
        set_spend_raw(&projects, &project.id, json!(dollars));
    }
    let inspections = InspectionStore::at(camerata.join("inspections"));
    inspections.append(entry(&project.id)).unwrap();
    if seed.released {
        inspections
            .set_package(
                &project.id,
                PackageRecord {
                    generated_at: "2026-11-30T10:00:00Z".to_string(),
                    zip_sha256: "0".repeat(64),
                    manifest_json: json!({}),
                },
            )
            .unwrap();
    }
    (tmp, ScheduleDirs { camerata }, project.id)
}

fn set_spend_raw(projects: &ProjectStore, id: &str, raw: serde_json::Value) {
    projects
        .update(id, |p| {
            p.limits.run.insert(
                LimitKey::ScheduledInspectionSpendDollars.id().to_string(),
                raw,
            );
        })
        .unwrap();
}

fn entry(project: &str) -> InspectionEntry {
    let report = serde_json::from_value(json!({
        "repos": ["acme/shop"],
        "files_scanned": 1,
        "findings": [],
        "proposed_rules": [],
        "gated": false,
        "message": null,
    }))
    .unwrap();
    InspectionEntry::from_report(project, report, InspectionKind::Full)
}

fn monthly(project: &str, day: u32, time: &str) -> SetArgs {
    SetArgs {
        project: project.to_string(),
        run: RunKind::Monthly,
        day,
        time: time.to_string(),
        release_tag_pattern: None,
    }
}

fn schedule_file(dirs: &ScheduleDirs, project: &str) -> PathBuf {
    ScheduleStore::at(dirs.camerata.join(camerata_server::schedules::DIR_NAME)).file_for(project)
}

async fn pass() -> KeyCheck {
    KeyCheck::Pass
}

fn refused_with(out: &Outcome, sentence: &str) {
    assert!(out.refused, "{out:?}");
    assert_eq!(out.stdout, "", "{out:?}");
    assert_eq!(out.stderr.lines().next(), Some(sentence), "{out:?}");
}

// ── set ─────────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn set_saves_and_prints_the_schedule_and_its_next_due_time() {
    let (_tmp, dirs, id) = data(READY);
    let out = set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    assert!(!out.refused, "{out:?}");
    assert_eq!(
        out.stdout,
        "Saved. Monthly on day 3 at 09:00. Next: 2027-01-03 09:00.\n"
    );
    assert_eq!(out.stderr, "");
    assert!(schedule_file(&dirs, &id).exists());
}

#[tokio::test]
async fn set_on_a_day_still_ahead_this_month_is_due_this_month() {
    let (_tmp, dirs, id) = data(READY);
    let out = set(&dirs, monthly(&id, 20, "18:30"), now(), pass).await;
    assert_eq!(
        out.stdout,
        "Saved. Monthly on day 20 at 18:30. Next: 2026-12-20 18:30.\n"
    );
}

/// Each refusal shows its sentence and writes nothing. The key check is never run for a refusal
/// that comes before it.
#[tokio::test]
async fn every_refusal_before_the_key_check_writes_nothing_and_runs_no_key_check() {
    let cases: Vec<(Seed, SetArgs, &str)> = vec![
        (
            Seed {
                released: false,
                spend: Some(250),
            },
            monthly("proj-1", 3, "09:00"),
            Refusal::NoReleasedInspection.sentence(),
        ),
        (
            READY,
            SetArgs {
                run: RunKind::AfterEachRelease,
                release_tag_pattern: Some("v*".to_string()),
                ..monthly("proj-1", 3, "09:00")
            },
            Refusal::ReleaseTriggerNotAvailable.sentence(),
        ),
        (
            READY,
            SetArgs {
                run: RunKind::Both,
                release_tag_pattern: Some("v*".to_string()),
                ..monthly("proj-1", 3, "09:00")
            },
            Refusal::ReleaseTriggerNotAvailable.sentence(),
        ),
        (
            READY,
            monthly("proj-1", 0, "09:00"),
            Refusal::DayOutOfRange.sentence(),
        ),
        (
            READY,
            monthly("proj-1", 29, "09:00"),
            Refusal::DayOutOfRange.sentence(),
        ),
        (
            Seed {
                released: true,
                spend: None,
            },
            monthly("proj-1", 3, "09:00"),
            Refusal::SpendLimitNotSet.sentence(),
        ),
        (READY, monthly("proj-1", 3, "9:00"), TIME_REFUSAL),
        (READY, monthly("proj-1", 3, "24:00"), TIME_REFUSAL),
        (READY, monthly("proj-1", 3, "nine"), TIME_REFUSAL),
    ];
    for (seed, args, sentence) in cases {
        let (_tmp, dirs, id) = data(seed);
        assert_eq!(id, "proj-1");
        let ran = Cell::new(false);
        let out = set(&dirs, args.clone(), now(), || {
            ran.set(true);
            pass()
        })
        .await;
        refused_with(&out, sentence);
        assert!(!ran.get(), "the key check ran for {args:?}");
        assert!(!schedule_file(&dirs, &id).exists(), "{args:?}");
        assert!(
            !dirs.camerata.join("schedules").exists(),
            "a refused save created the folder: {args:?}"
        );
    }
}

#[tokio::test]
async fn each_failing_key_check_refuses_with_its_sentence_and_writes_nothing() {
    for (check, refusal) in [
        (KeyCheck::PromptNeeded, Refusal::KeyNeedsPrompt),
        (KeyCheck::NoKeyStored, Refusal::NoKeyStored),
        (KeyCheck::ReaderNotInstalled, Refusal::KeyReaderNotInstalled),
    ] {
        let (_tmp, dirs, id) = data(READY);
        let out = set(
            &dirs,
            monthly(&id, 3, "09:00"),
            now(),
            || async move { check },
        )
        .await;
        refused_with(&out, refusal.sentence());
        assert!(!schedule_file(&dirs, &id).exists());
    }
}

#[tokio::test]
async fn an_unknown_project_is_refused_and_the_known_ones_are_named() {
    let (_tmp, dirs, _id) = data(READY);
    let ran = Cell::new(false);
    let out = set(&dirs, monthly("acme-nope", 3, "09:00"), now(), || {
        ran.set(true);
        pass()
    })
    .await;
    refused_with(
        &out,
        "Not saved: no project has the id acme-nope. Use one of these project ids: proj-1 (Acme shop).",
    );
    assert!(!ran.get());
    assert!(!dirs.camerata.join("schedules").exists());
}

#[tokio::test]
async fn an_unknown_project_with_no_projects_at_all_says_so() {
    let tmp = TempDir::new().unwrap();
    let dirs = ScheduleDirs {
        camerata: tmp.path().join("camerata"),
    };
    let out = set(&dirs, monthly("proj-1", 3, "09:00"), now(), pass).await;
    refused_with(
        &out,
        "Not saved: no project has the id proj-1. Create the project in the app first.",
    );
}

/// Saved limits that cannot be read are no limit: the save is refused and the note says which
/// setting to fix.
#[tokio::test]
async fn unreadable_saved_limits_refuse_and_name_the_setting() {
    let (_tmp, dirs, id) = data(READY);
    let projects = ProjectStore::load_or_new(dirs.camerata.join("projects.json"));
    set_spend_raw(&projects, &id, json!("lots"));
    let out = set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    refused_with(&out, Refusal::SpendLimitNotSet.sentence());
    let note = out.stderr.lines().nth(1).unwrap();
    assert!(note.starts_with("Note: "), "{note}");
    assert!(note.contains("Scheduled inspection spend limit"), "{note}");
    assert!(!schedule_file(&dirs, &id).exists());
}

/// The PO flow: the stored file holds no limit, no spend figure and nothing key-shaped.
#[tokio::test]
async fn the_stored_file_holds_no_limit_and_no_key() {
    let (_tmp, dirs, id) = data(READY);
    let out = set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    assert!(!out.refused, "{out:?}");
    let text = std::fs::read_to_string(schedule_file(&dirs, &id)).unwrap();
    for absent in ["limit", "spend", "250", "key", "sk-", "model", "rule"] {
        assert!(!text.contains(absent), "{absent} is in {text}");
    }
}

#[tokio::test]
async fn setting_a_paused_schedule_again_keeps_it_paused() {
    let (_tmp, dirs, id) = data(READY);
    set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    pause(&dirs, &id, now()).await;
    let out = set(&dirs, monthly(&id, 5, "07:15"), now(), pass).await;
    assert_eq!(
        out.stdout,
        format!("Saved. Monthly on day 5 at 07:15. {PAUSED}\n")
    );
}

#[tokio::test]
async fn setting_again_replaces_an_unreadable_file() {
    let (_tmp, dirs, id) = data(READY);
    let file = schedule_file(&dirs, &id);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "not json").unwrap();
    let out = set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    assert!(!out.refused, "{out:?}");
    assert!(show(&dirs, &id, now()).await.stdout.starts_with("Monthly"));
}

#[tokio::test]
async fn a_write_failure_is_refused_with_a_sentence() {
    let (_tmp, dirs, id) = data(READY);
    // The schedule folder's place is taken by a file, so it cannot be created.
    std::fs::write(dirs.camerata.join("schedules"), "x").unwrap();
    let out = set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    assert!(out.refused);
    assert!(
        out.stderr
            .starts_with("Not saved: the schedule file could not be written ("),
        "{}",
        out.stderr
    );
    assert!(
        out.stderr
            .contains("Check that the data folder can be written to, then try again."),
        "{}",
        out.stderr
    );
}

// ── show ────────────────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn show_with_no_schedule_prints_the_panel_sentence_and_the_limit() {
    let (_tmp, dirs, id) = data(READY);
    let out = show(&dirs, &id, now()).await;
    assert!(!out.refused);
    assert_eq!(
        out.stdout,
        format!("{NO_SCHEDULE}\nSpend limit per run: 250 US dollars.\n")
    );
}

#[tokio::test]
async fn show_prints_the_schedule_its_next_due_time_and_the_limit() {
    let (_tmp, dirs, id) = data(READY);
    set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    let out = show(&dirs, &id, now()).await;
    assert_eq!(
        out.stdout,
        "Monthly on day 3 at 09:00. Next: 2027-01-03 09:00.\nSpend limit per run: 250 US dollars.\n"
    );
    assert_eq!(out.stderr, "");
}

#[tokio::test]
async fn show_says_when_the_limit_is_not_set_and_where_to_set_it() {
    let (_tmp, dirs, id) = data(Seed {
        released: true,
        spend: None,
    });
    let out = show(&dirs, &id, now()).await;
    assert_eq!(
        out.stdout.lines().nth(1),
        Some(
            "Spend limit per run: not set. Scheduled inspections do not run until it is set in \
             Settings, This project, Limits."
        )
    );
}

#[tokio::test]
async fn show_of_a_paused_schedule_prints_paused_and_no_next_due_time() {
    let (_tmp, dirs, id) = data(READY);
    set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    pause(&dirs, &id, now()).await;
    let out = show(&dirs, &id, now()).await;
    let first = out.stdout.lines().next().unwrap();
    assert_eq!(first, format!("Monthly on day 3 at 09:00. {PAUSED}"));
    assert!(!out.stdout.contains("Next:"), "{}", out.stdout);
}

#[tokio::test]
async fn show_reports_an_unreadable_file_as_no_schedule() {
    let (_tmp, dirs, id) = data(READY);
    let file = schedule_file(&dirs, &id);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{\"version\":1,\"schedule\":{\"day\":40}}").unwrap();
    let out = show(&dirs, &id, now()).await;
    assert!(!out.refused);
    assert_eq!(out.stdout.lines().next(), Some(UNREADABLE_SENTENCE));
    assert!(!out.stdout.contains("Next:"), "{}", out.stdout);
}

#[tokio::test]
async fn show_of_an_unknown_project_prints_only_the_schedule_state() {
    let (_tmp, dirs, _id) = data(READY);
    let out = show(&dirs, "acme-other", now()).await;
    assert_eq!(out.stdout, format!("{NO_SCHEDULE}\n"));
}

// ── pause and resume ────────────────────────────────────────────────────────────────────────

#[tokio::test]
async fn pause_then_resume_round_trips() {
    let (_tmp, dirs, id) = data(READY);
    set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    let paused = pause(&dirs, &id, now()).await;
    assert!(!paused.refused, "{paused:?}");
    assert_eq!(
        paused.stdout,
        format!("Monthly on day 3 at 09:00. {PAUSED}\n")
    );
    let resumed = resume(&dirs, &id, now(), pass).await;
    assert!(!resumed.refused, "{resumed:?}");
    assert_eq!(
        resumed.stdout,
        "Resumed. Monthly on day 3 at 09:00. Next: 2027-01-03 09:00.\n"
    );
}

#[tokio::test]
async fn pause_and_resume_without_a_schedule_are_refused() {
    let (_tmp, dirs, id) = data(READY);
    refused_with(&pause(&dirs, &id, now()).await, NOT_PAUSED_NO_SCHEDULE);
    let ran = Cell::new(false);
    let out = resume(&dirs, &id, now(), || {
        ran.set(true);
        pass()
    })
    .await;
    refused_with(&out, NOT_RESUMED_NO_SCHEDULE);
    assert!(!ran.get(), "no schedule: the key check is not run");
}

#[tokio::test]
async fn pause_and_resume_of_an_unreadable_file_are_refused_and_leave_it() {
    let (_tmp, dirs, id) = data(READY);
    let file = schedule_file(&dirs, &id);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "not json").unwrap();
    refused_with(&pause(&dirs, &id, now()).await, UNREADABLE_SENTENCE);
    refused_with(&resume(&dirs, &id, now(), pass).await, UNREADABLE_SENTENCE);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "not json");
}

/// PO ruling 2 (2026-12-07): a refused resume shows the "Not saved: ..." sentences.
#[tokio::test]
async fn a_resume_is_refused_for_each_failing_key_check_and_stays_paused() {
    let (_tmp, dirs, id) = data(READY);
    set(&dirs, monthly(&id, 3, "09:00"), now(), pass).await;
    pause(&dirs, &id, now()).await;
    let before = std::fs::read(schedule_file(&dirs, &id)).unwrap();
    for (check, refusal) in [
        (KeyCheck::PromptNeeded, Refusal::KeyNeedsPrompt),
        (KeyCheck::NoKeyStored, Refusal::NoKeyStored),
        (KeyCheck::ReaderNotInstalled, Refusal::KeyReaderNotInstalled),
    ] {
        let out = resume(&dirs, &id, now(), || async move { check }).await;
        refused_with(&out, refusal.sentence());
        assert_eq!(std::fs::read(schedule_file(&dirs, &id)).unwrap(), before);
    }
}

// ── the summary line ────────────────────────────────────────────────────────────────────────

fn record(kind: RunKind, pattern: Option<&str>, paused: bool) -> ScheduleRecord {
    ScheduleRecord {
        kind,
        day: 3,
        time: LocalTime::new(9, 0).unwrap(),
        release_tag_pattern: pattern.map(str::to_string),
        paused,
    }
}

#[test]
fn the_summary_names_each_run_kind() {
    assert_eq!(
        summary(&record(RunKind::Monthly, None, false), now()),
        "Monthly on day 3 at 09:00. Next: 2027-01-03 09:00."
    );
    // The release kinds cannot be saved until #498; a file written by hand still reads plainly.
    assert_eq!(
        summary(&record(RunKind::AfterEachRelease, Some("v*"), false), now()),
        "After each release matching v*."
    );
    assert_eq!(
        summary(&record(RunKind::Both, Some("v*"), false), now()),
        "Monthly on day 3 at 09:00 and after each release matching v*. Next: 2027-01-03 09:00."
    );
    assert_eq!(
        summary(&record(RunKind::Both, Some("v*"), true), now()),
        format!("Monthly on day 3 at 09:00 and after each release matching v*. {PAUSED}")
    );
}

#[test]
fn the_spend_line_names_each_state() {
    assert_eq!(
        spend_line(&SpendLimit::Set(250)),
        "Spend limit per run: 250 US dollars."
    );
    assert!(spend_line(&SpendLimit::NotSet).starts_with("Spend limit per run: not set."));
    let why = camerata_api_types::limits::SavedLimits {
        run: [(
            LimitKey::ScheduledInspectionSpendDollars.id().to_string(),
            json!("lots"),
        )]
        .into_iter()
        .collect(),
        ..Default::default()
    }
    .resolve()
    .unwrap_err();
    let line = spend_line(&SpendLimit::Unreadable(why.clone()));
    assert_eq!(
        line,
        format!("Spend limit per run: cannot be read. {}", why.sentence)
    );
}
