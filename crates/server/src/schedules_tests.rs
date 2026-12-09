//! Tests for the schedule store (#491). Made-up data only; no test reads the real clock or the
//! real keychain.

use super::*;
use camerata_app_core::inspection_schedule::{next_due, LocalTime, RunKind};
use tempfile::TempDir;

const PROJECT: &str = "acme-shop";

fn monthly(day: u32) -> ScheduleInput {
    ScheduleInput {
        kind: RunKind::Monthly,
        day,
        time: LocalTime::new(9, 0).unwrap(),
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

fn store() -> (TempDir, ScheduleStore) {
    let tmp = TempDir::new().unwrap();
    let store = ScheduleStore::at(tmp.path().join(DIR_NAME));
    (tmp, store)
}

fn files_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|r| {
            r.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn write_raw(store: &ScheduleStore, project_id: &str, text: &str) {
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.file_for(project_id), text).unwrap();
}

/// Every refused case: the facts or input that cause it.
fn refused_cases() -> Vec<(ScheduleInput, SaveFacts, Refusal)> {
    vec![
        (
            monthly(3),
            SaveFacts {
                has_released_inspection: false,
                ..all_good()
            },
            Refusal::NoReleasedInspection,
        ),
        (
            ScheduleInput {
                kind: RunKind::AfterEachRelease,
                release_tag_pattern: Some("v*".to_string()),
                ..monthly(3)
            },
            all_good(),
            Refusal::ReleaseTriggerNotAvailable,
        ),
        (monthly(29), all_good(), Refusal::DayOutOfRange),
        (
            monthly(3),
            SaveFacts {
                spend_limit_set: false,
                ..all_good()
            },
            Refusal::SpendLimitNotSet,
        ),
        (
            monthly(3),
            SaveFacts {
                key_check: KeyCheck::PromptNeeded,
                ..all_good()
            },
            Refusal::KeyNeedsPrompt,
        ),
        (
            monthly(3),
            SaveFacts {
                key_check: KeyCheck::NoKeyStored,
                ..all_good()
            },
            Refusal::NoKeyStored,
        ),
        (
            monthly(3),
            SaveFacts {
                key_check: KeyCheck::ReaderNotInstalled,
                ..all_good()
            },
            Refusal::KeyReaderNotInstalled,
        ),
    ]
}

// ── Round trip and restart ────────────────────────────────────────────────────

#[tokio::test]
async fn a_saved_schedule_loads_back() {
    let (_tmp, store) = store();
    assert_eq!(store.load(PROJECT).await, StoredSchedule::None);
    let saved = store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    assert_eq!(saved.day, 3);
    assert!(!saved.paused);
    assert_eq!(store.load(PROJECT).await, StoredSchedule::Set(saved));
}

#[tokio::test]
async fn the_schedule_survives_a_restart() {
    let (_tmp, store) = store();
    let saved = store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    let reopened = ScheduleStore::at(store.dir().to_path_buf());
    assert_eq!(reopened.load(PROJECT).await, StoredSchedule::Set(saved));
}

#[tokio::test]
async fn a_save_replaces_the_schedule_and_leaves_no_temp_file() {
    let (_tmp, store) = store();
    store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    let second = store.save(PROJECT, monthly(17), all_good()).await.unwrap();
    assert_eq!(store.load(PROJECT).await, StoredSchedule::Set(second));
    assert_eq!(files_in(store.dir()), ["acme-shop.json"]);
}

#[tokio::test]
async fn projects_have_separate_files() {
    let (_tmp, store) = store();
    let a = store.save("a", monthly(3), all_good()).await.unwrap();
    let b = store.save("b", monthly(4), all_good()).await.unwrap();
    assert_eq!(store.load("a").await, StoredSchedule::Set(a));
    assert_eq!(store.load("b").await, StoredSchedule::Set(b));
    assert_eq!(files_in(store.dir()), ["a.json", "b.json"]);
}

#[test]
fn the_file_name_is_the_encoded_project_id() {
    let store = ScheduleStore::at(PathBuf::from("/data/camerata/schedules"));
    assert_eq!(
        store.file_for("acme/shop"),
        PathBuf::from("/data/camerata/schedules/acme%2Fshop.json")
    );
    assert_eq!(
        store.file_for(PROJECT),
        PathBuf::from("/data/camerata/schedules/acme-shop.json")
    );
}

#[test]
fn the_default_folder_is_schedules_under_the_camerata_folder() {
    assert_eq!(
        ScheduleStore::default_dir(),
        crate::app_dirs::camerata_dir().map(|d| d.join("schedules"))
    );
    assert_eq!(DIR_NAME, "schedules");
}

// ── A refused save writes nothing ─────────────────────────────────────────────

#[tokio::test]
async fn a_refused_save_writes_nothing() {
    for (input, facts, refusal) in refused_cases() {
        let (_tmp, store) = store();
        match store.save(PROJECT, input, facts).await {
            Err(ScheduleError::Refused(r)) => assert_eq!(r, refusal),
            other => panic!("expected {refusal:?}, got {other:?}"),
        }
        assert_eq!(store.load(PROJECT).await, StoredSchedule::None);
        assert!(files_in(store.dir()).is_empty(), "{refusal:?}");
    }
}

#[tokio::test]
async fn a_refused_save_keeps_the_existing_schedule_byte_for_byte() {
    for (input, facts, refusal) in refused_cases() {
        let (_tmp, store) = store();
        store.save(PROJECT, monthly(3), all_good()).await.unwrap();
        let before = std::fs::read(store.file_for(PROJECT)).unwrap();
        assert!(store.save(PROJECT, input, facts).await.is_err());
        assert_eq!(
            std::fs::read(store.file_for(PROJECT)).unwrap(),
            before,
            "{refusal:?}"
        );
    }
}

// ── The stored file's keys are a closed set ──────────────────────────────────

#[tokio::test]
async fn the_stored_file_holds_exactly_the_allowed_keys() {
    let (_tmp, store) = store();
    store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    let text = std::fs::read_to_string(store.file_for(PROJECT)).unwrap();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap();
    let keys = |v: &serde_json::Value| {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    assert_eq!(keys(&value), ["schedule", "version"]);
    assert_eq!(
        keys(&value["schedule"]),
        ["day", "kind", "paused", "release_tag_pattern", "time"]
    );
    assert_eq!(value["version"], 1);
    // No limit, no key-shaped value, no model and no rule.
    let lower = text.to_ascii_lowercase();
    for word in [
        "limit", "spend", "sk-", "api", "key", "secret", "token", "model", "rule",
    ] {
        assert!(!lower.contains(word), "{word:?} in {text}");
    }
}

#[tokio::test]
async fn an_unknown_key_fails_to_load() {
    let (_tmp, store) = store();
    let good = r#"{"version":1,"schedule":{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}}"#;
    write_raw(&store, PROJECT, good);
    assert!(matches!(store.load(PROJECT).await, StoredSchedule::Set(_)));
    for text in [
        r#"{"version":1,"schedule":{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false,"spend_limit":5}}"#,
        r#"{"version":1,"api_key":"x","schedule":{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}}"#,
    ] {
        write_raw(&store, PROJECT, text);
        assert_eq!(
            store.load(PROJECT).await,
            StoredSchedule::Unreadable,
            "{text}"
        );
    }
}

// ── A malformed file is unreadable and is not a schedule ─────────────────────

#[tokio::test]
async fn a_malformed_file_is_unreadable_and_not_a_schedule() {
    let (_tmp, store) = store();
    for text in [
        "not json",
        "",
        "{}",
        r#"{"version":2,"schedule":{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}}"#,
        r#"{"version":1,"schedule":{"kind":"monthly","day":31,"time":"09:00","release_tag_pattern":null,"paused":false}}"#,
        r#"{"version":1,"schedule":{"kind":"monthly","day":3,"time":"9am","release_tag_pattern":null,"paused":false}}"#,
        r#"{"version":1,"schedule":{"kind":"weekly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}}"#,
        r#"{"version":1,"schedule":{"kind":"after_each_release","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}}"#,
        r#"{"version":1,"schedule":{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null}}"#,
        r#"{"version":1}"#,
        r#"{"schedule":{"kind":"monthly","day":3,"time":"09:00","release_tag_pattern":null,"paused":false}}"#,
    ] {
        write_raw(&store, PROJECT, text);
        let stored = store.load(PROJECT).await;
        assert_eq!(stored, StoredSchedule::Unreadable, "{text}");
        assert_eq!(stored.schedule(), None);
        assert_eq!(stored.notice(), Some(UNREADABLE_SENTENCE));
        // Left in place so it keeps being reported.
        assert_eq!(
            std::fs::read_to_string(store.file_for(PROJECT)).unwrap(),
            text
        );
    }
}

#[tokio::test]
async fn an_absent_tag_pattern_reads_as_none() {
    // serde reads a missing `Option` key as `None`; the record is still well formed.
    let (_tmp, store) = store();
    write_raw(
        &store,
        PROJECT,
        r#"{"version":1,"schedule":{"kind":"monthly","day":3,"time":"09:00","paused":true}}"#,
    );
    let StoredSchedule::Set(record) = store.load(PROJECT).await else {
        panic!("expected a schedule");
    };
    assert_eq!(record.release_tag_pattern, None);
    assert!(record.paused);
}

#[tokio::test]
async fn a_file_that_cannot_be_read_is_unreadable() {
    let (_tmp, store) = store();
    std::fs::create_dir_all(store.file_for(PROJECT)).unwrap();
    assert_eq!(store.load(PROJECT).await, StoredSchedule::Unreadable);
}

#[tokio::test]
async fn setting_the_schedule_again_replaces_an_unreadable_file() {
    let (_tmp, store) = store();
    write_raw(&store, PROJECT, "not json");
    let saved = store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    assert!(!saved.paused);
    assert_eq!(store.load(PROJECT).await, StoredSchedule::Set(saved));
}

#[test]
fn stored_schedule_accessors() {
    let record =
        camerata_app_core::inspection_schedule::validate_save(&monthly(3), &all_good()).unwrap();
    let set = StoredSchedule::Set(record.clone());
    assert_eq!(set.schedule(), Some(&record));
    assert_eq!(set.notice(), None);
    assert_eq!(StoredSchedule::None.schedule(), None);
    assert_eq!(StoredSchedule::None.notice(), None);
}

// ── Pause and resume ──────────────────────────────────────────────────────────

#[tokio::test]
async fn pause_is_stored_and_a_paused_schedule_has_no_next_due() {
    let (_tmp, store) = store();
    store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    let paused = store.pause(PROJECT).await.unwrap();
    assert!(paused.paused);
    let loaded = store.load(PROJECT).await;
    assert_eq!(loaded, StoredSchedule::Set(paused.clone()));
    let now = chrono::NaiveDate::from_ymd_opt(2026, 12, 2)
        .unwrap()
        .and_hms_opt(8, 0, 0)
        .unwrap();
    assert_eq!(next_due(&paused, now), None);
}

#[tokio::test]
async fn editing_a_paused_schedule_keeps_it_paused() {
    let (_tmp, store) = store();
    store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    store.pause(PROJECT).await.unwrap();
    let edited = store.save(PROJECT, monthly(9), all_good()).await.unwrap();
    assert!(edited.paused);
    assert_eq!(edited.day, 9);
    assert_eq!(store.load(PROJECT).await, StoredSchedule::Set(edited));
}

#[tokio::test]
async fn resume_is_refused_for_each_failing_key_check_and_writes_nothing() {
    let (_tmp, store) = store();
    store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    store.pause(PROJECT).await.unwrap();
    let before = std::fs::read(store.file_for(PROJECT)).unwrap();
    for (check, refusal) in [
        (KeyCheck::PromptNeeded, Refusal::KeyNeedsPrompt),
        (KeyCheck::NoKeyStored, Refusal::NoKeyStored),
        (KeyCheck::ReaderNotInstalled, Refusal::KeyReaderNotInstalled),
    ] {
        match store.resume(PROJECT, check).await {
            Err(ScheduleError::Refused(r)) => assert_eq!(r, refusal),
            other => panic!("expected {refusal:?}, got {other:?}"),
        }
        assert_eq!(std::fs::read(store.file_for(PROJECT)).unwrap(), before);
    }
}

#[tokio::test]
async fn resume_with_a_passing_key_is_stored() {
    let (_tmp, store) = store();
    let saved = store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    store.pause(PROJECT).await.unwrap();
    let resumed = store.resume(PROJECT, KeyCheck::Pass).await.unwrap();
    assert_eq!(resumed, saved);
    assert_eq!(store.load(PROJECT).await, StoredSchedule::Set(saved));
}

#[tokio::test]
async fn pause_and_resume_need_a_schedule() {
    let (_tmp, store) = store();
    assert!(matches!(
        store.pause(PROJECT).await,
        Err(ScheduleError::NoSchedule)
    ));
    assert!(matches!(
        store.resume(PROJECT, KeyCheck::Pass).await,
        Err(ScheduleError::NoSchedule)
    ));
    assert!(files_in(store.dir()).is_empty());
}

#[tokio::test]
async fn pause_and_resume_of_an_unreadable_file_change_nothing() {
    let (_tmp, store) = store();
    write_raw(&store, PROJECT, "not json");
    assert!(matches!(
        store.pause(PROJECT).await,
        Err(ScheduleError::Unreadable)
    ));
    assert!(matches!(
        store.resume(PROJECT, KeyCheck::Pass).await,
        Err(ScheduleError::Unreadable)
    ));
    assert_eq!(
        std::fs::read_to_string(store.file_for(PROJECT)).unwrap(),
        "not json"
    );
}

#[test]
fn errors_display_their_sentences() {
    assert_eq!(
        ScheduleError::Refused(Refusal::DayOutOfRange).to_string(),
        "Not saved: pick a day from 1 to 28."
    );
    assert_eq!(
        ScheduleError::NoSchedule.to_string(),
        "This project has no schedule."
    );
    assert_eq!(ScheduleError::Unreadable.to_string(), UNREADABLE_SENTENCE);
    assert_eq!(
        ScheduleError::Io(std::io::Error::other("disk full")).to_string(),
        "The schedule could not be saved: disk full"
    );
}

#[tokio::test]
async fn a_write_failure_is_an_io_error() {
    let tmp = TempDir::new().unwrap();
    // The store's folder is a file, so it cannot be created.
    let blocker = tmp.path().join("blocked");
    std::fs::write(&blocker, "x").unwrap();
    let store = ScheduleStore::at(blocker.join(DIR_NAME));
    assert!(matches!(
        store.save(PROJECT, monthly(3), all_good()).await,
        Err(ScheduleError::Io(_))
    ));
}

/// The app and the command line both write schedules (PO ruling on #491, 2026-12-07): a change
/// holds an OS file lock, so a second process waits instead of losing the first one's write.
/// `flock` conflicts between two separate opens even inside one process, so the test holds it
/// through its own open of the same file.
#[tokio::test]
async fn a_change_waits_while_another_writer_holds_the_os_lock() {
    use fs2::FileExt;

    let (_tmp, store) = store();
    store.save(PROJECT, monthly(3), all_good()).await.unwrap();
    let lock_path = store.lock_file();
    assert_eq!(lock_path.parent(), store.dir().parent());
    assert!(
        !lock_path.starts_with(store.dir()),
        "the lock file stays out of the schedule folder"
    );
    let other = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .unwrap();
    other.lock_exclusive().unwrap();

    let pausing = {
        let store = store.clone();
        tokio::spawn(async move { store.pause(PROJECT).await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(
        !pausing.is_finished(),
        "the pause did not wait for the lock"
    );
    assert!(!store.load(PROJECT).await.schedule().unwrap().paused);

    FileExt::unlock(&other).unwrap();
    let paused = pausing.await.unwrap().unwrap();
    assert!(paused.paused);
    assert!(store.load(PROJECT).await.schedule().unwrap().paused);
}
