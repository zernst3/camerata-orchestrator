#![allow(clippy::unwrap_used)]
//! The client-engagement lock on `camerata inspect`, end to end with a SCRIPTED model (no
//! network, no spend):
//!
//! * a client engagement on the `cli` backend fails closed: no pre-flight, no model call, no
//!   export, no ledger, no scan cache;
//! * a client engagement with an OpenRouter model fails closed the same way;
//! * a client engagement on the API with Anthropic models runs, and its export and ledger
//!   record the backend, the models and the engagement;
//! * the maintainer's own development (`--internal`) keeps the `cli` backend.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use async_trait::async_trait;
use camerata::inspect_cmd::{ledger_path, run_inspect_pipeline_with, InspectArgs, Seams};
use camerata_server::llm::{LlmPort, LlmRequest, LlmResponse, ProjectBackend};

#[derive(Default)]
struct Scripted {
    calls: AtomicUsize,
}

#[async_trait]
impl LlmPort for Scripted {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // The rule fit judge (#616) is answered "no listed rule fits": this model scripts other stages.
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: camerata_server::ai_audit::group_review::stand_in_reply(req.system.as_deref(), &req.prompt)
                .unwrap_or_else(|| r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#.to_string()),
            model: req.model.clone(),
            backend: "stub".to_string(),
            cost_usd: Some(0.0),
            input_tokens: Some(10),
            output_tokens: Some(10),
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
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            on_delta(&reply.text);
            return Ok(reply);
        }
        let r = self.complete(req).await?;
        on_delta(&r.text);
        Ok(r)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

fn typst_available(test: &str) -> bool {
    let on_path = std::process::Command::new("typst")
        .arg("--version")
        .output()
        .ok()
        .is_some_and(|o| o.status.success());
    if on_path {
        return true;
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "{test}: `typst` is not on PATH, and this test cannot run without it."
    );
    eprintln!("\n*** SKIPPED {test}: `typst` is not on PATH. ***\n");
    false
}

fn stage_repo(dest: &Path) {
    std::fs::write(
        dest.join("app.py"),
        "def handler(request):\n    return request.args.get('q')\n",
    )
    .unwrap();
    let g = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&["config", "user.email", "lock-e2e@camerata.local"]);
    g(&["config", "user.name", "Lock E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

fn args(repo: &Path, export: &Path, backend: ProjectBackend) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: Vec::new(),
        export: export.to_path_buf(),
        backend,
        batch: false,
        // The scripted model has no batches endpoint, so the run is real-time: a batch run would
        // fail its AI review and (rightly) be refused as incomplete.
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
        client_engagement: true,
        run_client_tooling: false,
        consensus: false,
        finder: Default::default(),
        exclude: Vec::new(),
    }
}

struct Run {
    result: Result<camerata::inspect_cmd::InspectOutcome, String>,
    model_calls: usize,
    preflight_printed: bool,
}

async fn run(args: InspectArgs) -> Run {
    let llm = Scripted::default();
    let printed = AtomicUsize::new(0);
    let result = run_inspect_pipeline_with(
        args,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: Some(&llm),
            preflight_sink: &|_| {
                printed.fetch_add(1, Ordering::SeqCst);
            },
            tools: None,
        },
    )
    .await
    .map_err(|e| e.to_string());
    Run {
        result,
        model_calls: llm.calls.load(Ordering::SeqCst),
        preflight_printed: printed.load(Ordering::SeqCst) > 0,
    }
}

/// The refusal happened before anything ran: no estimate, no model call, nothing written.
fn assert_failed_closed(run: &Run, repo: &Path, export: &Path) -> String {
    let err = run.result.as_ref().expect_err("the run must be refused");
    assert_eq!(run.model_calls, 0, "no model may be called");
    assert!(
        !run.preflight_printed,
        "nothing may be estimated (no file read)"
    );
    assert!(!export.exists(), "no export may be written");
    assert!(
        !ledger_path(repo).exists(),
        "no ledger may be written: the scan never started"
    );
    err.clone()
}

fn zip_entry(path: &Path, name: &str) -> String {
    let mut archive = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut text = String::new();
    archive
        .by_name(name)
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    text
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_engagement_on_the_cli_backend_fails_closed() {
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().unwrap();
    stage_repo(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");

    let run = run(args(repo.path(), &export, ProjectBackend::Cli)).await;
    let err = assert_failed_closed(&run, repo.path(), &export);
    assert!(err.contains("`cli` backend"), "{err}");
    assert!(
        err.contains("--internal"),
        "the message names the escape hatch: {err}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_engagement_with_an_openrouter_model_fails_closed() {
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let repo = tempfile::tempdir().unwrap();
    stage_repo(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");

    let mut scan = args(repo.path(), &export, ProjectBackend::Api);
    scan.model = Some("deepseek/deepseek-chat".to_string());
    let run_scan = run(scan).await;
    let err = assert_failed_closed(&run_scan, repo.path(), &export);
    assert!(err.contains("`deepseek/deepseek-chat`"), "{err}");

    // The calibration model is checked too, including an OpenRouter route to a Claude model.
    let mut calibration = args(repo.path(), &export, ProjectBackend::Api);
    calibration.calibration_model = Some("anthropic/claude-sonnet-4".to_string());
    let run_cal = run(calibration).await;
    let err = assert_failed_closed(&run_cal, repo.path(), &export);
    assert!(err.contains("`anthropic/claude-sonnet-4`"), "{err}");
}

/// Zach's decision (2026-10-29): "whatever it costs to get TRUE OUTPUT is just what it costs".
/// A client inspection with no `--max-cost-usd` is not refused by any cost check: the pre-flight
/// prints the expected cost and says there is no limit, and the model is called. (Needs no typst:
/// the assertion is about what happens BEFORE and DURING the scan, not about the export.)
#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_run_with_no_spend_limit_is_not_refused_by_any_cost_check() {
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let repo = tempfile::tempdir().unwrap();
    stage_repo(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");
    let mut a = args(repo.path(), &export, ProjectBackend::Api);
    assert!(a.client_engagement, "this is a client engagement");
    assert_eq!(a.max_cost_usd, None, "and no limit was asked for");
    // The controls the run builds from the flags carry no limit either.
    assert_eq!(a.run_controls().unwrap().max_cost_usd, None);
    a.efficiency = Vec::new();

    let text = std::sync::Mutex::new(String::new());
    let llm = Scripted::default();
    let result = run_inspect_pipeline_with(
        a,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: Some(&llm),
            preflight_sink: &|t| *text.lock().unwrap() = t.to_string(),
            tools: None,
        },
    )
    .await;
    let text = text.lock().unwrap().clone();
    assert!(text.contains("estimated cost: about $"), "{text}");
    assert!(text.contains("spend limit: none"), "{text}");
    assert!(
        llm.calls.load(Ordering::SeqCst) > 0,
        "the scan ran: {result:?}"
    );
    if let Err(e) = &result {
        let message = e.to_string().to_ascii_lowercase();
        assert!(
            !message.contains("spend limit") && !message.contains("cost"),
            "no cost check refused the run: {message}"
        );
    }
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn a_client_engagement_on_the_api_runs_and_records_backend_models_and_engagement() {
    if !typst_available(
        "a_client_engagement_on_the_api_runs_and_records_backend_models_and_engagement",
    ) {
        return;
    }
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let repo = tempfile::tempdir().unwrap();
    stage_repo(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");

    let run = run(args(repo.path(), &export, ProjectBackend::Api)).await;
    let outcome = run.result.expect("an API client engagement runs");
    assert!(run.preflight_printed);
    assert!(run.model_calls > 0, "the scan called the (scripted) model");

    let manifest: serde_json::Value =
        serde_json::from_str(&zip_entry(&export, "manifest.json")).unwrap();
    let inspection = &manifest["inspection"];
    assert_eq!(inspection["model_backend"], "api", "{inspection}");
    assert_eq!(inspection["model_provider"], "anthropic");
    assert_eq!(inspection["client_engagement"], true);
    assert_eq!(inspection["models"][0]["model"], "claude-sonnet-5");
    // A client README says what each file is and how to import the tickets; how the inspection
    // was run (the models, the engagement) is in manifest.json, asserted above.
    let readme = zip_entry(&export, "README.txt");
    assert!(!readme.contains("Model backend"), "{readme}");
    assert!(!readme.contains("Model (the scan)"), "{readme}");
    assert!(!readme.contains("Client engagement"), "{readme}");

    let ledger: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&outcome.ledger_path).unwrap()).unwrap();
    let engagement = &ledger["engagement"];
    assert_eq!(engagement["client_engagement"], true, "{engagement}");
    assert_eq!(engagement["backend"], "api");
    assert_eq!(engagement["client_tooling_opt_in"], false);
    assert_eq!(engagement["client_tooling_allowed"], false);
    assert!(
        engagement["models"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["model"] == "claude-sonnet-5"),
        "{engagement}"
    );
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn internal_development_keeps_the_cli_backend() {
    if !typst_available("internal_development_keeps_the_cli_backend") {
        return;
    }
    let state = tempfile::tempdir().unwrap();
    let _state = camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path());
    let _dep = camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1");
    let repo = tempfile::tempdir().unwrap();
    stage_repo(repo.path());
    let out = tempfile::tempdir().unwrap();
    let export = out.path().join("inspect.zip");

    let mut internal = args(repo.path(), &export, ProjectBackend::Cli);
    internal.client_engagement = false;
    let run = run(internal).await;
    run.result.expect("--internal keeps the cli backend");
    let readme = zip_entry(&export, "README.txt");
    assert!(readme.contains("Model backend: cli\n"), "{readme}");
    assert!(readme.contains("Client engagement: no\n"), "{readme}");
}
