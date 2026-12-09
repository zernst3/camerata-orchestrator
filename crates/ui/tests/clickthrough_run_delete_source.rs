#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #889, clicked through on the whole-app harness (#757): **Delete source** on the row of a saved
//! run no project owns removes the Claude Code session files that run left on this machine.
//!
//! The server in this process gets a Claude Code session folder of its own (an environment
//! variable of this binary, so no other lane changes). The seed saves a command line run, which
//! covers the seeded project's repository and has no project, with a list of two sessions and a
//! session file for each. The test opens the Inspection screen, reads the run's row, clicks
//! **Delete source**, reads the confirmation, clicks **Delete source code**, reads the result
//! line, and checks the files on disk. Run it with `scripts/clickthrough.sh`.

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

use support::{Screen, Seed, SeededProject, Stack};

/// The Inspection tab, where the seeded project lands.
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

const FIRST: &str = "6f1d2c3a-1111-4222-8333-444455556666";
const SECOND: &str = "6f1d2c3a-1111-4222-8333-777788889999";

fn claude_dir() -> PathBuf {
    PathBuf::from(std::env::var_os(app_server::CLAUDE_DIR_ENV).expect("the lane sets it"))
}

fn session_path(id: &str) -> PathBuf {
    claude_dir().join("-work-acme").join(format!("{id}.jsonl"))
}

/// A saved command line run over the seeded repository (no project), its list of two sessions
/// and a session file for each, whose prompt holds the sentinel a deletion must remove.
fn plant_a_run(project: &SeededProject) {
    let controls = camerata_server::cost_cap::RunControls::default();
    let store = RunStore::create(NewRun {
        project_key: "cli-no-project".to_string(),
        repos: vec![("acme/portal".to_string(), project.clone.to_path_buf())],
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
            cwd: project.clone.to_string_lossy().into_owned(),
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
fn delete_source_on_a_saved_runs_row_removes_its_session_files() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_a_run));
    stack.open_project("Acme Portal", &INSPECTION);
    assert!(session_path(FIRST).exists() && session_path(SECOND).exists());

    // The run's row, under its own heading, with the action.
    stack.wait_text(
        ".saved-inspection-sessions .scan-section-sub",
        "Saved runs with Claude Code session files",
    );
    assert_eq!(
        stack.text(".saved-run-delete-button").trim(),
        "Delete source"
    );

    // The first click asks; nothing is sent and nothing is removed.
    let before = stack.mark();
    stack.click(".saved-run-delete-button", "Delete source");
    stack.wait_text(
        ".saved-run-delete-confirm",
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

    // The second click removes them, and the result line says so.
    stack.click(".saved-run-delete-confirm-button", "Delete source code");
    stack.wait_text(
        ".saved-run-delete-result",
        "were removed from this machine.",
    );
    let said = stack.text(".saved-run-delete-result");
    assert!(
        said.contains("Its findings, reports and any checkout stay."),
        "{said}"
    );
    assert!(
        !session_path(FIRST).exists() && !session_path(SECOND).exists(),
        "both session files are gone"
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.saved-run-delete-button')"),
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
