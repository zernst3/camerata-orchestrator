//! #856 story 3, review round 5: a run records whether any stage ran with model redaction off,
//! never clears it, and a process working on such a run (or on one with no record) masks the
//! text a model wrote even when its own switch is on.

use super::*;
use crate::onboard::redact::{
    forget_run_mark_for_test, mask_model_written, RedactionOffOnThisThread,
};

/// A line a model quoted from a raw file, whose wallet word was on the line above.
fn quoted_key_line() -> (String, String) {
    let key = camerata_secrets::fixtures::wallet_hex_key(530);
    (format!("const k = \"{key}\";"), key)
}

fn is_masked(text: &str, key: &str) -> bool {
    let shown = mask_model_written(text);
    !shown.contains(&key[2..]) && shown.contains("private signing material")
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_started_with_model_redaction_off_and_resumed_with_it_on_still_masks() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let (line, key) = quoted_key_line();
    let id = {
        let _off = RedactionOffOnThisThread::hold();
        let store = new_run(&repo);
        assert_eq!(store.record().raw_model_input, Some(true));
        store.run_id()
    };
    // A new process, switch on: nothing marks it until the run is opened.
    forget_run_mark_for_test();
    assert!(!is_masked(&line, &key), "precondition: not masked yet");
    let store = RunStore::open(&id).unwrap();
    assert_eq!(store.record().raw_model_input, Some(true));
    assert!(is_masked(&line, &key), "the resumed run is marked");
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_started_with_it_on_and_resumed_with_it_off_masks_and_stays_marked() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let (line, key) = quoted_key_line();
    let store = new_run(&repo);
    assert_eq!(store.record().raw_model_input, Some(false));
    let id = store.run_id();
    drop(store);
    forget_run_mark_for_test();
    {
        let _off = RedactionOffOnThisThread::hold();
        let store = RunStore::open(&id).unwrap();
        assert_eq!(store.record().raw_model_input, Some(true));
        assert!(is_masked(&line, &key), "masks while the switch is off");
    }
    // The mark is never cleared: a later resume with the switch on still masks.
    forget_run_mark_for_test();
    assert!(!is_masked(&line, &key), "precondition: a new process");
    let store = RunStore::open(&id).unwrap();
    assert_eq!(store.record().raw_model_input, Some(true));
    assert!(is_masked(&line, &key));
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_with_no_record_of_the_switch_masks() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let (line, key) = quoted_key_line();
    let store = new_run(&repo);
    let id = store.run_id();
    drop(store);
    let mut record = read_record(&id).unwrap();
    record.raw_model_input = None;
    std::fs::write(
        runs_dir().join(&id).join("run.json"),
        serde_json::to_vec(&record).unwrap(),
    )
    .unwrap();
    forget_run_mark_for_test();
    let store = RunStore::open(&id).unwrap();
    assert_eq!(
        store.record().raw_model_input,
        None,
        "no record is kept as none"
    );
    assert!(is_masked(&line, &key), "a run from before the mark masks");
}

/// The guard: a run every process of which had the switch on changes nothing.
#[test]
#[serial_test::serial(process_env)]
fn a_run_recorded_as_always_on_resumes_as_before() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let (line, key) = quoted_key_line();
    let store = new_run(&repo);
    let id = store.run_id();
    drop(store);
    forget_run_mark_for_test();
    let store = RunStore::open(&id).unwrap();
    assert_eq!(store.record().raw_model_input, Some(false));
    assert!(!is_masked(&line, &key));
    assert_eq!(mask_model_written(&line), line);
}

/// A refused attempt puts `run.json` back as it was found; the mark that attempt set is carried
/// over, so "never cleared" holds on every way out.
#[test]
#[serial_test::serial(process_env)]
fn a_refused_attempt_that_restores_the_record_keeps_the_mark_it_set() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    assert_eq!(store.record().raw_model_input, Some(false));
    let id = store.run_id();
    drop(store);
    {
        let _off = RedactionOffOnThisThread::hold();
        let store = RunStore::open(&id).unwrap();
        store.restore_run_json_as_opened_on_drop();
        assert_eq!(store.record().raw_model_input, Some(true));
    }
    let on_disk = read_record(&id).unwrap();
    assert_eq!(
        on_disk.raw_model_input,
        Some(true),
        "the restore put back the record as found and kept the mark"
    );
}

/// The guard: an attempt with the switch on, restored, leaves the record as found.
#[test]
#[serial_test::serial(process_env)]
fn a_refused_attempt_with_the_switch_on_restores_the_record_as_found() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    let id = store.run_id();
    drop(store);
    forget_run_mark_for_test();
    let store = RunStore::open(&id).unwrap();
    store.restore_run_json_as_opened_on_drop();
    drop(store);
    assert_eq!(read_record(&id).unwrap().raw_model_input, Some(false));
}
