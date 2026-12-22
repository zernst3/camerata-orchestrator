//! #997 item 1: a saved run whose `run.json` cannot be read but that keeps a list of Claude Code
//! sessions is listed with the runs outside every project, as an "unreadable" row, and its
//! "Delete source" works. Before, it was in no list, so its sessions (their prompts hold the
//! client's source) could not be found or deleted from the app.

use std::path::{Path, PathBuf};

use super::delete_project_tests::put_run_covering;
use super::outside_runs::{list_outside_runs, render_text};
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{list_sessions, session_file, S1, S2};
use super::test_support::{fixture, Fx};

/// A saved run with no project in the folder `dir`, its `run.json` replaced by `bytes`.
fn put_damaged(fx: &Fx, run_id: &str, dir: &Path, bytes: &[u8]) -> PathBuf {
    let run_json = put_run_covering(fx, run_id, None, dir);
    std::fs::write(&run_json, bytes).unwrap();
    run_json
}

fn stray(fx: &Fx) -> PathBuf {
    let dir = fx.root.join("stray").join("widget");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The listed rows as the app reads them (the wire JSON), by run id.
fn wire(fx: &Fx) -> Vec<serde_json::Value> {
    list_outside_runs(&fx.state)
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect()
}

fn find<'a>(rows: &'a [serde_json::Value], id: &str) -> &'a serde_json::Value {
    rows.iter()
        .find(|r| r["id"] == id)
        .unwrap_or_else(|| panic!("run {id} is listed: {rows:#?}"))
}

/// A record that is not JSON, with a session list: listed as unreadable, with Delete source and no
/// import (it cannot be read, so it cannot be imported).
#[tokio::test]
async fn a_run_whose_record_cannot_be_read_is_listed_as_unreadable_with_delete_source() {
    let fx = fixture();
    let run_json = put_damaged(&fx, "run-uuuuuuuuuu01", &stray(&fx), b"{ not json");
    session_file(&fx, "one", S1);
    list_sessions(&run_json, &[S1]);

    let rows = wire(&fx);

    let row = find(&rows, "run-uuuuuuuuuu01");
    assert_eq!(row["status"], "unreadable", "{row}");
    assert_eq!(row["can_delete_source"], true, "{row}");
    assert_eq!(row["can_import"], false, "{row}");
    assert_eq!(row["repos"], serde_json::json!([]), "{row}");
    assert_eq!(row["session_files"]["state"], "listed", "{row}");
    assert_eq!(
        row["session_files_line"],
        "Claude Code session files remain on this machine: 1 of the 1 session listed."
    );
}

/// A record that is missing altogether reads the same way.
#[tokio::test]
async fn a_run_folder_with_no_record_but_a_session_list_is_listed_too() {
    let fx = fixture();
    let run_json = put_damaged(&fx, "run-uuuuuuuuuu02", &stray(&fx), b"");
    list_sessions(&run_json, &[S1]);
    std::fs::remove_file(&run_json).unwrap();

    let rows = wire(&fx);

    assert_eq!(find(&rows, "run-uuuuuuuuuu02")["status"], "unreadable");
}

/// Twin: an unreadable record with no list of sessions has nothing to find or delete, so it is
/// not listed; and a readable run is listed as before, with its own status and repositories.
#[tokio::test]
async fn an_unreadable_record_with_no_session_list_is_not_listed_and_a_readable_run_still_is() {
    let fx = fixture();
    let dir = stray(&fx);
    put_damaged(&fx, "run-uuuuuuuuuu03", &dir, b"{ not json");
    let ok = put_run_covering(&fx, "run-uuuuuuuuuu04", None, &dir);
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&ok).unwrap()).unwrap();
    record["origin"] = serde_json::json!("cli");
    record["repos"][0]["name"] = serde_json::json!("acme/widget");
    std::fs::write(&ok, serde_json::to_vec(&record).unwrap()).unwrap();

    let rows = wire(&fx);

    assert_eq!(rows.len(), 1, "{rows:#?}");
    let row = find(&rows, "run-uuuuuuuuuu04");
    assert_eq!(row["status"], "complete");
    assert_eq!(row["origin"], "cli");
    assert!(!row["repos"].as_array().unwrap().is_empty(), "{row}");
}

/// Delete source on an unreadable run removes the sessions its list names and then the list, so
/// the row leaves the list; a session of another run stays.
#[tokio::test]
async fn delete_source_works_on_an_unreadable_run() {
    let fx = fixture();
    let dir = stray(&fx);
    let run_json = put_damaged(&fx, "run-uuuuuuuuuu05", &dir, b"{ not json");
    let a = session_file(&fx, "one", S1);
    list_sessions(&run_json, &[S1]);
    let other = put_run_covering(&fx, "run-uuuuuuuuuu06", None, &dir);
    let b = session_file(&fx, "two", S2);
    list_sessions(&other, &[S2]);

    let done = delete_run_sessions(&fx.state, "run-uuuuuuuuuu05")
        .await
        .expect("an unreadable run's sessions can be deleted");

    assert!(done.message().contains("were removed from this machine"));
    assert!(!a.exists(), "the run's session file is gone");
    assert!(b.exists(), "another run's session file stays");
    assert!(
        wire(&fx).iter().all(|r| r["id"] != "run-uuuuuuuuuu05"),
        "no session is listed for it any more, so it is not listed"
    );
}

/// The command line prints the unreadable row too, with its note, and never panics on the empty
/// start and repositories.
#[tokio::test]
async fn the_command_line_text_names_an_unreadable_run() {
    let fx = fixture();
    let run_json = put_damaged(&fx, "run-uuuuuuuuuu07", &stray(&fx), b"{ not json");
    list_sessions(&run_json, &[S1]);

    let text = render_text(&list_outside_runs(&fx.state));

    assert!(text.starts_with("run-uuuuuuuuuu07  "), "{text}");
    assert!(text.contains("run record could not be read"), "{text}");
    for dash in ['\u{2014}', '\u{2013}'] {
        assert!(!text.contains(dash), "no dashes in operator text: {text}");
    }
}
