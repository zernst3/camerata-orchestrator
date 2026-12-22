#![allow(clippy::unwrap_used)]
//! The API key check on the command line (#575), over a fake Anthropic that answers the free token
//! count: `camerata key check` prints the answer and exits 0 only for a key that works;
//! `camerata inspect` and `--resume` refuse to start on the other three, before a run folder
//! exists. The planted key is searched for in everything the commands say and save.
//!
//! A model call that got past the check would go to the test rig's dead address, never out.

use std::path::Path;

use camerata::inspect_cmd::{resume_inspect, run_inspect_pipeline_with, InspectArgs, Seams};
use camerata::key_cmd::run_key_check;
use camerata_server::credentials::{CredentialStore, MemoryCredentialStore, ANTHROPIC_API_KEY};
use camerata_server::key_check::with_key_check_server;
use camerata_server::llm::ProjectBackend;
use camerata_server::pinned_tools::fixtures::FakeTools;
use wiremock::matchers::{header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// A made-up key: never a real credential.
const KEY: &str = "made-up-key-planted-by-the-key-check-e2e";

/// The status Anthropic answers with and the sentence the operator reads.
const ANSWERS: [(u16, &str); 4] = [
    (200, "The key works."),
    (
        401,
        "The key was rejected. Replace it in Settings, Credentials.",
    ),
    (
        403,
        "The key is valid but has no permission for this. Check it in the Anthropic console.",
    ),
    (
        500,
        "Could not reach Anthropic. Check your connection and try again.",
    ),
];

/// A fake Anthropic whose token count answers `status`, with a body that repeats the key.
async fn anthropic(status: u16) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/v1/messages/count_tokens"))
        .and(header("x-api-key", KEY))
        .respond_with(
            ResponseTemplate::new(status)
                .set_body_json(serde_json::json!({ "input_tokens": 8, "error": KEY })),
        )
        .mount(&server)
        .await;
    server
}

async fn calls(server: &MockServer) -> usize {
    server.received_requests().await.unwrap().len()
}

fn keyed_store() -> MemoryCredentialStore {
    let store = MemoryCredentialStore::new();
    store.set(ANTHROPIC_API_KEY, KEY).unwrap();
    store
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn key_check_prints_each_answer_and_exits_0_only_when_the_key_works() {
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    for (status, sentence) in ANSWERS {
        let server = anthropic(status).await;
        let mut out = Vec::new();
        let code =
            with_key_check_server(server.uri(), run_key_check(&keyed_store(), &mut out)).await;
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("{sentence}\n"),
            "{status}"
        );
        assert_eq!(code.unwrap(), i32::from(status != 200), "{status}");
        assert_eq!(calls(&server).await, 1, "{status}");
    }
    // No key anywhere: it says so, asks nobody and does not exit 0.
    let server = anthropic(200).await;
    let mut out = Vec::new();
    let empty = MemoryCredentialStore::new();
    let code = with_key_check_server(server.uri(), run_key_check(&empty, &mut out)).await;
    let said = String::from_utf8(out).unwrap();
    assert!(
        said.starts_with("No Anthropic API key is saved. "),
        "{said}"
    );
    assert_ne!(code.unwrap(), 0);
    assert_eq!(calls(&server).await, 0);
}

/// The real binary, offline: the test rig's dead address answers every call with 403, so the
/// command says so, exits 1 and shows the key nowhere.
#[test]
fn the_binary_prints_the_answer_exits_1_and_never_shows_the_key() {
    let data = tempfile::tempdir().unwrap();
    let out = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["key", "check"])
        .current_dir(data.path())
        .env("CAMERATA_DATA_DIR", data.path())
        .env("CAMERATA_STATE_DIR", data.path().join("state"))
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_OFFLINE", "1")
        .env("ANTHROPIC_API_KEY", KEY)
        .env("RUST_LOG", "trace")
        .output()
        .unwrap();
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(out.status.code(), Some(1), "{said}");
    assert!(said.contains(ANSWERS[2].1), "{said}");
    assert!(!said.contains(KEY), "the key is in the output: {said}");
}

fn git(dir: &Path, args: &[&str]) {
    let out = camerata_test_env::offline_command("git")
        .args(camerata_server::test_git::DETERMINISTIC_GIT)
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A one-file repo, committed, so the run has a commit to name.
fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/app.js"), "const a = 1;\n").unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["config", "user.email", "e2e@example.test"]);
    git(dir.path(), &["config", "user.name", "e2e"]);
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-q", "-m", "fixture"]);
    dir
}

fn args(repo: &Path, export: &Path, backend: ProjectBackend) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend,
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

/// Every file under `dir` with its bytes, sorted.
fn files(dir: &Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    let mut open = vec![dir.to_path_buf()];
    while let Some(dir) = open.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                open.push(path);
            } else {
                let bytes = std::fs::read(&path).unwrap_or_default();
                found.push((path, bytes));
            }
        }
    }
    found.sort();
    found
}

/// `camerata inspect` refuses each answer but the first with nothing saved, and so does a resume,
/// which leaves the saved run byte for byte as it was. A key that works lets the run start: its
/// folder is there afterwards.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn inspect_and_a_resume_refuse_before_anything_is_saved_and_a_working_key_starts_the_run() {
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _audit = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
    let _dead = camerata_test_env::EnvGuard::set("CAMERATA_OFFLINE", "1");
    let repo = repo();
    let second = self::repo();
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let store = keyed_store();
    let fakes = FakeTools::quiet();
    let seams = || Seams {
        resume: None,
        llm: None,
        preflight_sink: &|_| {},
        tools: Some(&fakes.env),
    };

    for (status, sentence) in &ANSWERS[1..] {
        // Two repos: a run of several also saves the list of folders it covers.
        let mut run_args = args(repo.path(), &export, ProjectBackend::Api);
        run_args.also_repos = vec![second.path().to_path_buf()];
        run_args.repo_names = vec!["acme/api".to_string(), "acme/web".to_string()];
        let server = anthropic(*status).await;
        let run = run_inspect_pipeline_with(run_args, true, &store, seams());
        let refused = with_key_check_server(server.uri(), run)
            .await
            .expect_err("the start is refused");
        assert_eq!(
            refused.to_string(),
            format!("The inspection did not start. {sentence}")
        );
        assert_eq!(refused.exit_code(), 1);
        assert!(!format!("{refused:?}").contains(KEY));
        assert_eq!(calls(&server).await, 1, "{status}");
        assert_eq!(files(state.path()), Vec::new(), "nothing is saved");
        assert!(!export.exists());
    }

    // A key that works: the run starts and is saved. Its model calls end at the dead address.
    let works = anthropic(200).await;
    let run_args = args(repo.path(), &export, ProjectBackend::Api);
    let run = run_inspect_pipeline_with(run_args, true, &store, seams());
    let _ = with_key_check_server(works.uri(), run).await;
    assert_eq!(calls(&works).await, 1);
    let runs = camerata_server::run_store::runs_dir();
    let saved: Vec<_> = std::fs::read_dir(&runs).unwrap().flatten().collect();
    assert_eq!(saved.len(), 1, "the run is saved");
    let id = saved[0].file_name().to_string_lossy().into_owned();

    let before = files(state.path());
    for (path, bytes) in &before {
        let text = String::from_utf8_lossy(bytes);
        assert!(!text.contains(KEY), "the key is in {}", path.display());
    }
    for (status, sentence) in &ANSWERS[1..] {
        let server = anthropic(*status).await;
        let resume = resume_inspect(&id, &[], None, None, true, &store, seams());
        let refused = with_key_check_server(server.uri(), resume)
            .await
            .expect_err("the resume is refused");
        assert_eq!(
            refused.to_string(),
            format!("The inspection did not start. {sentence}")
        );
        assert_eq!(calls(&server).await, 1, "{status}");
        assert_eq!(files(state.path()), before, "the saved run is as it was");
    }
}

/// An inspection on Claude Code asks nothing about the API key, saved or not.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn an_inspection_on_claude_code_makes_no_check() {
    let state = tempfile::tempdir().unwrap();
    let empty = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _audit = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    // No `claude` on this machine as far as the run can tell: it is refused later, on its own.
    let _claude = camerata_test_env::EnvGuard::set(
        "CAMERATA_CLAUDE_PROGRAM",
        empty.path().join("no-such-claude"),
    );
    let repo = repo();
    let export = empty.path().join("inspect.zip");
    let fakes = FakeTools::quiet();
    let server = anthropic(401).await;
    let store = keyed_store();
    let run = run_inspect_pipeline_with(
        args(repo.path(), &export, ProjectBackend::Cli),
        true,
        &store,
        Seams {
            resume: None,
            llm: None,
            preflight_sink: &|_| {},
            tools: Some(&fakes.env),
        },
    );
    let said = with_key_check_server(server.uri(), run)
        .await
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(!said.contains("did not start"), "{said}");
    assert_eq!(calls(&server).await, 0);
}
