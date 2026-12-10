//! #997 item 2 (product owner's ruling): an app run saved before runs recorded their project is
//! placed by its repositories, and only when exactly one project holds all of them. When their
//! repositories now belong to more than one project, or to none, no project lists it and its
//! Claude Code session files could be found by nobody. Such a run is listed under the runs outside
//! every project with a plain note and Delete source only; placing it in a project is a later story
//! (#1014).
//!
//! No `claude` is started: a session file is a plain file under the sandboxed Claude Code folder.

use std::path::{Path, PathBuf};

use super::delete_project_tests::put_run_covering;
use super::outside_runs::{list_outside_runs, OutsideRun, UNPLACED_NOTE};
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{list_sessions, session_file, S1};
use super::test_support::{fixture, Fx, REPO};
use crate::run_store::RunOrigin;

const RUN: &str = "run-pppppppppppp";

/// An app run that records no project (saved before runs did), over `name` in `dir`.
fn put_unplaced_app_run(fx: &Fx, name: &str, dir: &Path) -> PathBuf {
    let run_json = put_run_covering(fx, RUN, None, dir);
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&run_json).unwrap()).unwrap();
    assert_eq!(record["origin"], "cockpit", "an app run");
    record["repos"][0]["name"] = serde_json::json!(name);
    std::fs::write(&run_json, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
    run_json
}

fn listed(runs: &[OutsideRun]) -> &OutsideRun {
    let row = runs.iter().find(|r| r.id == RUN);
    assert!(row.is_some(), "the run is listed: {runs:#?}");
    row.unwrap()
}

async fn assert_listed_with_the_note_and_delete_source_works(fx: &Fx, run_json: &Path) {
    let run_dir = list_sessions(run_json, &[S1]);
    let file = session_file(fx, "one", S1);

    let runs = list_outside_runs(&fx.state);

    let row = listed(&runs);
    assert_eq!(row.note.as_deref(), Some(UNPLACED_NOTE));
    assert_eq!(
        UNPLACED_NOTE,
        "No single project holds this run's repositories."
    );
    assert_eq!(row.origin, Some(RunOrigin::Cockpit));
    assert!(row.can_delete_source, "Delete source is offered");
    assert!(!row.can_import, "no placing action (#1014)");

    let done = delete_run_sessions(&fx.state, RUN)
        .await
        .unwrap_or_else(|r| panic!("Delete source works on it: {r:?}"));
    assert_eq!(done.removed.files_removed, 1);
    assert!(!file.exists());
    assert!(!crate::session_lists::run_list_path(&run_dir).exists());
}

#[tokio::test]
async fn an_app_run_whose_repositories_two_projects_hold_is_listed_with_the_note() {
    let fx = fixture();
    fx.state
        .projects
        .create("Acme second", vec![REPO.to_string()])
        .unwrap();
    let run_json = put_unplaced_app_run(&fx, REPO, &fx.checkout);

    assert_listed_with_the_note_and_delete_source_works(&fx, &run_json).await;
}

#[tokio::test]
async fn an_app_run_whose_repositories_no_project_matches_is_listed_with_the_note() {
    let fx = fixture();
    let stray = fx.root.join("stray").join("widget");
    std::fs::create_dir_all(&stray).unwrap();
    let run_json = put_unplaced_app_run(&fx, "acme/widget", &stray);

    assert_listed_with_the_note_and_delete_source_works(&fx, &run_json).await;
}

/// The one project that holds all of an app run's repositories lists it: it is not listed here.
#[tokio::test]
async fn an_app_run_one_project_holds_is_not_listed() {
    let fx = fixture();
    let run_json = put_unplaced_app_run(&fx, REPO, &fx.checkout);
    list_sessions(&run_json, &[S1]);

    let runs = list_outside_runs(&fx.state);

    assert!(runs.iter().all(|r| r.id != RUN), "{runs:#?}");
}
