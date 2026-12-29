#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #780 round 2 ruling: the run clock a test can fix (`CAMERATA_TEST_CLOCK`) stays in the shipped
//! binary, but a client inspection refuses while it is set, the same way a client inspection
//! refuses on a build it cannot name (`client_start_refusal`). So no client package is ever dated
//! by a test clock. Synthetic data only; no model is asked and nothing is sent anywhere.
//!
//! * `camerata inspect` for a client, started by the real binary with the clock set, refuses at
//!   once in plain words: no run is saved and no package is written.
//! * A saved client run resumed with the clock set refuses the same way, before any key lookup.
//! * An internal run is not refused (the midnight tests in `inspect_kill_resume_e2e` are internal
//!   and set the clock on every run).

use std::path::Path;

use camerata::inspect_cmd::{resume_inspect, InspectArgs, Seams};
use camerata_server::run_clock::TEST_CLOCK_ENV;

const FIXED: &str = "2026-12-04T23:59:30Z";
const REFUSAL: &str = "CAMERATA_TEST_CLOCK is set";

fn git_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "T"]);
    std::fs::write(dir.path().join("a.rs"), "fn main() {}\n").unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "one"]);
    dir
}

fn saved_runs(state: &Path) -> usize {
    std::fs::read_dir(state.join("camerata/runs"))
        .map(|d| d.count())
        .unwrap_or(0)
}

/// The real binary, for a client, with the test clock set: refused in plain words before any run
/// is saved or any package is written.
#[test]
fn a_client_inspection_started_by_the_binary_refuses_while_the_test_clock_is_set() {
    let state = tempfile::tempdir().unwrap();
    let repo = git_repo();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("client.zip");
    let output = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["inspect", "--backend", "api", "--realtime", "--full"])
        .args(["--client", "Example Client Ltd", "--repo-name", "acme/one"])
        .arg("--repo")
        .arg(repo.path())
        .arg("--export")
        .arg(&export)
        .env("CAMERATA_STATE_DIR", state.path())
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env_remove("ANTHROPIC_API_KEY")
        .env(TEST_CLOCK_ENV, FIXED)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(stderr.contains(REFUSAL), "{stderr}");
    assert!(
        stderr.contains("A client inspection is never dated by a test clock"),
        "{stderr}"
    );
    assert!(!export.exists(), "no package was written");
    assert_eq!(saved_runs(state.path()), 0, "no run was saved");
}

fn client_args(repo: &Path, export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: vec!["acme/one".to_string()],
        export: export.to_path_buf(),
        backend: camerata_server::llm::ProjectBackend::Api,
        batch: false,
        realtime: true,
        model: None,
        calibration_model: None,
        fix_model: None,
        clone_judge_model: None,
        group_review_model: None,
        dup_check_model: None,
        rule_fit_model: None,
        escalation_rate: None,
        escalation_floor: None,
        full: true,
        verbose: false,
        max_cost_usd: None,
        efficiency: Vec::new(),
        client: "Example Client Ltd".to_string(),
        client_engagement: true,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    }
}

/// A saved client run, resumed with the test clock set: refused before any key lookup, so the
/// resume's finish (the date version 1 is sealed by) never reads the test clock.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_saved_client_run_resumed_while_the_test_clock_is_set_is_refused() {
    use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let repo = git_repo();
    let out = tempfile::tempdir().unwrap();
    {
        let _clock = camerata_test_env::EnvGuard::remove(TEST_CLOCK_ENV);
        let args = client_args(repo.path(), &out.path().join("client.zip"));
        RunStore::create(NewRun {
            pin: camerata_server::run_store::engine_pin::EnginePin::for_run(
                None,
                &Default::default(),
            ),
            rules: None,
            project_key: camerata_server::scan_cache::state_dir::repo_state_key(repo.path()),
            repos: vec![("acme/one".to_string(), repo.path().to_path_buf())],
            models: ModelsRecord {
                audit: "claude-a".to_string(),
                calibration: "claude-a".to_string(),
                fix: "claude-a".to_string(),
                backend: "api".to_string(),
                mode: "parallel".to_string(),
                resolved: true,
                group_review: String::new(),
                finder: String::new(),
                finder_model: String::new(),
                scan_exclusions: Vec::new(),
                finder_rule_index: false,
                compare_app_and_server: false,
                app_and_server_nothing_to_compare: false,
                compare_app_and_database: false,
                trace_open_questions: false,
            },
            ai_scan_key: Default::default(),
            args: serde_json::to_value(&args).unwrap(),
            estimate_usd: None,
            include_alternatives: false,
            origin: RunOrigin::Cli,
            restarted_from: None,
            project_id: None,
        })
        .expect("the client run is saved");
    }
    let _clock = camerata_test_env::EnvGuard::set(TEST_CLOCK_ENV, FIXED);
    let err = resume_inspect(
        "latest",
        &[repo.path().to_path_buf()],
        None,
        None,
        false,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: None,
            preflight_sink: &|_| {},
            tools: None,
        },
    )
    .await
    .expect_err("refused");
    assert!(err.to_string().contains(REFUSAL), "{err}");
}
