#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #889, clicked through on the whole-app harness (#757): **Finish deleting** on the card of a repo
//! whose source is gone but whose deletion left a Claude Code session file behind.
//!
//! The server in this process gets a Claude Code session folder of its own (an environment
//! variable of this binary, so no other lane changes). The seed saves a command line run over the
//! seeded repository with a list of two sessions and a session file for each, makes the folder of
//! the second unwritable and deletes the repo's source through the server: the checkout goes, the
//! second session stays, and the deletion record says so. The test then makes the folder writable
//! again and opens the Repository Workspace. It reads the card and clicks **Finish deleting**. It
//! types the repository name and clicks the confirm. It then reads the line the card keeps after
//! it reloads and checks the files on disk. Run it with `scripts/clickthrough.sh`.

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

use std::os::unix::fs::PermissionsExt;

use support::{Screen, Seed, SeededProject, Stack};

/// The Inspection tab, where the seeded project lands.
const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The Repository Workspace, with a card for each repository of the project.
const WORKSPACE: Screen = Screen {
    tab: "Repository Workspace",
    shows: (".h1", "Repository Workspace"),
    boot_reads: &[],
};

const FIRST: &str = "6f1d2c3a-1111-4222-8333-444455556666";
const SECOND: &str = "6f1d2c3a-1111-4222-8333-777788889999";

fn claude_dir() -> PathBuf {
    PathBuf::from(std::env::var_os(app_server::CLAUDE_DIR_ENV).expect("the lane sets it"))
}

/// The second session sits in a folder of its own, so only it can be made unremovable.
fn session_path(id: &str) -> PathBuf {
    let folder = if id == SECOND {
        "-work-stuck"
    } else {
        "-work-acme"
    };
    claude_dir().join(folder).join(format!("{id}.jsonl"))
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

/// The seed: the run and its sessions, then a delete of the repo's source that cannot remove the
/// second session (its folder is made unwritable for the call), then the folder is let go again.
fn plant_and_partly_delete(project: &SeededProject) {
    plant_a_run(project);
    let stuck = session_path(SECOND).parent().unwrap().to_path_buf();
    std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o555)).unwrap();
    let (status, text) = support::post_json(
        &format!("{}/repos/acme%2Fportal/source/delete", project.api),
        &serde_json::json!({ "confirm": "acme/portal", "include_uncommitted": true }),
    );
    std::fs::set_permissions(&stuck, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        text.contains("\"partial\""),
        "the first delete leaves a session behind ({status}): {text}"
    );
    assert!(!session_path(FIRST).exists(), "the first session is gone");
    assert!(session_path(SECOND).exists(), "the second one is stuck");
}

#[test]
#[serial_test::serial(process_env)]
fn finish_deleting_removes_the_session_file_the_first_delete_left() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_and_partly_delete));
    stack.open_project("Acme Portal", &INSPECTION);
    stack.open_screen(&WORKSPACE);

    // The card reads deleted, and offers the action because a session was left.
    stack.wait_text(".ws-repo-source", "Source deleted");
    assert_eq!(
        stack.text(".finish-deleting-button").trim(),
        "Finish deleting"
    );

    // The first click asks; nothing is sent and the session stays.
    let before = stack.mark();
    stack.click(".finish-deleting-button", "Finish deleting");
    stack.wait_text(".finish-deleting-confirm", "Camerata will remove the rest");
    assert!(
        stack
            .requests_since(before)
            .into_iter()
            .all(|r| r.method != "POST"),
        "asking sends nothing"
    );
    assert!(
        stack
            .js_bool("document.querySelector('.finish-deleting-confirm-button').disabled === true"),
        "the confirm waits for the name"
    );

    // The right name enables it; the click removes the session and the line says so.
    stack.type_into(".finish-deleting-input", "", "acme/portal");
    stack.wait_for(
        "the confirm to enable",
        "document.querySelector('.finish-deleting-confirm-button').disabled === false",
    );
    stack.click(".finish-deleting-confirm-button", "Finish deleting");
    // The card reloads (the control is gone once nothing is left) and keeps the line.
    stack.wait_text(
        ".ws-repo-msg",
        "The remaining Claude Code session files were removed from this machine.",
    );
    assert!(
        !session_path(SECOND).exists(),
        "the stuck session is removed"
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.finish-deleting-button')"),
        "the action is gone once nothing is left"
    );
    // The card's record is still the first one, with its checkout line, now showing both attempts.
    let record_link = stack.text(".ws-repo-source-summary");
    assert!(record_link.contains("record del-"), "{record_link}");
    let posts: Vec<String> = stack
        .requests_since(before)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect();
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(posts[0].ends_with("/source/delete"), "{posts:?}");
}
