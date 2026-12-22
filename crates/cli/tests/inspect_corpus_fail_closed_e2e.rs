#![allow(clippy::unwrap_used)]
//! `camerata inspect` and `camerata repeatability` refuse to START when the rule library did not
//! load in full (#816, which reversed the ruling that let such a run go on and record the gap),
//! naming the file or folder, before any model call and before a run folder exists.
//!
//! The command line reads the library from `CAMERATA_CORPUS_PATH`, so each case points it at a
//! temp folder: a copy of the bundled library with one rule file broken, a folder that does not
//! exist, a folder that exists but holds no rule file and (where the platform allows) a rule
//! file that cannot be read. A scripted model counts every call it is asked, and the run folder
//! under the temp state folder is looked for afterwards. A full library still starts.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use camerata::inspect_cmd::{run_inspect_pipeline_with, InspectArgs, Seams};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};
use camerata_server::pinned_tools::fixtures::FakeTools;

const PREFIX: &str = "Not started: the rule library could not be fully loaded.";
const SUFFIX: &str = " Fix it and start again.";

/// A model that counts what it is asked and answers nothing useful: it must never be asked.
#[derive(Default)]
struct Recording {
    calls: AtomicUsize,
}

#[async_trait]
impl LlmPort for Recording {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: "{}".to_string(),
            model: req.model.clone(),
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: Some(1),
            output_tokens: Some(1),
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount: None,
            truncated: false,
        })
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// A one-file repo, committed, so the run has a commit to name.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/app.js"), "const a = 1;\n").unwrap();
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["add", "."],
        &[
            "-c",
            "user.email=e2e@example.test",
            "-c",
            "user.name=e2e",
            "commit",
            "-q",
            "-m",
            "fixture",
        ],
    ] {
        let out = camerata_test_env::offline_command("git")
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
    }
    dir
}

/// A second repository for a multi-repo run.
fn repo_of_a_second_project() -> tempfile::TempDir {
    repo()
}

fn args(repo: &Path, export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: false,
        realtime: true,
        model: Some("claude-sonnet-5".to_string()),
        calibration_model: Some("claude-sonnet-5".to_string()),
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
    }
}

/// The bundled library, copied, so a test can break one file of a real library.
fn library_copy() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("principles");
    copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../rules/principles"),
        &corpus,
    );
    (root, corpus)
}

/// A copy of the bundled library with one rule file that does not parse; returns that file.
fn library_with_a_broken_file() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let (root, corpus) = library_copy();
    let broken = corpus.join("universal/arch-dead-code-1.toml");
    let mut text = std::fs::read_to_string(&broken).unwrap();
    text.push_str("title = \"unterminated\n");
    std::fs::write(&broken, text).unwrap();
    (root, corpus, broken)
}

/// What one start over a library left behind.
#[derive(Debug)]
struct Started {
    result: Result<(), String>,
    /// Whether the run wrote its export zip.
    zip_written: bool,
    model_calls: usize,
    /// Run folders under the state folder's `runs` afterwards.
    runs: usize,
    /// Files of any kind left anywhere under the state folder.
    state_files: usize,
}

/// Every file under `dir`, however deep.
fn count_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .map(|e| e.unwrap().path())
            .map(|p| if p.is_dir() { count_files(&p) } else { 1 })
            .sum()
    })
}

/// Every run folder in the runs folder the state folder override `state` resolves to
/// (`<state>/camerata/runs`).
fn run_folders(state: &Path) -> usize {
    let runs =
        camerata_server::scan_cache::state_dir::dir_from(Some(state.as_os_str()), None, None)
            .join("runs");
    std::fs::read_dir(runs).map_or(0, |d| d.count())
}

/// `camerata inspect` over the library at `corpus`, with a recording model, a key present and
/// fake scan tools in a temp tooling folder (nothing is downloaded or installed).
async fn inspect_over(corpus: &Path) -> Started {
    inspect_over_repos(corpus, false).await
}

/// [`inspect_over`] over one repository, or over two (which records which folders the run
/// covers before anything else is saved).
async fn inspect_over_repos(corpus: &Path, two_repos: bool) -> Started {
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _audit = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", corpus);
    let repo = repo();
    let second = repo_of_a_second_project();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let mut run_args = args(repo.path(), &export);
    if two_repos {
        run_args.also_repos = vec![second.path().to_path_buf()];
        run_args.repo_names = vec!["acme/api".to_string(), "acme/web".to_string()];
    }
    let llm = Recording::default();
    let fakes = FakeTools::quiet();
    let result = run_inspect_pipeline_with(
        run_args,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: Some(&llm),
            preflight_sink: &|_| {},
            tools: Some(&fakes.env),
        },
    )
    .await
    .map(|_| ())
    .map_err(|e| e.to_string());
    Started {
        zip_written: export.exists(),
        result,
        model_calls: llm.calls.load(Ordering::SeqCst),
        runs: run_folders(state.path()),
        state_files: count_files(state.path()),
    }
}

/// The start was refused with `expected` and nothing ran: no model call, no run folder.
fn refused_with(started: &Started, expected: &str) {
    let err = started.result.as_ref().expect_err("the start is refused");
    assert_eq!(err, expected);
    assert_eq!(started.model_calls, 0, "no model may be called");
    assert_eq!(started.runs, 0, "no run record may be created");
    assert!(!started.zip_written, "no zip is written");
}

fn sentence(named: &str) -> String {
    format!("{PREFIX} {named}{SUFFIX}")
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_refuses_to_start_on_a_rule_file_that_does_not_parse() {
    let (_root, corpus, broken) = library_with_a_broken_file();
    let started = inspect_over(&corpus).await;
    let err = started.result.as_ref().expect_err("the start is refused");
    let named = format!("{PREFIX} {}: it is not valid TOML", broken.display());
    assert!(err.starts_with(&named), "{err}");
    assert!(err.ends_with(SUFFIX), "{err}");
    assert!(!err.contains('\n'), "one line: {err}");
    assert_eq!(started.model_calls, 0, "no model may be called");
    assert_eq!(started.runs, 0, "no run record may be created");
    assert!(!started.zip_written, "no zip is written");
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_refuses_to_start_on_a_missing_library_naming_the_folder() {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("no-such-corpus");
    let started = inspect_over(&corpus).await;
    refused_with(
        &started,
        &sentence(&format!("{}: the folder does not exist.", corpus.display())),
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_refuses_to_start_on_an_empty_library_folder_naming_it() {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("principles");
    std::fs::create_dir_all(corpus.join("universal")).unwrap();
    std::fs::write(corpus.join("README.md"), "Not a rule.\n").unwrap();
    let started = inspect_over(&corpus).await;
    refused_with(
        &started,
        &sentence(&format!(
            "{}: the folder holds no rule files.",
            corpus.display()
        )),
    );
}

/// A multi-repo start that is refused saves nothing at all, not even the list of folders the run
/// would have covered.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_refused_multi_repo_start_saves_nothing() {
    let (_root, corpus, _broken) = library_with_a_broken_file();
    let started = inspect_over_repos(&corpus, true).await;
    assert!(started.result.is_err(), "the start is refused");
    assert_eq!(started.model_calls, 0, "no model may be called");
    assert_eq!(started.runs, 0, "no run record may be created");
    assert_eq!(started.state_files, 0, "nothing is saved: {started:?}");
}

#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_refuses_to_start_on_a_rule_file_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let (_root, corpus) = library_copy();
    let locked = corpus.join("universal/arch-dead-code-1.toml");
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&locked).is_ok() {
        // A user that can read a file with no permissions (root) cannot make this case.
        eprintln!("this user reads a file with no permissions; the unreadable case cannot be made");
        return;
    }
    let started = inspect_over(&corpus).await;
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o644)).unwrap();
    let err = started.result.as_ref().expect_err("the start is refused");
    let named = format!("{PREFIX} {}: it could not be read", locked.display());
    assert!(err.starts_with(&named), "{err}");
    assert!(err.ends_with(SUFFIX), "{err}");
    assert_eq!(started.model_calls, 0, "no model may be called");
    assert_eq!(started.runs, 0, "no run record may be created");
    assert!(!started.zip_written, "no zip is written");
}

/// A full library still starts: the run gets past the library check, asks the (scripted) model
/// and keeps a run folder.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_still_starts_on_a_full_library() {
    let (_root, corpus) = library_copy();
    let started = inspect_over(&corpus).await;
    if let Err(e) = &started.result {
        assert!(!e.starts_with(PREFIX), "{e}");
    }
    assert!(
        started.model_calls > 0,
        "a full library starts the model work"
    );
    assert!(
        started.runs > 0,
        "a full library starts a run, which keeps a run folder"
    );
}

/// `camerata repeatability` starts two runs; on a short library it starts neither.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn repeatability_refuses_to_start_on_a_rule_file_that_does_not_parse() {
    use camerata::repeatability_cmd::{
        run_repeatability_with, OutputFormat, RepeatabilityArgs, Seams as RepeatSeams,
    };
    let (_root, corpus, broken) = library_with_a_broken_file();
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _audit = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _corpus = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &corpus);
    let repo = repo();
    let llm = Recording::default();
    let fakes = FakeTools::quiet();
    let estimated = AtomicUsize::new(0);
    let started = run_repeatability_with(
        RepeatabilityArgs {
            repo: repo.path().to_path_buf(),
            backend: ProjectBackend::Api,
            model: Some("claude-sonnet-5".to_string()),
            calibration_model: Some("claude-sonnet-5".to_string()),
            max_cost_usd: Some(5.0),
            efficiency: Vec::new(),
            format: OutputFormat::Text,
            client_engagement: false,
        },
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        RepeatSeams {
            llm: Some(&llm),
            preflight_sink: &|_| {
                estimated.fetch_add(1, Ordering::SeqCst);
            },
            on_run_start: &|_| {},
            tools: Some(&fakes.env),
        },
    )
    .await;
    let Err(err) = started else {
        panic!("the start is refused");
    };
    let named = format!("{PREFIX} {}: it is not valid TOML", broken.display());
    assert!(err.starts_with(&named), "{err}");
    assert!(err.ends_with(SUFFIX), "{err}");
    assert_eq!(
        llm.calls.load(Ordering::SeqCst),
        0,
        "no model may be called"
    );
    assert_eq!(estimated.load(Ordering::SeqCst), 0, "nothing is estimated");
    assert_eq!(run_folders(state.path()), 0, "no run record may be created");
}

/// The command itself: the sentence on stderr and exit code 1, with no run folder.
#[test]
fn the_inspect_command_prints_the_refusal_and_exits_non_zero() {
    let root = tempfile::tempdir().unwrap();
    let corpus = root.path().join("no-such-corpus");
    let state = tempfile::tempdir().unwrap();
    let repo = repo();
    let out = tempfile::tempdir().unwrap();
    let output = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args([
            "inspect",
            "--internal",
            "--backend",
            "cli",
            "--client",
            "Example Client Ltd",
            "--repo",
        ])
        .arg(repo.path())
        .arg("--export")
        .arg(out.path().join("inspect.zip"))
        .env("CAMERATA_STATE_DIR", state.path())
        .env("CAMERATA_DATA_DIR", state.path().join("data"))
        .env("CAMERATA_CORPUS_PATH", &corpus)
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_DISABLE_DEP_AUDIT", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_TOOLING_DIR", state.path().join("tooling"))
        .env_remove("ANTHROPIC_API_KEY")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(
        stderr.contains(&sentence(&format!(
            "{}: the folder does not exist.",
            corpus.display()
        ))),
        "{stderr}"
    );
    assert!(
        !out.path().join("inspect.zip").exists(),
        "no zip is written"
    );
    assert_eq!(run_folders(state.path()), 0, "no run record may be created");
}
