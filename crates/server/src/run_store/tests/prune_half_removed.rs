//! #1011 (and the cleanup item of #1000): a saved-run cleanup whose folder removal stops part way.
//!
//! A project delete renames `run.json` to [`super::DELETING_RECORD_FILE`] under the run's lock
//! before it removes a run folder (PR 963), so a delete that stops halfway leaves a folder the next
//! delete still finds by its marked record. The cleanup removed `run.json` outright and ignored a
//! failed folder removal: what was left had no record, so no delete, cleanup or list could find it,
//! and the cleanup reported the run removed. A failed removal is forced through the
//! `purge::FAIL_FOLDER_REMOVAL` seam (a folder that cannot be removed part way, for every user,
//! root included).

use std::path::Path;

use super::{make_run, prune_runs_report_in, RunStatus, DELETING_RECORD_FILE};
use crate::client_source::purge::FAIL_FOLDER_REMOVAL;

fn fail_folder_removal_once(run_dir: &Path) {
    FAIL_FOLDER_REMOVAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(run_dir.to_path_buf());
}

#[test]
fn a_cleanup_that_cannot_remove_a_run_folder_reports_it_and_the_next_cleanup_removes_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("runs");
    for id in ["20261003", "20261002", "20261001"] {
        make_run(&root, id, "p", "c0", RunStatus::Complete);
    }
    let half = root.join("20261001");
    fail_folder_removal_once(&half);

    let first = prune_runs_report_in(&root, "p", 2, None);

    assert!(
        first.failed.iter().any(|(id, _)| id == "20261001"),
        "the run whose folder could not be removed reads failed: {first:?}"
    );
    assert!(
        !first.deleted.contains(&"20261001".to_string()),
        "and is not reported removed: {first:?}"
    );
    assert!(
        half.join(DELETING_RECORD_FILE).is_file(),
        "what is left keeps its record, marked, so it can be found"
    );
    assert!(
        !half.join("run.json").exists(),
        "nothing can open or list it"
    );

    let second = prune_runs_report_in(&root, "p", 2, None);

    assert!(
        !half.exists(),
        "the next cleanup removes the rest: {second:?}"
    );
    assert_eq!(second.deleted, ["20261001"]);
    assert!(second.failed.is_empty(), "{second:?}");
    assert!(root.join("20261002").exists() && root.join("20261003").exists());
}
