//! The recheck reads the run it puts back under the run's lock (#644): a write that lands between
//! the recheck's checks and its lock is neither checked against a stale record nor overwritten
//! when the recheck lets the run go.

use super::*;
use crate::run_store::{set_lock_hook, LockPoint};

const OTHER_NOTE: &str = "written by the other worker";

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_write_that_lands_before_the_recheck_takes_the_lock_is_kept() {
    let saved = saved_run(NORMAL).await;
    let before = read_record(&saved.run_id).unwrap();
    let mut once = true;
    let _hook = set_lock_hook(Box::new(move |point, dir| {
        if point != LockPoint::BeforeTake || !std::mem::take(&mut once) {
            return;
        }
        // Another worker's whole session on the run: lock, write, let go.
        let lock = crate::run_store::RunLock::acquire(dir).unwrap();
        let path = dir.join("run.json");
        let mut record: crate::run_store::RunRecord =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        record.notes.push(OTHER_NOTE.to_string());
        std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
        drop(lock);
    }));
    let llm = Counting::garbage();
    let result = recheck(&saved, ReaskFlag::Off, &llm).await;
    let refusal = result.as_ref().err().map(ToString::to_string);
    // Let the run go as a refused recheck does: without keeping its changes.
    drop(result);
    let on_disk = read_record(&saved.run_id).unwrap();
    assert!(
        on_disk.notes.iter().any(|n| n == OTHER_NOTE),
        "the other worker's write is not put back over: {:?}",
        on_disk.notes
    );
    assert_eq!(
        (on_disk.attempt, on_disk.status),
        (before.attempt, before.status),
        "the refused recheck put the run back as it found it under the lock"
    );
    assert_eq!(llm.calls(), 0);
    assert!(
        refusal
            .as_deref()
            .is_some_and(|m| m.contains("changed while the recheck was being prepared")),
        "the recheck was checked against the run as it was before the write, so it is refused: \
         {refusal:?}"
    );
}

/// The comparison that decides the refusal above (review round 1, nit 7): the recheck goes ahead
/// only on the record it checked. A record changed in any field refuses, and so does no record at
/// all (a run this process created has none as opened).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_recheck_goes_ahead_only_on_the_record_it_checked() {
    let saved = saved_run(NORMAL).await;
    let checked = read_record(&saved.run_id).unwrap();
    assert!(opened_as_checked(&checked, Some(&checked.clone())));
    let mut changed = checked.clone();
    changed.notes.push(OTHER_NOTE.to_string());
    assert!(
        !opened_as_checked(&checked, Some(&changed)),
        "a changed record refuses"
    );
    assert!(
        !opened_as_checked(&checked, None),
        "no record as opened refuses"
    );
}
