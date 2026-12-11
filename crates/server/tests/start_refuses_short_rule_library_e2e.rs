#![allow(clippy::unwrap_used)]
//! The app's inspection start refuses when the rule library did not load in full (#816), before
//! any model call and before a run record exists, naming the file or folder:
//!
//! > Not started: the rule library could not be fully loaded. <file or folder>: <problem>. Fix it
//! > and start again.
//!
//! Both of the app's start routes are driven through the real router: the synchronous
//! `POST /api/onboard/audit` and the job route `POST /api/onboard/audit/start`, whose
//! `start_audit_job` is also where the resume, the restart and the delta rescan start. Each
//! request runs with a recording model in scope (the seam a started job reads), which must be
//! asked nothing, and afterwards the saved runs list and the runs folder must be empty.
//!
//! The library is read from `CAMERATA_CORPUS_PATH`, so this file is its own test process and every
//! test that sets it is serial: a temp folder with one rule file that does not parse, a folder
//! that does not exist, a folder that holds no rule file and (where the platform allows) a rule
//! file that cannot be read. A full library passes the check.
//!
//! No network, no spawned program, no model.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use axum::body::Body;
use axum::http::Request;
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse};
use camerata_server::network_wait::with_app_run_model;
use camerata_server::{router, AppState};
use tower::ServiceExt;

const PREFIX: &str = "Not started: the rule library could not be fully loaded.";
const SUFFIX: &str = " Fix it and start again.";

/// A model that counts what it is asked. A refused start must ask it nothing.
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

/// One valid rule file.
const GOOD_RULE: &str = "id = \"MADE-UP-PLAIN-1\"\ntitle = \"T\"\nenforcement = \"prose\"\n\
                         directive = \"Do it.\"\n";

/// How a library for one test is laid out.
#[derive(Clone, Copy, Debug)]
enum Library {
    /// One good rule file and one whose string is never closed.
    OneFileBroken,
    /// No folder at all.
    Missing,
    /// A folder with a note and an empty subfolder: nothing to load.
    Empty,
    /// One good rule file and one that cannot be read.
    #[cfg(unix)]
    Unreadable,
    /// One good rule file.
    Full,
}

/// The library `kind` asks for under a temp folder, the folder the start loads, and the file it
/// breaks (if any).
fn library(kind: Library) -> (tempfile::TempDir, PathBuf, Option<PathBuf>) {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("principles");
    let made_up = dir.join("made-up");
    let bad = made_up.join("made-up-raised-1.toml");
    let file = match kind {
        Library::Missing => None,
        Library::Empty => {
            std::fs::create_dir_all(&made_up).unwrap();
            std::fs::write(dir.join("README.md"), "Not a rule.\n").unwrap();
            None
        }
        Library::Full => {
            std::fs::create_dir_all(&made_up).unwrap();
            std::fs::write(made_up.join("made-up-plain-1.toml"), GOOD_RULE).unwrap();
            None
        }
        Library::OneFileBroken => {
            std::fs::create_dir_all(&made_up).unwrap();
            std::fs::write(made_up.join("made-up-plain-1.toml"), GOOD_RULE).unwrap();
            std::fs::write(
                &bad,
                "id = \"MADE-UP-RAISED-1\"\ntitle = \"T\nenforcement = \"prose\"\n",
            )
            .unwrap();
            Some(bad)
        }
        #[cfg(unix)]
        Library::Unreadable => {
            use std::os::unix::fs::PermissionsExt;
            std::fs::create_dir_all(&made_up).unwrap();
            std::fs::write(made_up.join("made-up-plain-1.toml"), GOOD_RULE).unwrap();
            std::fs::write(&bad, GOOD_RULE.replace("PLAIN", "RAISED")).unwrap();
            std::fs::set_permissions(&bad, std::fs::Permissions::from_mode(0o000)).unwrap();
            Some(bad)
        }
    };
    (root, dir, file)
}

/// What the refusal must say for `kind`: the exact sentence where the loader's words are fixed,
/// and its start and end where they are the parser's or the platform's.
fn assert_names(message: &str, kind: Library, dir: &Path, file: Option<&Path>) {
    let exact = |named: String| format!("{PREFIX} {named}{SUFFIX}");
    match kind {
        Library::Missing => assert_eq!(
            message,
            exact(format!("{}: the folder does not exist.", dir.display()))
        ),
        Library::Empty => assert_eq!(
            message,
            exact(format!(
                "{}: the folder holds no rule files.",
                dir.display()
            ))
        ),
        Library::OneFileBroken => {
            let lead = format!("{PREFIX} {}: it is not valid TOML", file.unwrap().display());
            assert!(message.starts_with(&lead), "{message}");
            assert!(message.ends_with(SUFFIX), "{message}");
            assert!(!message.contains('\n'), "one line: {message}");
        }
        #[cfg(unix)]
        Library::Unreadable => {
            let lead = format!("{PREFIX} {}: it could not be read", file.unwrap().display());
            assert!(message.starts_with(&lead), "{message}");
            assert!(message.ends_with(SUFFIX), "{message}");
        }
        Library::Full => unreachable!("a full library is not refused"),
    }
}

/// An app state on a temp data folder with one active project, its runs kept under `state_dir`.
struct App {
    _data: tempfile::TempDir,
    state_dir: tempfile::TempDir,
    app: axum::Router,
    model: Arc<Recording>,
}

impl App {
    fn new() -> Self {
        let data = tempfile::tempdir().unwrap();
        let state = AppState::from_data_dir(&data.path().join("camerata"));
        state
            .projects()
            .create("Acme", vec!["acme/app".to_string()])
            .unwrap();
        Self {
            _data: data,
            state_dir: tempfile::tempdir().unwrap(),
            app: router(state),
            model: Arc::new(Recording::default()),
        }
    }

    /// Send a request with the recording model in scope, as a started job would read it.
    async fn send(
        &self,
        method: &str,
        uri: &str,
        body: Option<serde_json::Value>,
    ) -> serde_json::Value {
        let mut req = Request::builder().method(method).uri(uri);
        if body.is_some() {
            req = req.header("content-type", "application/json");
        }
        let req = req
            .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
            .unwrap();
        let model: Arc<dyn LlmPort> = self.model.clone();
        let resp = with_app_run_model(model, self.app.clone().oneshot(req))
            .await
            .unwrap();
        let bytes = http_body_util::BodyExt::collect(resp.into_body())
            .await
            .unwrap()
            .to_bytes();
        serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
    }

    /// Nothing ran: no model call, no saved run listed, no run folder.
    async fn assert_nothing_ran(&self) {
        assert_eq!(
            self.model.calls.load(Ordering::SeqCst),
            0,
            "no model may be called"
        );
        let listed = self.send("GET", "/api/inspections", None).await;
        assert_eq!(
            listed["inspections"].as_array().map(Vec::len),
            Some(0),
            "no run may be listed: {listed}"
        );
        // The runs folder the state folder override resolves to (`<override>/camerata/runs`).
        let runs = camerata_server::scan_cache::state_dir::dir_from(
            Some(self.state_dir.path().as_os_str()),
            None,
            None,
        )
        .join("runs");
        assert_eq!(
            runs,
            camerata_server::run_store::runs_dir(),
            "the runs folder in use"
        );
        let folders = std::fs::read_dir(&runs).map_or(0, |d| d.count());
        assert_eq!(folders, 0, "no run record may be created");
    }
}

fn audit_body() -> serde_json::Value {
    serde_json::json!({ "repos": ["acme/app"], "rules": [] })
}

/// Point the library and the state folder at `dir` and `app`'s for the test's length.
fn env_for(dir: &Path, app: &App) -> [camerata_test_env::EnvGuard; 2] {
    [
        camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", dir),
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", app.state_dir.path()),
    ]
}

// ── the job route (the app's Start inspection, and the resume, restart and rescan) ───────────

async fn the_job_start_is_refused(kind: Library) {
    let (_root, dir, file) = library(kind);
    let app = App::new();
    let _env = env_for(&dir, &app);
    let started = app
        .send("POST", "/api/onboard/audit/start", Some(audit_body()))
        .await;
    let id = started["job_id"].as_str().expect("a job id").to_string();
    let polled = app
        .send("GET", &format!("/api/onboard/audit/job/{id}"), None)
        .await;
    let job = &polled["job"];
    assert_eq!(job["status"], "failed", "{polled}");
    assert_names(
        job["message"].as_str().unwrap(),
        kind,
        &dir,
        file.as_deref(),
    );
    // The Show button's file: the rule file, or nothing when the folder is the problem.
    match &file {
        Some(f) => assert_eq!(
            job["rule_file"]["path"],
            f.display().to_string(),
            "{polled}"
        ),
        None => assert!(job.get("rule_file").is_none(), "{polled}"),
    }
    app.assert_nothing_ran().await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_job_start_refuses_a_rule_file_that_does_not_parse() {
    the_job_start_is_refused(Library::OneFileBroken).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_job_start_refuses_a_missing_library_naming_the_folder() {
    the_job_start_is_refused(Library::Missing).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_job_start_refuses_an_empty_library_folder_naming_it() {
    the_job_start_is_refused(Library::Empty).await;
}

#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_job_start_refuses_a_rule_file_that_cannot_be_read() {
    let probe = library(Library::Unreadable);
    if std::fs::read(probe.2.as_ref().unwrap()).is_ok() {
        eprintln!("this user reads a file with no permissions; the unreadable case cannot be made");
        return;
    }
    drop(probe);
    the_job_start_is_refused(Library::Unreadable).await;
}

// ── the synchronous route ─────────────────────────────────────────────────────────────────────

async fn the_synchronous_start_is_refused(kind: Library) {
    let (_root, dir, file) = library(kind);
    let app = App::new();
    let _env = env_for(&dir, &app);
    let report = app
        .send("POST", "/api/onboard/audit", Some(audit_body()))
        .await;
    assert_eq!(report["blocked"], true, "{report}");
    assert_names(
        report["ai_blocked_reason"]
            .as_str()
            .or_else(|| report["message"].as_str())
            .unwrap(),
        kind,
        &dir,
        file.as_deref(),
    );
    assert!(
        report["findings"].as_array().is_none_or(Vec::is_empty),
        "{report}"
    );
    app.assert_nothing_ran().await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_synchronous_start_refuses_a_rule_file_that_does_not_parse() {
    the_synchronous_start_is_refused(Library::OneFileBroken).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_synchronous_start_refuses_a_missing_library_naming_the_folder() {
    the_synchronous_start_is_refused(Library::Missing).await;
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_synchronous_start_refuses_an_empty_library_folder_naming_it() {
    the_synchronous_start_is_refused(Library::Empty).await;
}

#[cfg(unix)]
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_synchronous_start_refuses_a_rule_file_that_cannot_be_read() {
    let probe = library(Library::Unreadable);
    if std::fs::read(probe.2.as_ref().unwrap()).is_ok() {
        eprintln!("this user reads a file with no permissions; the unreadable case cannot be made");
        return;
    }
    drop(probe);
    the_synchronous_start_is_refused(Library::Unreadable).await;
}

// ── a full library is not refused ─────────────────────────────────────────────────────────────

/// A full library passes the check: the start goes on to its next check (the spend limit for the
/// job, the build check for the synchronous route, neither a model call), and its reason is never
/// the library's.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_full_library_is_not_refused_on_either_route() {
    let (_root, dir, _) = library(Library::Full);
    let app = App::new();
    let _env = env_for(&dir, &app);
    let started = app
        .send("POST", "/api/onboard/audit/start", Some(audit_body()))
        .await;
    let id = started["job_id"].as_str().expect("a job id").to_string();
    let polled = app
        .send("GET", &format!("/api/onboard/audit/job/{id}"), None)
        .await;
    let message = polled["job"]["message"].as_str().unwrap_or_default();
    assert!(!message.starts_with(PREFIX), "{polled}");
    assert!(polled["job"].get("rule_file").is_none(), "{polled}");
    let report = app
        .send("POST", "/api/onboard/audit", Some(audit_body()))
        .await;
    for field in ["ai_blocked_reason", "message"] {
        let text = report[field].as_str().unwrap_or_default();
        assert!(!text.starts_with(PREFIX), "{report}");
    }
    // The start stopped at a later check (the spend limit for the job, the build check for the
    // synchronous route), before any model call.
    assert_eq!(
        app.model.calls.load(Ordering::SeqCst),
        0,
        "no model may be called"
    );
}

// ── the plan (the pre-flight and `--plan-only`) ───────────────────────────────────────────────

/// The plan refuses a rule library that did not load in full, for every finder: here the engine
/// finder, which the old check (agent finder only) let through. The exact sentence, no figures.
#[tokio::test]
async fn the_plan_refuses_a_short_rule_library_for_the_engine_finder_too() {
    let rule_file = PathBuf::from("/library/principles/made-up/made-up-raised-1.toml");
    let controls = camerata_server::cost_cap::RunControls {
        finder: camerata_server::ai_audit::agent_finder::FinderChoice::Engine,
        ..camerata_server::cost_cap::RunControls::default()
    };
    let refused = camerata_server::run_plan::plan(camerata_server::run_plan::PlanInputs {
        sources: Vec::new(),
        selected: Vec::new(),
        corpus: None,
        corpus_load_failures: vec![camerata_server::CorpusLoadFailure {
            rule_id: "MADE-UP-RAISED-1".to_string(),
            path: rule_file.clone(),
            error: format!(
                "I/O error reading corpus at {}: denied",
                rule_file.display()
            ),
        }],
        controls,
        backend: camerata_server::llm::ProjectBackend::Api,
        backend_resolution: camerata_server::llm::BackendResolution::Api,
        requested_mode: None,
        model: None,
        calibration_model: None,
        incremental: false,
        client_engagement: false,
        start_warnings: Vec::new(),
        stage_efforts: camerata_api_types::limits::StageEfforts::default(),
    })
    .await
    .unwrap_err();
    assert_eq!(
        refused,
        format!(
            "{PREFIX} {}: it could not be read: denied.{SUFFIX}",
            rule_file.display()
        )
    );
}

/// The plan route sends the rule file with a refusal on a rule library that did not load in full,
/// so the pre-flight can offer Show; a folder problem names no file. Read from the same loader as
/// the refusal.
#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_rule_file_a_refusal_names_is_the_first_broken_one() {
    let (_root, dir, file) = library(Library::OneFileBroken);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &dir);
    let found = camerata_server::current_rule_file_problem().await.unwrap();
    assert_eq!(found.path, file.unwrap().display().to_string());
    assert!(
        found.problem.starts_with("it is not valid TOML"),
        "{}",
        found.problem
    );
    drop(_env);

    let (_root, dir, _) = library(Library::Missing);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &dir);
    assert_eq!(camerata_server::current_rule_file_problem().await, None);
    drop(_env);

    let (_root, dir, _) = library(Library::Full);
    let _env = camerata_test_env::EnvGuard::set("CAMERATA_CORPUS_PATH", &dir);
    assert_eq!(camerata_server::current_rule_file_problem().await, None);
}

/// An unreadable subfolder is recorded on the library folder with the loader's own words. The
/// refusal says "rule library", never "corpus", and names the subfolder once.
#[test]
fn an_unreadable_subfolder_is_named_as_part_of_the_rule_library() {
    let library = PathBuf::from("/library/principles");
    let refusal =
        camerata_server::refuse_short_rule_library(&[camerata_server::CorpusLoadFailure {
            rule_id: "RULE-CORPUS".to_string(),
            path: library.clone(),
            error: "I/O error reading corpus at /library/principles/made-up: Permission denied"
                .to_string(),
        }])
        .unwrap_err();
    assert_eq!(
        refusal.message,
        format!(
            "{PREFIX} {}: the rule library could not be read at \
             /library/principles/made-up: Permission denied.{SUFFIX}",
            library.display()
        )
    );
    assert!(!refusal.message.contains("corpus"), "{}", refusal.message);
}

/// The user guide quotes the refusal and says what to do, in its troubleshooting table too.
#[test]
fn the_user_guide_states_the_start_refusal_and_what_to_do() {
    // Paragraphs are hard-wrapped, so compare with the line breaks folded to single spaces.
    let guide = include_str!("../../../docs/USER_GUIDE.md")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for text in [PREFIX, SUFFIX.trim(), "Inspection not started", "**Show**"] {
        assert!(guide.contains(text), "USER_GUIDE.md must say {text:?}");
    }
    let table = guide
        .split_once("### Export, files and settings")
        .unwrap()
        .1;
    assert!(table.contains(PREFIX), "the troubleshooting table lists it");
}
