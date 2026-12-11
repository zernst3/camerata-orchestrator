#![allow(clippy::unwrap_used)]
//! `camerata run outside` (#906): the saved command line runs that sit outside every project,
//! each with its date, repositories, backend and whether its Claude Code session files remain,
//! then the commands that delete a run's sessions or import it. After `camerata run delete-source`
//! the run's line says no session file is listed. A run whose repositories an app project holds
//! is that project's and is not listed. Every folder is a temporary one; the binary's home folder
//! is one of them, so no real Claude Code folder is reachable.

use std::path::PathBuf;
use std::process::Output;

use camerata_server::llm::ModelSession;
use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};

const FIRST: &str = "6f1d2c3a-1111-4222-8333-444455556666";
const SECOND: &str = "6f1d2c3a-1111-4222-8333-777788889999";

struct Folders {
    _root: tempfile::TempDir,
    state: PathBuf,
    data: PathBuf,
    home: PathBuf,
    stray: PathBuf,
}

fn folders() -> Folders {
    let root = tempfile::tempdir().unwrap();
    let f = Folders {
        state: root.path().join("state"),
        data: root.path().join("data"),
        home: root.path().join("home"),
        stray: root.path().join("work").join("widget"),
        _root: root,
    };
    for d in [&f.state, &f.data, &f.home, &f.stray] {
        std::fs::create_dir_all(d).unwrap();
    }
    f
}

fn camerata(f: &Folders, args: &[&str]) -> Output {
    camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .current_dir(f.state.parent().unwrap())
        .env("CAMERATA_STATE_DIR", &f.state)
        .env("CAMERATA_DATA_DIR", &f.data)
        .env("HOME", &f.home)
        .args(args)
        .output()
        .expect("the binary runs")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn session_file(f: &Folders, id: &str) -> PathBuf {
    let dir = f.home.join(".claude/projects/-work-widget");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}.jsonl"));
    std::fs::write(&file, "the prompt, with client source").unwrap();
    file
}

/// A saved command line run with no project over `repo` in the folder `f.stray`, on `backend`,
/// its list naming `ids`, as `camerata inspect` leaves it. Returns the run's id.
fn saved_run(f: &Folders, repo: &str, backend: &str, ids: &[&str]) -> String {
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &f.state);
    let controls = camerata_server::cost_cap::RunControls::default();
    let store = RunStore::create(NewRun {
        project_key: format!("cli-{repo}").replace('/', "-"),
        repos: vec![(repo.to_string(), f.stray.clone())],
        models: ModelsRecord::from_picks(None, None, &controls, backend, "parallel"),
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
    for id in ids {
        sink.try_record(ModelSession {
            session_id: (*id).to_string(),
            cwd: "/work/widget".to_string(),
            created_at: "2026-12-08T09:00:00Z".to_string(),
        })
        .unwrap();
    }
    let id = store.run_id();
    drop(store);
    id
}

#[test]
#[serial_test::serial(process_env)]
fn the_list_shows_a_run_outside_every_project_and_its_line_changes_after_delete_source() {
    let f = folders();
    let run = saved_run(&f, "acme/widget", "cli", &[FIRST, SECOND]);
    session_file(&f, FIRST);
    session_file(&f, SECOND);

    let out = camerata(&f, &["run", "outside"]);
    let said = stdout(&out);
    assert!(
        out.status.success(),
        "{said}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(said.starts_with(&format!("{run}  started ")), "{said}");
    assert!(
        said.contains("acme/widget  Claude Code subscription  (command line)"),
        "{said}"
    );
    assert!(
        said.contains(
            "Claude Code session files remain on this machine: 2 of the 2 sessions listed."
        ),
        "{said}"
    );
    assert!(
        said.contains("`camerata run delete-source --run <id>`"),
        "{said}"
    );

    let deleted = camerata(&f, &["run", "delete-source", "--run", &run]);
    assert!(deleted.status.success(), "{}", stdout(&deleted));

    let after = stdout(&camerata(&f, &["run", "outside"]));
    assert!(
        after.starts_with(&format!("{run}  started ")),
        "the run stays listed: {after}"
    );
    assert!(
        after.contains("No Claude Code session files are listed for this run."),
        "{after}"
    );
}

#[test]
#[serial_test::serial(process_env)]
fn the_json_list_names_each_field_and_a_run_a_project_holds_is_not_listed() {
    let f = folders();
    let outside = saved_run(&f, "acme/widget", "api", &[]);
    let held = saved_run(&f, "acme/app", "cli", &[FIRST]);
    // The app's project (its store is `<CAMERATA_DATA_DIR>/camerata`) holds acme/app: that run is listed under the project, not here.
    let app = camerata_server::AppState::from_data_dir(&f.data.join("camerata"));
    app.projects()
        .create("Acme", vec!["acme/app".to_string()])
        .unwrap();
    drop(app);

    let out = camerata(&f, &["run", "outside", "--json"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let runs: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let runs = runs.as_array().expect("a list");
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["id"], outside.as_str());
    assert_ne!(runs[0]["id"], held.as_str());
    assert_eq!(runs[0]["repos"], serde_json::json!(["acme/widget"]));
    assert_eq!(runs[0]["backend"], "api");
    assert_eq!(runs[0]["session_files"]["state"], "none");
    assert_eq!(runs[0]["can_delete_source"], false);
    assert_eq!(runs[0]["can_import"], true);
}

#[test]
#[serial_test::serial(process_env)]
fn no_run_outside_a_project_says_so() {
    let f = folders();
    let out = camerata(&f, &["run", "outside"]);
    assert!(out.status.success());
    assert_eq!(
        stdout(&out),
        "No saved command line run sits outside every project.\n"
    );
}
