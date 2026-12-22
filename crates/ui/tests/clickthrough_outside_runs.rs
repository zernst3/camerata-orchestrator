#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #906, #1135 and #1557, clicked through on the whole-app harness (#757): the Projects home
//! lists the saved runs that sit outside every project in one table, a page at a time, and
//! **Delete source** removes a run's Claude Code session files.
//!
//! The table at scale (#1135): a seeded state folder holds 500 outside runs of mixed status. The
//! default view shows the complete runs only, with the count, 50 rows a page (the server pages
//! them, #1557); search finds one run by its repository name; the status filter shows the runs
//! that did not finish and the one whose record cannot be read (#997); and a bulk Delete source
//! removes the session files of 3 runs after the confirmation, with the count.
//!
//! One row (#906): the server in this process gets a Claude Code session folder of its own (an
//! environment variable of this binary, so no other lane changes). The seed saves a command line
//! run over a folder the seeded project does not hold, with a list of two sessions and a session
//! file for each. The test reads the run's row on the Projects home, clicks **Delete source**,
//! reads the confirmation, clicks **Delete source code**, reads the result line, checks the files
//! on disk and reads the row again.
//!
//! Who owns a run (#1557): a command line run over the seeded project's own repository that
//! records no project is not on the project's Inspection screen; it is in the table outside every
//! project. And at the owner's scale, 12,000 leftover app runs with no project: the table and the
//! project's Inspection screen each open within a fixed budget, measured to the event that shows
//! the list; the project lists none of them; **Delete runs** removes the 50 rows ticked and
//! **Delete all matching** the 100 runs a search matches, each only after its confirmation.
//!
//! The import (#1557): the table is the only place in the app to bring a command line run into a
//! project, so a complete run is imported from its row with the mouse: a refusal is read whole,
//! then the import goes through and the run leaves the list.
//!
//! Run it with `scripts/clickthrough.sh outside`.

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
        "Runs outside every project",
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
        "Saved runs no project in this data folder owns, from the command line or the app. Import a complete command line run into a project with the same repositories."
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
    // The server pages the 140 complete runs at 50 (#1557): the line under the table says which
    // rows the page holds, and Next reads the next page.
    stack.wait_text(".outside-runs-page", "Rows 1 to 50 of 140");
    stack.click(".outside-runs-next", "Next");
    stack.wait_text(".outside-runs-page", "Rows 51 to 100 of 140");
    assert!(
        !stack.text(".outside-run-row").contains("acme/bulk-c"),
        "the second page holds older runs"
    );
    stack.click(".outside-runs-previous", "Previous");
    stack.wait_text(".outside-runs-page", "Rows 1 to 50 of 140");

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

/// #1557: a command line run over the seeded project's repository that records no project and was
/// never imported belongs to no project. It is not on the project's Inspection screen (before, it
/// had a row there with **Import into a project**); it is in the table of runs outside every
/// project on the Projects home, one status filter away (it did not finish).
#[test]
#[serial_test::serial(process_env)]
fn a_command_line_run_over_the_projects_repository_is_listed_outside_not_on_the_project() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_a_run_of_the_project));

    // On the Projects home: listed outside every project, as interrupted.
    stack.wait_text(".outside-runs-count", "0 complete runs, 1 in all");
    set_field(&stack, ".outside-runs-status", "change", "interrupted");
    stack.wait_text(".outside-runs-count", "1 interrupted run, 1 in all");
    let row = stack.text(".outside-run-row");
    assert!(
        row.contains("acme/portal") && row.contains("interrupted"),
        "{row}"
    );

    // On the project's Inspection screen: no row for it, and no heading of runs to import.
    stack.open_project("Acme Portal", &INSPECTION);
    let page = stack.page_text();
    assert!(
        !page.contains("Command line runs to import into this project"),
        "{page}"
    );
    assert!(
        !stack.js_bool("!!document.querySelector('.saved-inspection-import-row')"),
        "no import row on the project's screen"
    );
}

/// The run the import test brings into the seeded project.
const IMPORT_RUN: &str = "run-acme-20261126-0003";

/// A complete command line run over the seeded project's repository (Rust), saved as `camerata
/// inspect` saves it, so the app can import it: the rules it ran with, a record whose fingerprint
/// is that selection's and a sealed report of three findings.
fn plant_a_complete_run_of_the_project(_: &SeededProject) {
    use camerata_server::onboard::{AuditedRef, Finding, ScanReport};
    const REPO: &str = "acme/portal";
    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
    let rules = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(camerata_rules::load_corpus_lenient(
            &camerata_rules::corpus_path(),
        ))
        .0;
    let stack = camerata_server::onboard::RepoStack {
        repo: REPO.to_string(),
        languages: vec!["Rust".to_string()],
        frameworks: Vec::new(),
        ai_signals: Vec::new(),
        chain_libraries: Vec::new(),
    };
    let selected = camerata_server::onboard::curated_rule_selection(
        &camerata_server::onboard::propose_rules_from_library(
            &rules,
            &[(
                REPO.to_string(),
                camerata_server::onboard::propose::domains_for_stack(&stack),
            )],
        ),
    );
    let scanned = camerata_server::onboard::inspectable_rules_for_scan(&selected, Some(&rules));
    let record_fp =
        camerata_server::scan_cache::AiScanKey::new("claude-sonnet-5-5", None, &selected)
            .directives_fingerprint;
    let report_fp =
        camerata_server::scan_cache::rules_fingerprint_with_content(scanned.iter().map(|r| {
            (
                r.id.as_str(),
                r.repos.as_slice(),
                rules
                    .get_by_id(&r.id)
                    .map(camerata_rules::Rule::content_hash),
            )
        }));
    let dir = camerata_server::run_store::runs_dir().join(IMPORT_RUN);
    std::fs::create_dir_all(&dir).unwrap();
    camerata_server::run_store::rule_snapshot::write_in(&dir, &rules).unwrap();
    let record = serde_json::json!({
        "schema": camerata_server::run_store::STORE_SCHEMA_VERSION,
        "run_id": IMPORT_RUN,
        "created_at": "2026-11-26T20:00:00Z", "updated_at": "2026-11-26T20:40:00Z",
        "status": "complete", "origin": "cli", "attempt": 1,
        "engine_version": camerata_server::run_store::engine_version(),
        "pin": {
            "build": {
                "version": env!("CARGO_PKG_VERSION"), "commit": "c".repeat(40), "dirty": false,
                "prompt_schema": 1, "clone_prompt_schema": 1
            },
            "corpus_version": camerata_rules::corpus_version(&rules),
            "clone_judge_model": "claude-haiku-5-5"
        },
        "project_key": "acme-portal-1234abcd",
        "repos": [{
            "name": REPO, "dir": "/work/acme-portal", "commit": COMMIT, "clean": true,
            "tree_at_start": "tree-digest"
        }],
        "models": {
            "audit": "claude-sonnet-5-5", "calibration": "claude-sonnet-5-5",
            "fix": "claude-haiku-5-5", "backend": "api", "mode": "parallel"
        },
        "rules_fingerprint": record_fp,
        "ai_scan_key": {
            "audit_model": "claude-sonnet-5-5", "calibration_model": "",
            "prompt_schema_version": 1, "directives_fingerprint": record_fp
        },
        "nonce_seed": "00", "args": {}, "plan": []
    });
    std::fs::write(dir.join("run.json"), serde_json::to_vec(&record).unwrap()).unwrap();
    let mut report = ScanReport::gated(&[REPO.to_string()]);
    report.gated = false;
    report.message = None;
    report.run_id = Some(IMPORT_RUN.to_string());
    report.provenance.camerata_version = env!("CARGO_PKG_VERSION").to_string();
    report.provenance.rules_fingerprint = report_fp;
    report.provenance.audited_rule_ids = scanned.iter().map(|r| r.id.clone()).collect();
    report.stacks = vec![stack];
    report.provenance.started_at = "2026-11-26T20:00:00Z".to_string();
    report.provenance.finished_at = "2026-11-26T20:40:00Z".to_string();
    report.provenance.audited_refs = vec![AuditedRef {
        repo: REPO.to_string(),
        sha: Some(COMMIT.to_string()),
        ..AuditedRef::default()
    }];
    for i in 0..3 {
        report.findings.push(Finding {
            repo: REPO.to_string(),
            path: format!("src/q{i}.rs"),
            line: 10 + i,
            rule_id: "SEC-NO-RAW-SQL-CONCAT-1".to_string(),
            severity: "high".to_string(),
            snippet: format!("query(\"select\" + {i})"),
            detail: "Title. The query is built from a request field.".to_string(),
            ..Finding::default()
        });
    }
    camerata_server::run_store::write_report(
        &dir.join(camerata_server::run_store::REPORT_FILE),
        &report.seal(),
    )
    .unwrap();
}

/// Two complete runs: one over the seeded project's repository (which imports) and one that kept
/// no rules (which is refused).
fn plant_runs_to_import(project: &SeededProject) {
    plant_a_run_outside(project);
    plant_a_complete_run_of_the_project(project);
}

/// The table is the only place in the app where a command line run is brought into a project, so
/// the whole import is done with the mouse in a real window: **Import into a project** on the
/// row, the choice, **Import**, a refusal that can be read whole, **Cancel**, and the import of
/// the other run, which then leaves the list.
#[test]
#[serial_test::serial(process_env)]
fn a_complete_run_is_imported_from_its_row_with_the_mouse_and_a_refusal_is_read_whole() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_runs_to_import));
    stack.wait_text(".outside-runs-count", "2 complete runs, 2 in all");

    // The run over acme/widget kept no rules, so it cannot be imported: refused, with the reason
    // and the way on.
    let before = stack.mark();
    stack.click_in(
        ".outside-run-row",
        "acme/widget",
        ".outside-run-import-button",
    );
    stack.wait_text(".outside-run-import-confirm", "Import");
    assert!(
        posts_since(&stack, before).is_empty(),
        "opening the choice sends nothing"
    );
    stack.click(".outside-run-import-confirm", "Import");
    stack.wait_text(".outside-run-import-refusal", "cannot be imported");
    // Every part of the refusal is on screen: the point at each end of its box is its own.
    assert!(
        stack.js_bool(
            "(() => { const e = document.querySelector('.outside-run-import-refusal'); \
             const r = e.getBoundingClientRect(); \
             const own = (x, y) => { const at = document.elementFromPoint(x, y); \
               return !!at && (at === e || e.contains(at)); }; \
             return own(r.left + 2, r.top + 2) && own(r.right - 2, r.top + 2) \
               && own(r.left + 2, r.bottom - 2) && own(r.right - 2, r.bottom - 2) \
               && e.scrollWidth <= e.clientWidth; })()"
        ),
        "the refusal is read whole"
    );
    stack.click(".outside-run-import-cancel", "Cancel");
    stack.wait_for(
        "the choice to close",
        "!document.querySelector('.outside-run-import-confirm')",
    );

    // The run over the project's repository goes in and leaves the list.
    stack.click_in(
        ".outside-run-row",
        "acme/portal",
        ".outside-run-import-button",
    );
    stack.click(".outside-run-import-confirm", "Import");
    stack.wait_text(".outside-run-import-result", "Imported");
    stack.wait_text(".outside-runs-count", "1 complete run, 1 in all");
    assert!(!stack.text(".outside-runs-table").contains("acme/portal"));
    let posts = posts_since(&stack, before);
    assert_eq!(posts.len(), 2, "one request per Import: {posts:?}");
}

/// How many leftover app runs the scale seed plants, and how many of them carry the name the
/// "Delete all matching" search finds.
const LEFTOVERS: usize = 12_000;
const NEEDLES: usize = 100;

/// How long the Inspection screen and the table outside every project may take to open over
/// 12,000 runs: from the click (or the page load) to the event that says the screen has its list.
const OPEN_BUDGET: std::time::Duration = std::time::Duration::from_secs(20);

/// 12,000 small leftover app runs with no project, as the owner's machine held (#1557): on another
/// build, over the seeded project's own repository `acme/portal` (so before #1557 every one was
/// listed under the project with "Start again on this build"), each its own run folder. The
/// oldest 100 are named `acme/needle-NNNNN` for the search (so the newest page, which "Delete
/// runs" takes, holds none of them). One real run is made and its record copied with
/// a new id; nothing else of a run is needed to list it.
fn plant_12000_leftovers(project: &SeededProject) {
    let store = create_run(project.clone, "acme/portal", "cli");
    let template_dir = store.dir().to_path_buf();
    drop(store);
    let runs = template_dir.parent().unwrap().to_path_buf();
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(template_dir.join("run.json")).unwrap()).unwrap();
    std::fs::remove_dir_all(&template_dir).unwrap();
    record["origin"] = serde_json::json!("cockpit");
    record["project_id"] = serde_json::Value::Null;
    record["status"] = serde_json::json!("incomplete");
    record["pin"]["build"]["commit"] = serde_json::json!("b".repeat(40));
    for i in 0..LEFTOVERS {
        let id = format!("20261202T{:06}Z-left{i:05}", i % 240_000);
        let mut one = record.clone();
        one["run_id"] = serde_json::json!(id);
        one["created_at"] = serde_json::json!(format!(
            "2026-12-02T{:02}:{:02}:{:02}Z",
            (i / 3600) % 24,
            (i / 60) % 60,
            i % 60
        ));
        if i < NEEDLES {
            one["repos"][0]["name"] = serde_json::json!(format!("acme/needle-{i:05}"));
        }
        let dir = runs.join(&id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("run.json"), serde_json::to_vec(&one).unwrap()).unwrap();
    }
}

/// The run folders left of the leftovers, in the runs folder the seed planted them in (this
/// process's state folder, which the in-process server reads too).
fn leftover_folders() -> usize {
    std::fs::read_dir(camerata_server::run_store::runs_dir())
        .unwrap()
        .filter_map(Result::ok)
        .filter(|e| e.file_name().to_string_lossy().contains("-left"))
        .count()
}

/// #1557 at the owner's scale: 12,000 leftover runs with no project. The table outside every
/// project opens within the budget with the count of all of them, a page of 50 at a time; the
/// project's Inspection screen opens within the budget and lists none of them (no "did not
/// finish", no "Start again on this build"); "Delete runs" removes the rows selected, and "Delete
/// all matching" removes every run a search matches, each only after its confirmation.
#[test]
#[serial_test::serial(process_env)]
fn twelve_thousand_leftover_runs_open_within_the_budget_and_are_deleted_only_as_chosen() {
    let claude = tempfile::tempdir().unwrap();
    let _env = camerata_test_env::EnvGuard::set(app_server::CLAUDE_DIR_ENV, claude.path());
    let stack = Stack::open_app(Seed::Base.then(plant_12000_leftovers));
    assert_eq!(leftover_folders(), LEFTOVERS);

    // The Projects home, loaded again: the table's count is the event that it has its page.
    let opened = std::time::Instant::now();
    stack.reload();
    stack.wait_text(
        ".outside-runs-count",
        &format!("0 complete runs, {LEFTOVERS} in all"),
    );
    let took = opened.elapsed();
    assert!(took < OPEN_BUDGET, "the table took {took:?} to open");

    // The project's Inspection screen: its list is read (a boot read the open waits for) within
    // the budget, and holds none of the leftovers.
    let opened = std::time::Instant::now();
    stack.open_project("Acme Portal", &INSPECTION);
    let took = opened.elapsed();
    assert!(
        took < OPEN_BUDGET,
        "the Inspection screen took {took:?} to open"
    );
    let page = stack.page_text();
    for leftover in [
        "This inspection did not finish",
        "Other saved inspections of this project",
        "Start again on this build",
    ] {
        assert!(
            !page.contains(leftover),
            "{leftover:?} on the project: {page}"
        );
    }

    // Back on the Projects home (the app opens there): the leftovers are one filter away, 50 to
    // a page.
    stack.reload();
    stack.wait_text(
        ".outside-runs-count",
        &format!("0 complete runs, {LEFTOVERS} in all"),
    );
    set_field(&stack, ".outside-runs-status", "change", "did not finish");
    stack.wait_text(
        ".outside-runs-count",
        &format!("{LEFTOVERS} runs that did not finish, {LEFTOVERS} in all"),
    );
    stack.wait_text(".outside-runs-page", "Rows 1 to 50 of 12,000");
    let drawn = stack.js("document.querySelectorAll('.outside-run-row').length");
    let drawn = drawn.as_u64().unwrap_or(0);
    assert!(
        drawn > 0 && drawn <= 50,
        "the table draws the rows in view of one page of 50, never all 12,000: {drawn}"
    );

    // "Delete runs" on the page's rows: asked first, then the 50 run folders go.
    stack.click(".outside-runs-table thead input[type=checkbox]", "");
    stack.wait_text(".outside-runs-delete-runs", "Delete runs (50)");
    let before = stack.mark();
    stack.click(".outside-runs-delete-runs", "Delete runs (50)");
    stack.wait_text(
        ".outside-runs-confirm .saved-run-delete-confirm",
        "Camerata will delete these 50 runs from this machine",
    );
    assert!(
        posts_since(&stack, before).is_empty(),
        "asking sends nothing"
    );
    assert_eq!(leftover_folders(), LEFTOVERS);
    stack.click(
        ".outside-runs-confirm .saved-run-delete-confirm-button",
        "Delete runs",
    );
    stack.wait_text(
        ".saved-run-delete-result",
        "50 runs were deleted from this machine.",
    );
    assert_eq!(leftover_folders(), LEFTOVERS - 50);
    stack.wait_text(
        ".outside-runs-count",
        &format!(
            "{} runs that did not finish, {} in all",
            LEFTOVERS - 50,
            LEFTOVERS - 50
        ),
    );

    // "Delete all matching" on a search: the 100 needles, asked first with the count.
    set_field(&stack, ".outside-runs-search", "input", "needle");
    stack.wait_text(
        ".outside-runs-count",
        &format!(
            "{NEEDLES} runs that did not finish match, {} in all",
            LEFTOVERS - 50
        ),
    );
    stack.click(".outside-runs-delete-all", "Delete all 100 matching");
    stack.wait_text(
        ".outside-runs-confirm .saved-run-delete-confirm",
        "(100 runs that did not finish match)",
    );
    stack.click(
        ".outside-runs-confirm .saved-run-delete-confirm-button",
        "Delete all matching",
    );
    stack.wait_text(
        ".saved-run-delete-result",
        "100 runs were deleted from this machine.",
    );
    assert_eq!(leftover_folders(), LEFTOVERS - 50 - NEEDLES);
    let posts = posts_since(&stack, before);
    assert_eq!(
        posts,
        vec![
            "/api/inspections/outside/delete".to_string(),
            "/api/inspections/outside/delete".to_string()
        ],
        "one request per confirmed delete"
    );
}
