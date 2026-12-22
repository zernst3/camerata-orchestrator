#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #906, clicked through on the whole-app harness (#757): the Projects home lists a saved command
//! line run that sits outside every project, with whether its Claude Code session files remain,
//! and its **Delete source** removes them.
//!
//! The server in this process gets a Claude Code session folder of its own (an environment
//! variable of this binary, so no other lane changes). The seed saves a command line run over a
//! folder the seeded project does not hold (so no project lists it), with a list of two sessions
//! and a session file for each. The test reads the run's row on the Projects home, clicks
//! **Delete source**, reads the confirmation, clicks **Delete source code**, reads the result
//! line, checks the files on disk and reads the row again. Run it with `scripts/clickthrough.sh
//! outside`.
//!
//! Then the import's way in from a project (#906 round 1): a command line run over the seeded
//! project's repository, on the API backend (so no Claude Code sessions) and left unfinished, has
//! a row on the project's Inspection screen with **Import into a project**. The test clicks it,
//! reads what it will do, clicks **Import** and reads the real server's answer on the row: the run
//! is not complete, so it is refused with the way on. A whole import of a complete run, from the
//! list outside every project to this row, is the server's test
//! `a_run_outside_every_project_is_imported_from_its_projects_inspection_screen`.
//!
//! Then the two rows #997 added, each with a note and Delete source only: a run whose `run.json`
//! cannot be read, and an app run that records no project and whose repository two projects hold.
//! For each the test reads the row's note, clicks **Delete source** and **Delete source code**,
//! and checks the session files and the list on disk are gone.

// The shared harness: this binary uses part of it, the other lanes use the rest.
#[allow(dead_code)]
#[path = "clickthrough/support.rs"]
mod support;

/// The whole-app server: the router in this process, with the recorded judgments in scope.
#[allow(dead_code)]
#[path = "clickthrough/app_server.rs"]
mod app_server;

/// The command line's zero-token rehearsal kit (#568), shared, not copied.
#[path = "../../cli/tests/rehearsal/mod.rs"]
mod rehearsal;

use std::path::PathBuf;

use camerata_server::llm::ModelSession;
use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};
use serde_json::json;

use support::{Screen, Seed, SeededProject, Stack};

/// The Inspection tab, where the seeded project lands.
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

const FIRST: &str = "6f1d2c3a-2222-4222-8333-444455556666";
const SECOND: &str = "6f1d2c3a-2222-4222-8333-777788889999";

fn claude_dir() -> PathBuf {
    PathBuf::from(std::env::var_os(app_server::CLAUDE_DIR_ENV).expect("the lane sets it"))
}

fn session_path(id: &str) -> PathBuf {
    claude_dir()
        .join("-work-widget")
        .join(format!("{id}.jsonl"))
}

/// A saved command line run over `acme/widget` in a folder the seeded project does not hold (no
/// project), its list of two sessions and a session file for each, whose prompt holds the
/// sentinel a deletion must remove.
fn plant_a_run_outside(project: &SeededProject) {
    let folder = project.data.join("stray").join("widget");
    std::fs::create_dir_all(&folder).unwrap();
    let controls = camerata_server::cost_cap::RunControls::default();
    let store = RunStore::create(NewRun {
        project_key: "cli-outside".to_string(),
        repos: vec![("acme/widget".to_string(), folder.clone())],
        models: ModelsRecord::from_picks(None, None, &controls, "cli", "parallel"),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(
            &camerata_server::ai_audit::resolve_audit_model(None),
            None,
            &[],
        ),
        args: serde_json::json!({ "client_engagement": false }),
        estimate_usd: None,
        include_alternatives: false,
        origin: RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
        pin: camerata_server::run_store::engine_pin::EnginePin::for_run(None, &controls),
        rules: None,
    })
    .expect("the run folder");
    let sink = camerata_server::session_lists::sink_for_run(Some(&store));
    for id in [FIRST, SECOND] {
        sink.try_record(ModelSession {
            session_id: id.to_string(),
            cwd: folder.to_string_lossy().into_owned(),
            created_at: "2026-12-08T09:00:00Z".to_string(),
        })
        .expect("the list is written before the call");
        std::fs::create_dir_all(session_path(id).parent().unwrap()).unwrap();
        std::fs::write(session_path(id), "the prompt, with CLIENT-SOURCE-SENTINEL").unwrap();
    }
    // The run's own process is done: its lock is let go.
    drop(store);
}

#[test]
#[serial_test::serial(process_env)]
fn the_projects_home_lists_a_run_outside_every_project_and_deletes_its_session_files() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_a_run_outside));
    assert!(session_path(FIRST).exists() && session_path(SECOND).exists());

    // The row, under its heading on the Projects home, with both actions.
    stack.wait_text(
        ".outside-runs .outside-runs-title",
        "Runs outside every project",
    );
    let line = stack.text(".outside-run-line");
    assert!(
        // The seed creates the run and lets it go unfinished, so it reads interrupted.
        line.contains("on acme/widget: interrupted. Claude Code subscription, command line."),
        "{line}"
    );
    assert_eq!(
        stack.text(".outside-run-sessions").trim(),
        "Claude Code session files remain on this machine: 2 of the 2 sessions listed."
    );
    assert_eq!(
        stack
            .text(".outside-run-row .saved-run-delete-button")
            .trim(),
        "Delete source"
    );
    assert_eq!(
        stack.text(".outside-run-import-button").trim(),
        "Import into a project"
    );

    // The first click asks; nothing is sent and nothing is removed.
    let before = stack.mark();
    stack.click(".outside-run-row .saved-run-delete-button", "Delete source");
    stack.wait_text(
        ".outside-run-row .saved-run-delete-confirm",
        "Camerata will remove the Claude Code session files this run left on this machine",
    );
    assert!(
        stack
            .requests_since(before)
            .into_iter()
            .all(|r| r.method != "POST"),
        "asking sends nothing"
    );
    assert!(session_path(FIRST).exists() && session_path(SECOND).exists());

    // The second click removes them, the result line says so and the row is read again.
    stack.click(
        ".outside-run-row .saved-run-delete-confirm-button",
        "Delete source code",
    );
    stack.wait_text(
        ".outside-run-row .saved-run-delete-result",
        "were removed from this machine.",
    );
    let said = stack.text(".outside-run-row .saved-run-delete-result");
    assert!(
        said.contains("Its findings, reports and any checkout stay."),
        "{said}"
    );
    assert!(
        !session_path(FIRST).exists() && !session_path(SECOND).exists(),
        "both session files are gone"
    );
    stack.wait_text(
        ".outside-run-sessions",
        "No Claude Code session files are listed for this run.",
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.outside-run-row .saved-run-delete-button')"),
        "the action is gone once the sessions are"
    );
    let posts: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].starts_with("/api/inspections/") && posts[0].ends_with("/delete-source"),
        "{posts:?}"
    );
}

/// A saved command line run over the seeded project's repository on the API backend, with no
/// project and no Claude Code sessions, left unfinished (its process is done).
fn plant_a_run_of_the_project(project: &SeededProject) {
    let controls = camerata_server::cost_cap::RunControls::default();
    let store = RunStore::create(NewRun {
        project_key: "cli-of-the-project".to_string(),
        repos: vec![("acme/portal".to_string(), project.clone.to_path_buf())],
        models: ModelsRecord::from_picks(None, None, &controls, "api", "parallel"),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(
            &camerata_server::ai_audit::resolve_audit_model(None),
            None,
            &[],
        ),
        args: serde_json::json!({ "client_engagement": false }),
        estimate_usd: None,
        include_alternatives: false,
        origin: RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
        pin: camerata_server::run_store::engine_pin::EnginePin::for_run(None, &controls),
        rules: None,
    })
    .expect("the run folder");
    drop(store);
}

#[test]
#[serial_test::serial(process_env)]
fn import_into_a_project_is_offered_on_the_runs_row_on_the_projects_inspection_screen() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_a_run_of_the_project));
    stack.open_project("Acme Portal", &INSPECTION);

    // The run's row, under its own heading, with the action and no "Delete source" (no sessions).
    stack.wait_text(
        ".saved-inspection-imports .scan-section-sub",
        "Command line runs to import into this project",
    );
    let line = stack.text(".saved-inspection-import-row");
    assert!(line.contains("on acme/portal: interrupted"), "{line}");
    assert!(
        !stack.js_bool(
            "!!document.querySelector('.saved-inspection-import-row .saved-run-delete-button')"
        ),
        "an API run keeps no sessions to delete"
    );

    // The first click says what it will do; nothing is sent.
    let before = stack.mark();
    stack.click(
        ".saved-inspection-import-row .outside-run-import-button",
        "Import into a project",
    );
    stack.wait_text(
        ".saved-inspection-import-row .outside-run-import-into",
        "Camerata will import this run",
    );
    assert!(
        !stack.js_bool(
            "!!document.querySelector('.saved-inspection-import-row .outside-run-import-project')"
        ),
        "the import goes into the open project: there is no choice"
    );
    assert!(
        stack
            .requests_since(before)
            .into_iter()
            .all(|r| r.method != "POST"),
        "asking sends nothing"
    );

    // Import: the real server answers on the row. The run did not finish, so it is refused with
    // the way on, and the action stays.
    stack.click(
        ".saved-inspection-import-row .outside-run-import-confirm",
        "Import",
    );
    stack.wait_text(
        ".saved-inspection-import-row .outside-run-import-refusal",
        "is not complete",
    );
    let said = stack.text(".saved-inspection-import-row .outside-run-import-refusal");
    assert!(
        said.contains("so it cannot be imported") && said.contains("camerata inspect --resume"),
        "{said}"
    );
    let posts: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].starts_with("/api/inspections/") && posts[0].ends_with("/import"),
        "{posts:?}"
    );
}

// ── The rows #997 added: a run record that cannot be read, an app run no project places ─────────

/// A saved run over `repo` in `folder`, made by `origin` with no project recorded, with a list
/// of two sessions and a session file for each. Its process is done. Its run folder.
fn plant_a_listed_run(origin: RunOrigin, repo: &str, folder: &std::path::Path) -> PathBuf {
    let controls = camerata_server::cost_cap::RunControls::default();
    let store = RunStore::create(NewRun {
        project_key: "outside-997".to_string(),
        repos: vec![(repo.to_string(), folder.to_path_buf())],
        models: ModelsRecord::from_picks(None, None, &controls, "cli", "parallel"),
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new(
            &camerata_server::ai_audit::resolve_audit_model(None),
            None,
            &[],
        ),
        args: serde_json::json!({ "client_engagement": false }),
        estimate_usd: None,
        include_alternatives: false,
        origin,
        restarted_from: None,
        project_id: None,
        pin: camerata_server::run_store::engine_pin::EnginePin::for_run(None, &controls),
        rules: None,
    })
    .expect("the run folder");
    let sink = camerata_server::session_lists::sink_for_run(Some(&store));
    for id in [FIRST, SECOND] {
        sink.try_record(ModelSession {
            session_id: id.to_string(),
            cwd: folder.to_string_lossy().into_owned(),
            created_at: "2026-12-08T09:00:00Z".to_string(),
        })
        .expect("the list is written before the call");
        std::fs::create_dir_all(session_path(id).parent().unwrap()).unwrap();
        std::fs::write(session_path(id), "the prompt, with CLIENT-SOURCE-SENTINEL").unwrap();
    }
    let dir = store.dir().to_path_buf();
    drop(store);
    dir
}

/// The run folder each seed planted, for the test to check its list on disk.
static PLANTED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// A command line run outside every project whose `run.json` was damaged after it was saved.
fn plant_a_run_whose_record_cannot_be_read(project: &SeededProject) {
    let folder = project.data.join("stray").join("widget");
    std::fs::create_dir_all(&folder).unwrap();
    let dir = plant_a_listed_run(RunOrigin::Cli, "acme/widget", &folder);
    std::fs::write(dir.join("run.json"), "{ this is not a run record").unwrap();
    *PLANTED.lock().unwrap() = Some(dir);
}

/// A second project that holds the seeded project's repository, and an app run over that
/// repository saved with no project recorded (as runs were before they recorded one).
fn plant_an_app_run_two_projects_hold(project: &SeededProject) {
    project.post(
        "/api/projects",
        &json!({ "name": "Acme Portal Two", "repos": ["acme/portal"] }),
    );
    let dir = plant_a_listed_run(RunOrigin::Cockpit, "acme/portal", project.clone);
    *PLANTED.lock().unwrap() = Some(dir);
}

/// Delete source on the only row, as a person does, and the files on disk are gone: both session
/// files and the run's list. `row_stays`: whether the run is still listed once its sessions are
/// gone (an app run is; a run whose record cannot be read leaves the list, and its result line
/// stays above the list, #997 round 2).
fn delete_source_on_the_row(stack: &Stack, row_stays: bool) {
    let planted = PLANTED.lock().unwrap().clone().expect("the seed ran");
    let list = planted.join("model-sessions.jsonl");
    // The planted run is the only one listed, so the row selectors below can only reach it.
    assert_eq!(
        stack.js("document.querySelectorAll('.outside-run-row').length"),
        serde_json::json!(1),
        "only the planted run is listed: {}",
        stack.page_text()
    );
    assert!(session_path(FIRST).exists() && session_path(SECOND).exists());
    assert!(list.exists(), "{}", list.display());
    assert_eq!(
        stack.text(".outside-run-sessions").trim(),
        "Claude Code session files remain on this machine: 2 of the 2 sessions listed."
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.outside-run-row .outside-run-import-button')"),
        "no import or placing action"
    );

    stack.click(".outside-run-row .saved-run-delete-button", "Delete source");
    stack.wait_text(
        ".outside-run-row .saved-run-delete-confirm",
        "Camerata will remove the Claude Code session files this run left on this machine",
    );
    stack.click(
        ".outside-run-row .saved-run-delete-confirm-button",
        "Delete source code",
    );
    if row_stays {
        stack.wait_text(
            ".outside-run-row .saved-run-delete-result",
            "were removed from this machine.",
        );
        stack.wait_text(
            ".outside-run-sessions",
            "No Claude Code session files are listed for this run.",
        );
    } else {
        // The list is read again without the run: the sentence stays above the list.
        stack.wait_for(
            "the row to leave the list",
            "!document.querySelector('.outside-run-row')",
        );
        stack.wait_text(
            ".outside-runs .outside-run-delete-result",
            "were removed from this machine.",
        );
    }
    assert!(
        !session_path(FIRST).exists() && !session_path(SECOND).exists(),
        "both session files are gone"
    );
    assert!(!list.exists(), "the run's list is gone: {}", list.display());
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_whose_record_cannot_be_read_is_listed_with_its_note_and_its_source_deleted() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_a_run_whose_record_cannot_be_read));

    stack.wait_text(".outside-run-note", "The run record could not be read.");
    // The planted run's id is the one `RunStore::create` gave it (the time, then six hex digits):
    // its row reads by that id, as "Run <id>.".
    let planted = PLANTED.lock().unwrap().clone().expect("the seed ran");
    let id = planted
        .file_name()
        .and_then(|n| n.to_str())
        .expect("the run folder is named by its id")
        .to_string();
    assert_eq!(
        stack.text(".outside-run-line").trim(),
        format!("Run {id}."),
        "read by the planted run's id"
    );
    delete_source_on_the_row(&stack, false);
}

#[test]
#[serial_test::serial(process_env)]
fn an_app_run_two_projects_hold_is_listed_with_its_note_and_its_source_deleted() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_an_app_run_two_projects_hold));

    stack.wait_text(
        ".outside-run-note",
        "No single project holds this run's repositories.",
    );
    let line = stack.text(".outside-run-line");
    assert!(
        line.contains("on acme/portal: interrupted. Claude Code subscription, app."),
        "{line}"
    );
    delete_source_on_the_row(&stack, true);
}
