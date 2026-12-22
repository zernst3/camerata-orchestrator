//! #997 item 1: a saved run whose `run.json` cannot be read but that keeps a session list appeared
//! in no list: no project placed it (its record names no project or repositories that can be read)
//! and the list of runs outside every project read only runs it could read. Its Claude Code session
//! files (their prompts hold the client's source) could then be found and removed from the app by
//! nobody. It is now listed under the runs outside every project with a plain note, and its own
//! Delete source removes the sessions its list names.
//!
//! No `claude` is started: a session file is a plain file under the sandboxed Claude Code folder.

use super::delete_project_tests::put_run;
use super::outside_runs::{list_outside_runs, render_text, SessionFiles, RECORD_UNREADABLE_NOTE};
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{list_sessions, session_file, S1, S2};
use super::test_support::fixture;

const RUN: &str = "run-uuuuuuuuuuuu";

#[tokio::test]
async fn a_run_whose_record_cannot_be_read_is_listed_with_a_note_and_its_delete_source_works() {
    let fx = fixture();
    let run_json = put_run(&fx, RUN, None);
    let run_dir = list_sessions(&run_json, &[S1, S2]);
    let one = session_file(&fx, "one", S1);
    let two = session_file(&fx, "two", S2);
    std::fs::write(&run_json, "{ this record was cut short").unwrap();

    let runs = list_outside_runs(&fx.state);

    let row = runs.iter().find(|r| r.id == RUN);
    assert!(
        row.is_some(),
        "the run whose record cannot be read is listed: {runs:#?}"
    );
    let row = row.unwrap();
    assert_eq!(row.note.as_deref(), Some(RECORD_UNREADABLE_NOTE));
    assert_eq!(RECORD_UNREADABLE_NOTE, "The run record could not be read.");
    assert_eq!(
        row.session_files,
        SessionFiles::Listed {
            listed: 2,
            left: Some(2)
        }
    );
    assert!(row.can_delete_source, "Delete source is offered");
    assert!(
        !row.can_import,
        "a run that cannot be read has nothing to import"
    );
    assert!(
        render_text(&runs).contains("  The run record could not be read.\n"),
        "the command line prints the note too: {}",
        render_text(&runs)
    );

    let done = delete_run_sessions(&fx.state, RUN)
        .await
        .unwrap_or_else(|r| panic!("Delete source works on it: {r:?}"));

    assert_eq!(done.removed.files_removed, 2);
    assert!(
        !one.exists() && !two.exists(),
        "the session files are removed"
    );
    assert!(
        !crate::session_lists::run_list_path(&run_dir).exists(),
        "and then the list"
    );
    assert!(
        run_json.is_file(),
        "the record is left as it was: only the sessions go"
    );
}

/// A run whose record cannot be read and that keeps no session list has nothing on this machine
/// that Delete source would remove: it is not listed.
#[tokio::test]
async fn a_run_whose_record_cannot_be_read_and_that_keeps_no_list_is_not_listed() {
    let fx = fixture();
    let run_json = put_run(&fx, RUN, None);
    std::fs::write(&run_json, "not a record").unwrap();

    let runs = list_outside_runs(&fx.state);

    assert!(runs.iter().all(|r| r.id != RUN), "{runs:#?}");
}

/// A live process holding the run's lock still refuses its Delete source, record or not.
#[tokio::test]
async fn delete_source_of_a_run_whose_record_cannot_be_read_waits_for_a_live_run() {
    let fx = fixture();
    let run_json = put_run(&fx, RUN, None);
    let run_dir = list_sessions(&run_json, &[S1]);
    let one = session_file(&fx, "one", S1);
    std::fs::write(&run_json, "{").unwrap();
    let lock = crate::run_store::RunLock::acquire(&run_dir).unwrap();

    let listed = list_outside_runs(&fx.state);
    let refused = delete_run_sessions(&fx.state, RUN).await;
    drop(lock);

    let row = listed.iter().find(|r| r.id == RUN).expect("listed");
    assert!(!row.can_delete_source, "not offered while the run is live");
    let refused = refused.expect_err("refused while the run is live");
    assert_eq!(refused.code, "scan_in_progress", "{}", refused.message);
    assert!(one.exists());
}
