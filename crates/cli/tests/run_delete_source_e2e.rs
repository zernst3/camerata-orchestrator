#![allow(clippy::unwrap_used)]
//! `camerata run delete-source --run <id>` (#889, PO ruling): "Delete source" for one saved
//! command line run no project owns. It removes the Claude Code sessions the run's own list names,
//! then the list, says what it did, never touches another run's sessions, and refuses with the
//! reason and a non zero exit for a run that does not exist. Every folder is a temporary one; the
//! binary's home folder is one of them, so no real Claude Code folder is reachable.

use std::path::PathBuf;
use std::process::{Command, Output};

use camerata_server::llm::ModelSession;
use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};

const FIRST: &str = "6f1d2c3a-1111-4222-8333-444455556666";
const SECOND: &str = "6f1d2c3a-1111-4222-8333-777788889999";
const NEIGHBOUR: &str = "6f1d2c3a-1111-4222-8333-aaaabbbbcccc";

struct Folders {
    _root: tempfile::TempDir,
    state: PathBuf,
    data: PathBuf,
    home: PathBuf,
}

fn folders() -> Folders {
    let root = tempfile::tempdir().unwrap();
    let f = Folders {
        state: root.path().join("state"),
        data: root.path().join("data"),
        home: root.path().join("home"),
        _root: root,
    };
    for d in [&f.state, &f.data, &f.home] {
        std::fs::create_dir_all(d).unwrap();
    }
    f
}

fn camerata(f: &Folders, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_camerata"))
        // No test downloads (#587): every Camerata binary a test starts runs offline.
        .env("CAMERATA_OFFLINE", "1")
        .current_dir(f.state.parent().unwrap())
        .env("CAMERATA_STATE_DIR", &f.state)
        .env("CAMERATA_DATA_DIR", &f.data)
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("HOME", &f.home)
        .args(args)
        .output()
        .expect("the binary runs")
}

fn text(out: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}

fn session_file(f: &Folders, id: &str) -> PathBuf {
    let dir = f.home.join(".claude/projects/-work-acme");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{id}.jsonl"));
    std::fs::write(&file, "the prompt, with client source").unwrap();
    file
}

/// A saved command line run with no project, its list naming `ids`, as `camerata inspect` leaves
/// it. Returns the run's id and folder.
fn saved_run(f: &Folders, ids: &[&str]) -> (String, PathBuf) {
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", &f.state);
    let controls = camerata_server::cost_cap::RunControls::default();
    let store = RunStore::create(NewRun {
        project_key: "cli-no-project".to_string(),
        repos: vec![("acme/app".to_string(), f.data.clone())],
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
    for id in ids {
        sink.try_record(ModelSession {
            session_id: (*id).to_string(),
            cwd: "/work/acme".to_string(),
            created_at: "2026-12-08T09:00:00Z".to_string(),
        })
        .unwrap();
    }
    let dir = store.dir().to_path_buf();
    let id = store.run_id();
    drop(store);
    (id, dir)
}

#[test]
#[serial_test::serial(process_env)]
fn delete_source_removes_every_session_of_the_run_and_no_other() {
    let f = folders();
    let (run, run_dir) = saved_run(&f, &[FIRST, SECOND]);
    let (_other, other_dir) = saved_run(&f, &[NEIGHBOUR]);
    let (a, b, c) = (
        session_file(&f, FIRST),
        session_file(&f, SECOND),
        session_file(&f, NEIGHBOUR),
    );

    let out = camerata(&f, &["run", "delete-source", "--run", &run]);

    let said = text(&out);
    assert!(out.status.success(), "{said}");
    assert!(said.contains("were removed from this machine."), "{said}");
    assert!(
        said.contains("Its findings, reports and any checkout stay."),
        "{said}"
    );
    assert!(
        !a.exists() && !b.exists(),
        "both sessions of the run are gone"
    );
    assert!(
        !camerata_server::session_lists::run_list_path(&run_dir).exists(),
        "and its list"
    );
    assert!(c.exists(), "another run's session file is untouched");
    assert!(
        camerata_server::session_lists::run_list_path(&other_dir).exists(),
        "and its list"
    );
    assert!(run_dir.join("run.json").exists(), "the saved run stays");
}

#[test]
#[serial_test::serial(process_env)]
fn a_run_that_does_not_exist_is_refused_with_a_non_zero_exit() {
    let f = folders();
    let out = camerata(&f, &["run", "delete-source", "--run", "run-nope"]);
    assert!(!out.status.success());
    let said = text(&out);
    assert!(said.contains("No saved run run-nope was found."), "{said}");
    let out = camerata(&f, &["run", "delete-source", "--run", "../escape"]);
    assert!(!out.status.success());
    assert!(text(&out).contains("is not a run id"), "{}", text(&out));
}

#[test]
#[serial_test::serial(process_env)]
fn a_list_that_cannot_be_read_removes_nothing() {
    let f = folders();
    let (run, run_dir) = saved_run(&f, &[FIRST]);
    let file = session_file(&f, FIRST);
    let list = camerata_server::session_lists::run_list_path(&run_dir);
    let good = std::fs::read_to_string(&list).unwrap();
    std::fs::write(&list, format!("not json\n{good}")).unwrap();
    let out = camerata(&f, &["run", "delete-source", "--run", &run]);
    assert!(!out.status.success());
    assert!(
        text(&out).contains("were not all removed"),
        "{}",
        text(&out)
    );
    assert!(file.exists() && list.exists(), "nothing was removed");
}
