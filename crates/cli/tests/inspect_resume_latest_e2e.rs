#![allow(clippy::unwrap_used)]
//! #622: `camerata inspect --resume latest` picks the newest saved run that can still be resumed
//! from the command line, or says plainly why none can. A held run (every part done, only the
//! client release gate refused the export) and a run a client package was released from are
//! never resumed, so `latest` passes over them to an older run with work left.
//!
//! In process, with a stand-in model that sends nothing: every case here ends before a model
//! call (an older run with no saved arguments refuses at once, naming itself).

use std::sync::Mutex;

use camerata::inspect_cmd::{resume_inspect, InspectError, Seams};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse};
use camerata_server::run_store as rs;

/// A model that never answers: a resume reaching it would be a bug in the test's setup.
struct NoModel;

#[async_trait::async_trait]
impl LlmPort for NoModel {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("the stand-in model sends nothing")
    }
    async fn complete_streaming(
        &self,
        _req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("the stand-in model sends nothing")
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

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
    std::fs::write(dir.path().join("a.txt"), "one\n").unwrap();
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "one"]);
    dir
}

/// A command line run of `repo`, saved and let go (its process is gone). Its saved arguments are
/// empty, so a resume of it refuses at once, naming it.
fn cli_run(repo: &tempfile::TempDir) -> std::sync::Arc<rs::RunStore> {
    rs::RunStore::create(rs::NewRun {
        pin: rs::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: "acme-latest".to_string(),
        repos: vec![("acme/api".to_string(), repo.path().to_path_buf())],
        models: rs::ModelsRecord {
            audit: "m".to_string(),
            calibration: "m".to_string(),
            fix: String::new(),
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
        ai_scan_key: camerata_server::scan_cache::AiScanKey::new("m", Some("m"), &[]),
        args: serde_json::Value::Null,
        estimate_usd: None,
        include_alternatives: false,
        origin: rs::RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
    })
    .unwrap()
}

/// A run newer than `older` (run ids sort by the second they were made in).
fn newer_run(repo: &tempfile::TempDir, older: &str) -> std::sync::Arc<rs::RunStore> {
    loop {
        let store = cli_run(repo);
        if store.run_id().as_str() > older {
            return store;
        }
        let dir = rs::runs_dir().join(store.run_id());
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

/// Finish `store` the way a run the client release gate refused ends: every part done, held.
fn hold(store: std::sync::Arc<rs::RunStore>) -> String {
    store.finish(&rs::FinishOutcome {
        scan_reached_end: true,
        export_held: true,
        ..rs::FinishOutcome::default()
    });
    let id = store.run_id();
    drop(store);
    assert!(
        rs::read_record(&id).unwrap().export_held(),
        "the run is held"
    );
    id
}

/// End `store` as a run its process left (interrupted, work left).
fn interrupted(store: std::sync::Arc<rs::RunStore>) -> String {
    let id = store.run_id();
    drop(store);
    id
}

async fn resume_latest() -> String {
    let llm = NoModel;
    let creds = camerata_server::credentials::MemoryCredentialStore::new();
    let sink = Mutex::new(Vec::<String>::new());
    let seams = Seams {
        resume: None,
        llm: Some(&llm),
        preflight_sink: &|text: &str| sink.lock().unwrap().push(text.to_string()),
        tools: None,
    };
    let err = resume_inspect("latest", &[], None, None, true, &creds, seams)
        .await
        .expect_err("every case here is refused before any model call");
    let InspectError::Failed(why) = &err else {
        panic!("expected a plain refusal, got {err}");
    };
    assert!(!why.contains('\u{2014}'), "{why}");
    why.clone()
}

const HELD_REFUSAL: &str = "decide the held rows in the app";

/// The newest command line run is held and an older one still has work left: `latest` is the
/// older one. Before #622 it picked the held run and refused with the held message.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn resume_latest_passes_over_a_held_run_to_an_older_run_with_work_left() {
    let state = tempfile::tempdir().unwrap();
    let _g = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = git_repo();
    let older = interrupted(cli_run(&repo));
    let held = hold(newer_run(&repo, &older));

    let why = resume_latest().await;
    assert!(
        !why.contains(HELD_REFUSAL),
        "`latest` must not pick the held run {held}: {why}"
    );
    assert!(
        why.contains(&older),
        "`latest` is the older run with work left, {older}: {why}"
    );
}

/// A run a client package was released from is passed over the same way (a resume would write
/// over the released file).
#[tokio::test]
#[serial_test::serial(process_env)]
async fn resume_latest_passes_over_a_run_a_package_was_released_from() {
    let state = tempfile::tempdir().unwrap();
    let _g = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = git_repo();
    let older = interrupted(cli_run(&repo));
    let released = interrupted(newer_run(&repo, &older));
    let path = rs::runs_dir().join(&released).join("run.json");
    let mut record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    record["status"] = serde_json::json!("incomplete");
    record["released_seal"] = serde_json::json!("sha256:acme-released");
    std::fs::write(&path, serde_json::to_vec_pretty(&record).unwrap()).unwrap();

    let why = resume_latest().await;
    assert!(!why.contains("already released"), "{why}");
    assert!(why.contains(&older), "{why}");
}

/// Every command line run with work left is held: `latest` says so in plain words and names the
/// held run and what to do. It does not call it "no saved run".
#[tokio::test]
#[serial_test::serial(process_env)]
async fn resume_latest_says_plainly_when_the_only_run_with_work_left_is_held() {
    let state = tempfile::tempdir().unwrap();
    let _g = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = git_repo();
    let held = hold(cli_run(&repo));

    let why = resume_latest().await;
    assert!(why.contains(&held), "the held run is named: {why}");
    assert!(why.contains("held"), "{why}");
    assert!(why.contains(HELD_REFUSAL), "what to do is named: {why}");
    assert!(
        why.contains("no run started from the command line can be resumed"),
        "{why}"
    );
}
