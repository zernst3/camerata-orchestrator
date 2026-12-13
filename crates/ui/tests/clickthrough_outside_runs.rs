#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #906 and #1135, clicked through on the whole-app harness (#757): the Projects home lists the
//! saved command line runs that sit outside every project in one table, and **Delete source**
//! removes a run's Claude Code session files.
//!
//! The table at scale (#1135): a seeded state folder holds 500 outside runs of mixed status. The
//! default view shows the complete runs only, with the count; search finds one run by its
//! repository name; the status filter shows the runs that did not finish and the one whose record
//! cannot be read (#997); and a bulk Delete source removes the session files of 3 runs after the
//! confirmation, with the count. Run it with `scripts/clickthrough.sh outside`.
//!
//! One row (#906): the server in this process gets a Claude Code session folder of its own (an environment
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
/// sentinel a deletion must remove. Complete, so the default view lists it.
fn plant_a_run_outside(project: &SeededProject) {
    let folder = project.data.join("stray").join("widget");
    std::fs::create_dir_all(&folder).unwrap();
    let store = create_run(&folder, "acme/widget", "cli");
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
    // The run's own process is done: its lock is let go, and it ended complete.
    let dir = store.dir().to_path_buf();
    drop(store);
    patch_run(&dir, "complete", "2026-12-08T09:00:00Z");
}

/// A saved command line run over the repository `name` in `folder`, on `backend`, with no
/// project. Left as `RunStore::create` leaves it (its process gone, so it reads interrupted).
fn create_run(folder: &std::path::Path, name: &str, backend: &str) -> std::sync::Arc<RunStore> {
    let controls = camerata_server::cost_cap::RunControls::default();
    RunStore::create(NewRun {
        project_key: "cli-outside".to_string(),
        repos: vec![(name.to_string(), folder.to_path_buf())],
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
    .expect("the run folder")
}

/// Rewrite a run's record: its status (`complete`, `incomplete`) and when it started. The record
/// is what the list reads; nothing else about the run changes.
fn patch_run(dir: &std::path::Path, status: &str, started: &str) {
    let path = dir.join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    record["status"] = serde_json::json!(status);
    record["created_at"] = serde_json::json!(started);
    record["updated_at"] = serde_json::json!(started);
    std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();
}

/// The path of a POST the page sent since `mark`.
fn posts_since(stack: &Stack, mark: usize) -> Vec<String> {
    stack
        .requests_since(mark)
        .into_iter()
        .filter(|r| r.method == "POST")
        .map(|r| r.path().to_string())
        .collect()
}

/// Set an input's or a select's value the way a person's edit does, and tell the page.
fn set_field(stack: &Stack, selector: &str, event: &str, value: &str) {
    stack.wait_for(
        &format!("{selector} to exist"),
        &format!("!!document.querySelector({})", support::js_str(selector)),
    );
    stack.js(&format!(
        "(() => {{ const el = document.querySelector({sel}); el.value = {val}; \
         el.dispatchEvent(new Event({event}, {{ bubbles: true }})); return el.value; }})()",
        sel = support::js_str(selector),
        val = support::js_str(value),
        event = support::js_str(event),
    ));
}

#[test]
#[serial_test::serial(process_env)]
fn the_projects_home_lists_a_run_outside_every_project_and_deletes_its_session_files() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_a_run_outside));
    assert!(session_path(FIRST).exists() && session_path(SECOND).exists());

    // The row in the table, under its heading on the Projects home, with both actions.
    stack.wait_text(
        ".outside-runs .outside-runs-title",
        "Command line runs outside every project",
    );
    stack.wait_text(".outside-runs-count", "1 complete run, 1 in all");
    let row = stack.text(".outside-run-row");
    for want in ["acme/widget", "complete", "Claude Code subscription", "2"] {
        assert!(row.contains(want), "{want:?} in the row: {row}");
    }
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
        ".outside-runs-confirm .saved-run-delete-confirm",
        "Camerata will remove the Claude Code session files this run left on this machine",
    );
    assert!(
        posts_since(&stack, before).is_empty(),
        "asking sends nothing"
    );
    assert!(session_path(FIRST).exists() && session_path(SECOND).exists());

    // The second click removes them, the result line says so and the row is read again.
    stack.click(
        ".outside-runs-confirm .saved-run-delete-confirm-button",
        "Delete source code",
    );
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
    stack.wait_for(
        "the row to be read again",
        "!document.querySelector('.outside-run-row .saved-run-delete-button')",
    );
    let posts = posts_since(&stack, before);
    assert_eq!(posts.len(), 1, "{posts:?}");
    assert!(
        posts[0].starts_with("/api/inspections/") && posts[0].ends_with("/delete-source"),
        "{posts:?}"
    );
}

/// How many runs of each kind the 500-run seed holds.
const COMPLETE: usize = 140;
const DID_NOT_FINISH: usize = 200;
const INTERRUPTED: usize = 159;
const UNREADABLE: usize = 1;
const TOTAL: usize = COMPLETE + DID_NOT_FINISH + INTERRUPTED + UNREADABLE;

/// Session ids for the runs the bulk delete removes (valid session ids, one per run).
const BULK_SESSIONS: [&str; 3] = [
    "7a1d2c3a-3333-4333-8444-000000000001",
    "7a1d2c3a-3333-4333-8444-000000000002",
    "7a1d2c3a-3333-4333-8444-000000000003",
];

fn bulk_session_path(n: usize) -> PathBuf {
    claude_dir()
        .join("-work-bulk")
        .join(format!("{}.jsonl", BULK_SESSIONS[n]))
}

/// A state folder of 500 command line runs outside every project, of mixed status and each
/// started a minute after the last (so the order on screen is known):
/// - 140 complete: `acme/complete-NNN`, `acme/needle-widget` (the one the search finds) and
///   `acme/bulk-a`, `acme/bulk-b`, `acme/bulk-c` (each with a session on disk);
/// - 200 that did not finish, named like the leftovers the owner saw (`.tmpXXXXXX` and
///   `acme/acme-app`);
/// - 159 interrupted;
/// - 1 whose record cannot be read but that keeps a list of sessions.
fn plant_500_runs(project: &SeededProject) {
    let folder = project.data.join("stray").join("many");
    std::fs::create_dir_all(&folder).unwrap();
    // One minute apart, so the newest run is the last one planted.
    let minute = |i: usize| format!("2026-11-01T{:02}:{:02}:00Z", i / 60, i % 60);
    let mut n = 0usize;
    let mut plant = |name: String, status: &str, sessions: &[&str], session_dir: &str| {
        let store = create_run(&folder, &name, "cli");
        if !sessions.is_empty() {
            let sink = camerata_server::session_lists::sink_for_run(Some(&store));
            for id in sessions {
                sink.try_record(ModelSession {
                    session_id: (*id).to_string(),
                    cwd: folder.to_string_lossy().into_owned(),
                    created_at: "2026-11-01T00:00:00Z".to_string(),
                })
                .expect("the list is written before the call");
                let file = claude_dir().join(session_dir).join(format!("{id}.jsonl"));
                std::fs::create_dir_all(file.parent().unwrap()).unwrap();
                std::fs::write(file, "the prompt, with CLIENT-SOURCE-SENTINEL").unwrap();
            }
        }
        let dir = store.dir().to_path_buf();
        drop(store);
        n += 1;
        patch_run(&dir, status, &minute(n));
        dir
    };
    for i in 0..(COMPLETE - 4) {
        plant(
            format!("acme/complete-{i:03}"),
            "complete",
            &[],
            "-work-none",
        );
    }
    plant(
        "acme/needle-widget".to_string(),
        "complete",
        &[],
        "-work-none",
    );
    for (k, tag) in ["a", "b", "c"].into_iter().enumerate() {
        plant(
            format!("acme/bulk-{tag}"),
            "complete",
            &[BULK_SESSIONS[k]],
            "-work-bulk",
        );
    }
    for i in 0..DID_NOT_FINISH {
        let name = if i % 2 == 0 {
            format!(".tmpIo{i:04}")
        } else {
            "acme/acme-app".to_string()
        };
        plant(name, "incomplete", &[], "-work-none");
    }
    for i in 0..INTERRUPTED {
        plant(format!(".tmpXy{i:04}"), "running", &[], "-work-none");
    }
    // One run whose record cannot be read but that keeps its list of sessions (#997).
    let unreadable = plant(
        "acme/unreadable-one".to_string(),
        "complete",
        &[SECOND],
        "-work-widget",
    );
    std::fs::write(unreadable.join("run.json"), b"{ not json").unwrap();
    assert_eq!(n, TOTAL);
}

/// #1135 at the size the owner works at: 500 runs outside every project. The default view is the
/// complete runs with the count; search finds one by its repository name; the status filter shows
/// the runs that did not finish and the unreadable one; and a bulk Delete source removes the
/// session files of 3 runs after one confirmation that names the count.
#[test]
#[serial_test::serial(process_env)]
fn five_hundred_runs_outside_every_project_are_one_searchable_filtered_table() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_500_runs));

    // The default view: the complete runs only, newest first, with the count.
    stack.wait_text(
        ".outside-runs-count",
        &format!("{COMPLETE} complete runs, {TOTAL} in all"),
    );
    assert_eq!(
        stack.text(".outside-runs-lede").trim(),
        "Runs made on the command line over folders no project holds. Import a complete run into a project with the same repositories."
    );
    let rows = stack.js_string(
        "JSON.stringify([...document.querySelectorAll('.outside-run-row')].map(r => r.innerText))",
    );
    let rows: Vec<String> = serde_json::from_str(&rows).unwrap();
    assert!(!rows.is_empty(), "the table draws rows");
    for row in &rows {
        assert!(
            row.contains("complete"),
            "only complete runs by default: {row}"
        );
        assert!(
            !row.contains("did not finish")
                && !row.contains("interrupted")
                && !row.contains("unreadable"),
            "{row}"
        );
        assert!(
            row.contains("Import into a project"),
            "Import stays on each complete row: {row}"
        );
    }
    assert!(
        rows[0].contains("acme/bulk-c"),
        "the newest complete run is first: {}",
        rows[0]
    );
    assert!(
        rows.len() <= 50,
        "a page draws at most 50 rows, not the {COMPLETE} complete runs: {}",
        rows.len()
    );
    // The table's own footer pages the 140 complete runs at 50: three pages.
    let footer = stack.text(".outside-runs-table");
    assert!(
        footer.contains("140 rows") && footer.contains("1 of 3"),
        "pagination at 50: {footer}"
    );

    // Search finds one run by its repository name; the count says one matches.
    set_field(&stack, ".outside-runs-search", "input", "needle");
    stack.wait_text(
        ".outside-runs-count",
        &format!("1 complete run matches, {TOTAL} in all"),
    );
    stack.wait_for(
        "only the needle's row",
        "document.querySelectorAll('.outside-run-row').length === 1 \
         && document.querySelector('.outside-run-row').innerText.includes('acme/needle-widget')",
    );
    set_field(&stack, ".outside-runs-search", "input", "");
    stack.wait_text(
        ".outside-runs-count",
        &format!("{COMPLETE} complete runs, {TOTAL} in all"),
    );

    // The status filter shows the runs that did not finish.
    set_field(&stack, ".outside-runs-status", "change", "did not finish");
    stack.wait_text(
        ".outside-runs-count",
        &format!("{DID_NOT_FINISH} runs that did not finish, {TOTAL} in all"),
    );
    let rows = stack.js_string(
        "JSON.stringify([...document.querySelectorAll('.outside-run-row')].map(r => r.innerText))",
    );
    let rows: Vec<String> = serde_json::from_str(&rows).unwrap();
    assert!(!rows.is_empty());
    for row in &rows {
        assert!(row.contains("did not finish"), "{row}");
        assert!(
            !row.contains("Import into a project"),
            "no import on a run that did not finish: {row}"
        );
    }
    // The unreadable run is one filter click away too, with its note and Delete source.
    set_field(&stack, ".outside-runs-status", "change", "unreadable");
    stack.wait_text(
        ".outside-runs-count",
        &format!("{UNREADABLE} unreadable run, {TOTAL} in all"),
    );
    stack.wait_text(".outside-run-row", "run record could not be read");
    assert_eq!(
        stack
            .text(".outside-run-row .saved-run-delete-button")
            .trim(),
        "Delete source"
    );

    // Bulk Delete source: the three bulk runs, selected together.
    set_field(&stack, ".outside-runs-status", "change", "complete");
    set_field(&stack, ".outside-runs-search", "input", "bulk-");
    stack.wait_text(
        ".outside-runs-count",
        &format!("3 complete runs match, {TOTAL} in all"),
    );
    for n in 0..3 {
        assert!(bulk_session_path(n).exists());
    }
    stack.click(".outside-runs-table thead input[type=checkbox]", "");
    stack.wait_text(".outside-runs-bulk-delete", "Delete source (3)");
    let before = stack.mark();
    stack.click(".outside-runs-bulk-delete", "Delete source (3)");
    stack.wait_text(
        ".outside-runs-confirm .saved-run-delete-confirm",
        "Camerata will remove the Claude Code session files these 3 runs left on this machine",
    );
    assert!(
        posts_since(&stack, before).is_empty(),
        "asking sends nothing"
    );
    for n in 0..3 {
        assert!(
            bulk_session_path(n).exists(),
            "nothing is removed before the confirmation"
        );
    }
    stack.click(
        ".outside-runs-confirm .saved-run-delete-confirm-button",
        "Delete source code",
    );
    stack.wait_text(
        ".saved-run-delete-result",
        "The Claude Code session files of 3 runs were removed from this machine.",
    );
    for n in 0..3 {
        assert!(
            !bulk_session_path(n).exists(),
            "run {n}'s session file is gone"
        );
    }
    let posts = posts_since(&stack, before);
    assert_eq!(posts.len(), 3, "one delete per run: {posts:?}");
    assert!(
        posts
            .iter()
            .all(|p| p.starts_with("/api/inspections/") && p.ends_with("/delete-source")),
        "{posts:?}"
    );
    // The rows are read again: none of the three offers Delete source any more.
    stack.wait_for(
        "the three rows to be read again",
        "!document.querySelector('.outside-run-row .saved-run-delete-button')",
    );
    // The other runs' sessions are untouched: the unreadable run's session is still on disk.
    assert!(session_path(SECOND).exists());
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
