#![allow(clippy::unwrap_used, clippy::expect_used)]
//! #995 (product owner ruling): `camerata inspect --repo <subfolder>` refuses. A folder inside a
//! repository is not that repository: git reads it as the whole repository, so an inspection of it
//! would read and bill files outside the folder the person named. The app pauses such a project
//! (#834, PR 956); the command line agrees by refusing before any model call, exiting nonzero and
//! naming the repository root so the person can run again on it. The same root check
//! (`repo_path_rule::enclosing_root_blocking`) decides both.
//!
//! Synthetic data only: a throwaway git repository with an `acme-widgets` layout. The spawned
//! binary runs with a made-up key and every proxy variable pointed at a local listener, so an
//! attempt to reach a model would arrive there: the listener must see no connection.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Output;

/// A one-commit git repository with a `src/api` subfolder.
fn acme_widgets() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dir.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "t@example.com"]);
    g(&["config", "user.name", "T"]);
    std::fs::create_dir_all(dir.path().join("src/api")).unwrap();
    std::fs::write(
        dir.path().join("package.json"),
        r#"{"name":"acme-widgets","version":"1.0.0"}"#,
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/api/index.ts"),
        "export const run = () => 1;\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("src/index.ts"),
        "export const top = () => 2;\n",
    )
    .unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "one"]);
    dir
}

/// A local listener every proxy variable points at: a model call would connect to it.
fn trap() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let proxy = format!("http://{}", listener.local_addr().unwrap());
    (listener, proxy)
}

fn nothing_connected(listener: &TcpListener) -> bool {
    matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
}

/// `camerata inspect` over `repo`, isolated: its own state folder, offline, the made-up key
/// `key` (or none) and every proxy at `proxy`.
fn inspect(
    repo: &Path,
    export: &Path,
    state: &Path,
    proxy: &str,
    key: Option<&str>,
    extra: &[&str],
) -> Output {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.args(["inspect", "--backend", "api", "--realtime", "--full"])
        .args(["--internal", "--client", "Example Client Ltd"])
        .args(["--repo-name", "acme/widgets", "--repo"])
        .arg(repo)
        .arg("--export")
        .arg(export)
        .args(extra)
        .env("CAMERATA_STATE_DIR", state)
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env("CAMERATA_TOOLING_DIR", state.join("tooling"))
        .env_remove("NO_PROXY")
        .env_remove("no_proxy");
    match key {
        Some(key) => cmd.env("ANTHROPIC_API_KEY", key),
        None => cmd.env_remove("ANTHROPIC_API_KEY"),
    };
    for var in [
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
    ] {
        cmd.env(var, proxy);
    }
    cmd.output().unwrap()
}

fn saved_runs(state: &Path) -> usize {
    std::fs::read_dir(state.join("camerata/runs"))
        .map(|d| d.count())
        .unwrap_or(0)
}

/// The root as the check names it (symbolic links resolved, as on a Mac's temporary folder).
fn root_of(repo: &tempfile::TempDir) -> PathBuf {
    repo.path().canonicalize().unwrap()
}

/// A subfolder of a repository: refused before any model call, nonzero, naming the root and the
/// command to run on it. No run is saved and no package is written.
#[test]
fn inspect_on_a_subfolder_refuses_naming_the_repository_root() {
    let repo = acme_widgets();
    let root = root_of(&repo);
    let state = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let (listener, proxy) = trap();

    let output = inspect(
        &repo.path().join("src/api"),
        &export,
        state.path(),
        &proxy,
        Some("dummy-key-not-a-real-credential"),
        &[],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(
        stderr.contains(&format!(
            "is inside the repository at {}, not its root",
            root.display()
        )),
        "the refusal names the repository root: {stderr}"
    );
    assert!(
        stderr.contains(&format!("Run again with --repo {}", root.display())),
        "the refusal says how to run on the root: {stderr}"
    );
    assert!(
        nothing_connected(&listener),
        "something connected to the proxy: a model call was attempted"
    );
    assert!(!export.exists(), "no package was written");
    assert_eq!(saved_runs(state.path()), 0, "no run was saved");
}

/// `--plan-only` reads the same folders, so it refuses a subfolder the same way.
#[test]
fn a_plan_of_a_subfolder_is_refused_the_same_way() {
    let repo = acme_widgets();
    let root = root_of(&repo);
    let state = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (listener, proxy) = trap();

    let output = inspect(
        &repo.path().join("src/api"),
        &out.path().join("inspect.zip"),
        state.path(),
        &proxy,
        Some("dummy-key-not-a-real-credential"),
        &["--plan-only"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(
        stderr.contains(&format!("Run again with --repo {}", root.display())),
        "{stderr}"
    );
    assert!(nothing_connected(&listener));
}

/// The twin: the repository root itself is not refused. Its plan runs to the end with the figures.
#[test]
fn a_plan_of_the_repository_root_runs_normally() {
    let repo = acme_widgets();
    let state = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (listener, proxy) = trap();

    let output = inspect(
        repo.path(),
        &out.path().join("inspect.zip"),
        state.path(),
        &proxy,
        Some("dummy-key-not-a-real-credential"),
        &["--plan-only"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(!stderr.contains("not its root"), "{stderr}");
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("files admitted"),
        "the plan's figures were printed"
    );
    assert!(nothing_connected(&listener));
}

/// The twin as a real run, in process as `inspect_e2e` runs it: the repository root with no key
/// runs the deterministic floor (zero model calls) to a written package, and its `src` subfolder
/// is refused naming the root with no package written. Writing the report needs typst.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_on_the_repository_root_runs_normally() {
    use camerata::inspect_cmd::{run_inspect_with_key_presence, InspectArgs};
    let _no_dep_audit = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _no_key = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    if !camerata_test_env::typst_on_path() {
        return;
    }
    let repo = e2e_fixture_repo();
    let root = root_of(&repo);
    let out = tempfile::tempdir().unwrap();
    let args = |dir: &Path, export: &Path| InspectArgs {
        repo: dir.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend: camerata_server::llm::ProjectBackend::Api,
        batch: false,
        realtime: false,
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
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    };

    let sub_export = out.path().join("sub.zip");
    let refused = run_inspect_with_key_presence(args(&repo.path().join("src"), &sub_export), false)
        .await
        .expect_err("a subfolder is refused");
    assert!(
        format!("{refused}").contains(&format!("Run again with --repo {}", root.display())),
        "{refused}"
    );
    assert!(!sub_export.exists(), "no package for the subfolder");

    let export = out.path().join("root.zip");
    let outcome = run_inspect_with_key_presence(args(repo.path(), &export), false)
        .await
        .expect("the repository root inspects normally");
    let calls = outcome.actual_usage.as_ref().map(|u| u.calls).unwrap_or(0);
    assert_eq!(calls, 0, "no model call");
    assert!(export.is_file(), "the package was written");
}

/// The checked-in e2e fixture (a small Rust crate with a `src` folder), copied into a fresh
/// one-commit git repository, as `inspect_e2e` stages it.
fn e2e_fixture_repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo"),
        dir.path(),
    );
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
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
    dir
}

fn copy_dir(src: &Path, dest: &Path) {
    std::fs::create_dir_all(dest).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let to = dest.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &to);
        } else {
            std::fs::copy(entry.path(), to).unwrap();
        }
    }
}

/// Round 1 (EM ruling): the root check comes before the key lookup, so a client inspection of a
/// subfolder with no key saved anywhere names the root, not the missing key. A refused command
/// then never reads the Keychain.
#[test]
fn a_client_inspection_of_a_subfolder_with_no_key_names_the_root_not_the_key() {
    let repo = acme_widgets();
    let root = root_of(&repo);
    let state = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let (listener, proxy) = trap();

    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.args(["inspect", "--backend", "api", "--realtime", "--full"])
        .args(["--client", "Example Client Ltd"])
        .args(["--repo-name", "acme/widgets", "--repo"])
        .arg(repo.path().join("src/api"))
        .arg("--export")
        .arg(&export)
        .env("CAMERATA_STATE_DIR", state.path())
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env_remove("ANTHROPIC_API_KEY");
    for var in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        cmd.env(var, &proxy);
    }
    let output = cmd.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(
        stderr.contains(&format!("Run again with --repo {}", root.display())),
        "the refusal names the root, before any key lookup: {stderr}"
    );
    assert!(
        !stderr.contains("no API key is configured"),
        "the key was not looked up first: {stderr}"
    );
    assert!(nothing_connected(&listener));
    assert!(!export.exists(), "no package was written");
    assert_eq!(saved_runs(state.path()), 0, "no run was saved");
}

/// The resume entry too: a saved client run whose folder is a subfolder (a run saved before
/// #995), resumed by the binary with no key, is refused naming the root before any key lookup.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_of_a_run_saved_on_a_subfolder_with_no_key_names_the_root() {
    use camerata_server::run_store::{ModelsRecord, NewRun, RunOrigin, RunStore};
    let repo = acme_widgets();
    let root = root_of(&repo);
    let sub = repo.path().join("src/api");
    let state = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let run_id = {
        let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
        let saved = camerata::inspect_cmd::InspectArgs {
            repo: sub.clone(),
            also_repos: Vec::new(),
            repo_names: vec!["acme/widgets".to_string()],
            export: export.clone(),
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
        };
        RunStore::create(NewRun {
            pin: camerata_server::run_store::engine_pin::EnginePin::for_run(
                None,
                &Default::default(),
            ),
            rules: None,
            project_key: camerata_server::scan_cache::state_dir::repo_state_key(&sub),
            repos: vec![("acme/widgets".to_string(), sub.clone())],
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
            args: serde_json::to_value(&saved).unwrap(),
            estimate_usd: None,
            include_alternatives: false,
            origin: RunOrigin::Cli,
            restarted_from: None,
            project_id: None,
        })
        .expect("the run is saved")
        .run_id()
    };
    let (listener, proxy) = trap();
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.args(["inspect", "--resume", &run_id])
        .env("CAMERATA_STATE_DIR", state.path())
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env_remove("ANTHROPIC_API_KEY");
    for var in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        cmd.env(var, &proxy);
    }
    let output = cmd.output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "refused: {stderr}");
    assert!(
        stderr.contains(&format!("Run again with --repo {}", root.display())),
        "the resume names the root, before any key lookup: {stderr}"
    );
    assert!(nothing_connected(&listener));
    assert!(!export.exists(), "no package was written");
}
