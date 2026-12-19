#![allow(clippy::unwrap_used)]
//! #926 on the command line: `camerata inspect --resume` hands the batch gate the estimate the
//! run saved, as the app's **Run what remains** does, through the same function
//! (`RunStore::resume_batch_hint`). Before #926 neither place did: a resume's gate had no
//! estimate, so a batch the remaining estimate pushes over the spend limit was submitted.
//!
//! The model is a stand-in with a Message Batches API of its own: it counts the batches
//! submitted, counts one input token for every request (so only the estimate can refuse a
//! batch) and sends nothing anywhere. The first attempt's submissions and real-time calls fail,
//! so the run is saved incomplete with every scan part left.

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use camerata::inspect_cmd::finder::FinderArgs;
use camerata::inspect_cmd::{
    resume_inspect, run_inspect_pipeline_with, InspectArgs, InspectError, InspectOutcome, Seams,
};
use camerata_server::ai_audit::agent_finder::FinderChoice;
use camerata_server::ai_audit::{BatchApi, BatchSeam};
use camerata_server::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse, ProjectBackend,
};
use serde_json::Value;

/// Every real-time call gets the stand-in reply of its stage, billed nothing. While `refuse` is
/// set every call is refused, so an item whose batch was refused is not answered in real time
/// either and stays left for a resume.
#[derive(Default)]
struct StandIn {
    refuse: AtomicBool,
}

#[async_trait]
impl LlmPort for StandIn {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if self.refuse.load(Ordering::SeqCst) {
            anyhow::bail!("Messages API HTTP 400: invalid_request_error");
        }
        if let Some(reply) = camerata_server::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: camerata_server::ai_audit::group_review::stand_in_reply(
                req.system.as_deref(),
                &req.prompt,
            )
            .unwrap_or_else(|| {
                r#"{"findings":[],"proposed_rules":[],"needs_files":[],"verdicts":[],"fixes":[],"recommendations":[]}"#
                    .to_string()
            }),
            model: req.model.clone(),
            backend: "api".to_string(),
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

/// The Message Batches API: refuses every submission while its real-time side refuses, else
/// counts it.
#[derive(Default)]
struct Batches {
    realtime: StandIn,
    submits: AtomicUsize,
}

struct Shared(Arc<Batches>);

#[async_trait]
impl BatchApi for Shared {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        &self.0.realtime
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        Some(1)
    }
    async fn submit(&self, _items: Vec<BatchItem>) -> anyhow::Result<String> {
        if self.0.realtime.refuse.load(Ordering::SeqCst) {
            anyhow::bail!("Message Batches API HTTP 400: invalid_request_error");
        }
        let n = self.0.submits.fetch_add(1, Ordering::SeqCst);
        Ok(format!("msgbatch_{n}"))
    }
    async fn poll(&self, _id: &str) -> anyhow::Result<BatchStatus> {
        Ok(BatchStatus {
            processing_status: "ended".to_string(),
            request_counts: BatchRequestCounts::default(),
        })
    }
    async fn fetch(&self, _id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        Ok(Vec::new())
    }
    async fn cancel_batch(&self, _id: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

fn typst_available(test: &str) -> bool {
    camerata_test_env::typst_on_path_for(test)
}

/// The synthetic fixture repo, committed at a fixed time.
fn stage_fixture(dest: &Path) {
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/tests/fixtures/e2e_report_repo");
    fn copy(src: &Path, dest: &Path) {
        std::fs::create_dir_all(dest).unwrap();
        for entry in std::fs::read_dir(src).unwrap() {
            let entry = entry.unwrap();
            let to = dest.join(entry.file_name());
            if entry.file_type().unwrap().is_dir() {
                copy(&entry.path(), &to);
            } else {
                std::fs::copy(entry.path(), to).unwrap();
            }
        }
    }
    copy(&root, dest);
    let g = |args: &[&str]| {
        let out = camerata_test_env::offline_command("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .current_dir(dest)
            .args(args)
            .env("GIT_AUTHOR_DATE", "2026-01-01T00:00:00Z")
            .env("GIT_COMMITTER_DATE", "2026-01-01T00:00:00Z")
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    g(&["init", "-q", "-b", "main"]);
    g(&[
        "config",
        "user.email",
        "resume-batch-gate-e2e@camerata.local",
    ]);
    g(&["config", "user.name", "Resume Batch Gate E2E"]);
    g(&["add", "."]);
    g(&["commit", "-q", "-m", "fixture"]);
}

/// An internal inspection on the engine finder, as a Message Batch, with no spend limit.
fn args(repo: &Path, export: &Path) -> InspectArgs {
    InspectArgs {
        repo: repo.to_path_buf(),
        also_repos: Vec::new(),
        repo_names: vec!["acme/one".to_string()],
        export: export.to_path_buf(),
        backend: ProjectBackend::Api,
        batch: true,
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
        efficiency: vec![
            "warm_schedule=off".to_string(),
            "terse_output=off".to_string(),
        ],
        client: "Example Client Ltd".to_string(),
        client_engagement: false,
        run_client_tooling: false,
        consensus: false,
        finder: FinderArgs {
            finder: FinderChoice::Engine,
            ..FinderArgs::default()
        },
        exclude: Vec::new(),
    }
}

/// The state folder, the switches that keep the run off the network and its waits instant.
struct Env {
    _state: tempfile::TempDir,
    _guards: Vec<camerata_test_env::EnvGuard>,
    _span: camerata_server::run_health::OutageSpanGuard,
}

fn env() -> Env {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| std::mem::forget(camerata_server::network_wait::InstantWaits::install()));
    let state = tempfile::tempdir().unwrap();
    let guards = vec![
        camerata_test_env::EnvGuard::set("CAMERATA_STATE_DIR", state.path()),
        camerata_test_env::EnvGuard::set("CAMERATA_DISABLE_DEP_AUDIT", "1"),
        camerata_test_env::EnvGuard::set(camerata_server::scan_tools::DISABLE_SEMGREP_ENV_VAR, "1"),
        camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1"),
    ];
    Env {
        _state: state,
        _guards: guards,
        _span: camerata_server::run_health::OutageSpanGuard::set(std::time::Duration::ZERO),
    }
}

/// Run `fut` on a runtime with a large stack: the whole pipeline is one deep chain of futures and
/// the default test thread stack overflows in a debug build.
fn on_a_big_stack<F: std::future::Future<Output = ()> + Send + 'static>(fut: F) {
    std::thread::Builder::new()
        .stack_size(128 * 1024 * 1024)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(fut);
        })
        .unwrap()
        .join()
        .unwrap();
}

fn seams(seam: &BatchSeam) -> Seams<'_> {
    let sink: &'static Mutex<Vec<String>> = Box::leak(Box::new(Mutex::new(Vec::new())));
    Seams {
        resume: None,
        llm: Some(seam),
        preflight_sink: Box::leak(Box::new(move |text: &str| {
            sink.lock().unwrap().push(text.to_string());
        })),
        tools: None,
    }
}

/// Rewrite the saved record of `run_id`.
fn patch_saved_run(run_id: &str, patch: impl FnOnce(&mut Value)) {
    let path = camerata_server::run_store::runs_dir()
        .join(run_id)
        .join("run.json");
    let mut value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    patch(&mut value);
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// A saved run whose first attempt had every batch refused by the provider (and every real-time
/// call, so nothing was answered): every scan part is left and nothing was submitted. Its id.
///
/// The attempt may still write an internal export (one not for a client keeps its failure lines),
/// so its result is either; the saved run says it is incomplete.
async fn interrupted_run(batches: &Arc<Batches>, repo: &Path, export: &Path) -> String {
    batches.realtime.refuse.store(true, Ordering::SeqCst);
    let seam = BatchSeam::new(Arc::new(Shared(batches.clone())));
    let result = run_inspect_pipeline_with(
        args(repo, export),
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&seam),
    )
    .await;
    batches.realtime.refuse.store(false, Ordering::SeqCst);
    assert_eq!(batches.submits.load(Ordering::SeqCst), 0);
    let run_id = match &result {
        Ok(outcome) => outcome.run_id.clone(),
        Err(InspectError::IncompleteRun(run)) => run.run_id.clone(),
        Err(other) => panic!("expected a saved run, got {other}"),
    }
    .expect("the run was saved");
    let record = camerata_server::run_store::read_record(&run_id).unwrap();
    assert_eq!(
        record.status,
        camerata_server::run_store::RunStatus::Incomplete,
        "{:?}",
        record.incomplete_reasons
    );
    run_id
}

/// Resume `run_id` under `max_cost_usd`.
async fn resume(
    batches: &Arc<Batches>,
    run_id: &str,
    export: &Path,
    max_cost_usd: Option<f64>,
) -> Result<InspectOutcome, InspectError> {
    let seam = BatchSeam::new(Arc::new(Shared(batches.clone())));
    resume_inspect(
        run_id,
        &[],
        Some(export.to_path_buf()),
        max_cost_usd,
        true,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        seams(&seam),
    )
    .await
}

/// Everything a run tells the operator: its spend limit notes, notes, incomplete reasons, ledger
/// summary and failure lines.
fn told(result: &Result<InspectOutcome, InspectError>) -> String {
    match result {
        Ok(outcome) => format!(
            "{}\n{}\n{}\n{}\n{}",
            outcome
                .cost_cap
                .as_ref()
                .map(|c| c.notes.join("\n"))
                .unwrap_or_default(),
            outcome.run_notes.join("\n"),
            outcome.incomplete_reasons.join("\n"),
            outcome.ledger_summary,
            outcome.failure_lines.join("\n")
        ),
        Err(InspectError::IncompleteRun(run)) => format!(
            "{}\n{}\n{}",
            run.run_notes.join("\n"),
            run.ledger_summary,
            run.failure_lines.join("\n")
        ),
        Err(other) => other.to_string(),
    }
}

/// A resume of a run saved with a $50.00 estimate, under a $1.00 limit: the remaining estimate
/// pushes the first batch over the limit, so it is refused before it is submitted, with the same
/// sentence the app gives.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_refuses_a_batch_the_saved_estimate_pushes_over_the_limit() {
    if !typst_available("a_resume_refuses_a_batch_the_saved_estimate_pushes_over_the_limit") {
        return;
    }
    on_a_big_stack(async {
        let _env = env();
        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        let batches = Arc::new(Batches::default());
        let run_id = interrupted_run(&batches, repo.path(), &export).await;
        patch_saved_run(&run_id, |v| v["estimate_usd"] = serde_json::json!(50.0));

        let result = resume(&batches, &run_id, &export, Some(1.0)).await;
        assert_eq!(
            batches.submits.load(Ordering::SeqCst),
            0,
            "no batch was submitted past the limit the estimate says it would pass"
        );
        let text = told(&result);
        assert!(
            text.contains(
                "batch NOT submitted: spent $0.00 plus a projected $50.00 would pass the $1.00 \
                 limit"
            ),
            "{text}"
        );
    });
}

/// Fail closed: a resume under a limit whose saved estimate is missing is refused before any model
/// call, with the app's sentence.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_under_a_limit_with_no_saved_estimate_is_refused() {
    if !typst_available("a_resume_under_a_limit_with_no_saved_estimate_is_refused") {
        return;
    }
    on_a_big_stack(async {
        let _env = env();
        let repo = tempfile::tempdir().unwrap();
        stage_fixture(repo.path());
        let out = tempfile::tempdir().unwrap();
        let export = out.path().join("inspect.zip");
        let batches = Arc::new(Batches::default());
        let run_id = interrupted_run(&batches, repo.path(), &export).await;
        patch_saved_run(&run_id, |v| v["estimate_usd"] = Value::Null);

        let err = resume(&batches, &run_id, &export, Some(1.0))
            .await
            .expect_err("the resume is refused");
        let why = err.to_string();
        assert!(matches!(err, InspectError::Failed(_)), "{why}");
        assert!(why.contains("is missing"), "{why}");
        assert!(why.contains("$1.00 spend limit"), "{why}");
        assert!(why.contains("Nothing was sent to a model"), "{why}");
        assert_eq!(batches.submits.load(Ordering::SeqCst), 0);
    });
}
