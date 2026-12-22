//! #926: an app run's batch gate counts the run's saved estimate, as the command line's does.
//!
//! A submitted Message Batch cannot be cancelled cheaply, so the spend limit is checked before a
//! batch is submitted ([`crate::ai_audit::UsageMeter::batch_refusal_reason`]). A new command line
//! run hands the gate its pre-flight estimate of the whole run; the app saved the estimate (#852)
//! but never handed it to the gate, on a new run or on **Run what remains** (nor did the command
//! line's `--resume`: `crates/cli/tests/inspect_resume_batch_gate_e2e.rs`). So a batch the
//! remaining estimate pushes over the limit was submitted from the app. With the estimate, it is
//! refused with the command line's sentence, and a resume under a limit whose saved estimate is
//! missing or cannot be read is refused before any model call (fail closed).
//!
//! The rig is the engine finder on the API backend over the synthetic e2e repository, its model
//! a stand-in with a Message Batches API of its own ([`StandInBatches`]): it counts every batch
//! submitted and sends nothing anywhere. The first attempt's submissions and real-time calls
//! fail, so the run is saved incomplete with every scan part left; the tests then set the saved limit and estimate
//! and resume it.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use super::*;
use crate::ai_audit::{BatchApi, BatchSeam};
use crate::cockpit_resume_tests::{app_rig, audit_request, body_json, finished, AppRig};
use crate::cockpit_stop_resume_tests::on_runtime_workers;
use crate::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse,
};

/// The model: every real-time call gets the stand-in reply of its stage, billed nothing.
struct StandIn;

#[async_trait::async_trait]
impl LlmPort for StandIn {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if let Some(reply) = crate::rule_fit::judge::stand_in_response(&req) {
            return Ok(reply);
        }
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: crate::ai_audit::group_review::stand_in_reply(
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

/// A Message Batches API that sends nothing. It counts the batches submitted and refuses every
/// submission while its real-time side refuses. It counts one input token for every request, so
/// the exact projection of any batch is next to nothing and only the run's estimate can refuse it.
#[derive(Default)]
struct StandInBatches {
    realtime: StandInPort,
    submits: AtomicUsize,
}

impl StandInBatches {
    fn refusing(&self) -> bool {
        self.realtime.refuse.load(Ordering::SeqCst)
    }
}

/// The real-time side of the stand-in. While `refuse` is set it refuses every call too, so an
/// item whose batch was refused is not answered in real time either and stays left for a resume.
#[derive(Default)]
struct StandInPort {
    refuse: Arc<AtomicBool>,
}

#[async_trait::async_trait]
impl LlmPort for StandInPort {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        if self.refuse.load(Ordering::SeqCst) {
            anyhow::bail!("Messages API HTTP 400: invalid_request_error");
        }
        StandIn.complete(req).await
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

struct Shared(Arc<StandInBatches>);

#[async_trait::async_trait]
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
        if self.0.refusing() {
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

/// The rig, its batches and the key the API backend resolves with.
struct BatchRig {
    rig: AppRig,
    batches: Arc<StandInBatches>,
    _key: camerata_test_env::EnvGuard,
}

impl BatchRig {
    fn model(&self) -> Arc<dyn LlmPort> {
        Arc::new(BatchSeam::new(Arc::new(Shared(self.batches.clone()))))
    }

    /// Start an inspection as a Message Batch under `max_cost_usd`, as a rescan starts it (no
    /// start spend checks); the job's final state.
    async fn start(&self, max_cost_usd: Option<f64>) -> crate::jobs::JobState {
        let mut req = audit_request();
        req.mode = Some("batch".to_string());
        req.max_cost_usd = max_cost_usd;
        let job_id = crate::network_wait::with_app_run_model(
            self.model(),
            start_audit_job(&self.rig.state, req, AuditJobOptions::default()),
        )
        .await;
        finished(&self.rig.state, &job_id).await
    }

    /// `POST /api/inspections/:id/resume` ("Run what remains"); the resume job's final state.
    async fn resume(&self, run_id: &str) -> crate::jobs::JobState {
        let resp = crate::network_wait::with_app_run_model(
            self.model(),
            run_resume_start(
                State(self.rig.state.clone()),
                Path(run_id.to_string()),
                axum::extract::Query(ResumeQuery::default()),
            ),
        )
        .await
        .into_response();
        assert_eq!(resp.status(), StatusCode::OK);
        let body = body_json(resp).await;
        let job_id = body["job_id"].as_str().expect("a job").to_string();
        finished(&self.rig.state, &job_id).await
    }

    fn submits(&self) -> usize {
        self.batches.submits.load(Ordering::SeqCst)
    }

    /// The notes the spend limit kept on the project's last report.
    fn limit_notes(&self) -> Vec<String> {
        self.rig
            .state
            .get_last_scan(&self.rig.project_id)
            .and_then(|r| r.ledger.cost_cap().map(|c| c.notes.clone()))
            .unwrap_or_default()
    }
}

/// The engine finder on the API backend, with an Anthropic key set (nothing leaves the machine:
/// the model is the stand-in and the API address refuses every call).
fn batch_rig() -> BatchRig {
    let rig = app_rig("none", false);
    rig.state
        .projects
        .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
        .unwrap();
    BatchRig {
        rig,
        batches: Arc::new(StandInBatches::default()),
        _key: camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-real"),
    }
}

/// A saved inspection whose first attempt submitted no batch (every submission was refused by
/// the provider), so every scan part is left; no limit. Its id.
async fn interrupted_batch_run(rig: &BatchRig) -> String {
    rig.batches.realtime.refuse.store(true, Ordering::SeqCst);
    let job = rig.start(None).await;
    assert_eq!(job.status, "done", "{:?}", job.message);
    rig.batches.realtime.refuse.store(false, Ordering::SeqCst);
    assert_eq!(
        rig.submits(),
        0,
        "no batch was accepted on the first attempt"
    );
    let run_id = rig
        .rig
        .state
        .get_last_scan(&rig.rig.project_id)
        .and_then(|r| r.run_id)
        .expect("the scan was saved as a run");
    let record = crate::run_store::read_record(&run_id).unwrap();
    assert_eq!(
        record.status,
        crate::run_store::RunStatus::Incomplete,
        "{:?}",
        record.incomplete_reasons
    );
    run_id
}

/// Rewrite the saved record of `run_id`.
fn patch_saved_run(run_id: &str, patch: impl FnOnce(&mut serde_json::Value)) {
    let path = crate::run_store::runs_dir().join(run_id).join("run.json");
    let mut value: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    patch(&mut value);
    std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// The issue's case: **Run what remains** on a run saved with a $50.00 estimate under a $1.00
/// limit. The remaining estimate pushes the first batch over the limit, so it is refused before
/// it is submitted, with the command line's sentence. Before #926 the app's gate had no estimate:
/// it projected one input token per request and submitted the batch.
#[test]
#[serial_test::serial(process_env)]
fn run_what_remains_refuses_a_batch_the_saved_estimate_pushes_over_the_limit() {
    on_runtime_workers(async {
        let rig = batch_rig();
        let run_id = interrupted_batch_run(&rig).await;
        patch_saved_run(&run_id, |v| {
            v["estimate_usd"] = serde_json::json!(50.0);
            v["args"]["max_cost_usd"] = serde_json::json!(1.0);
        });

        let job = rig.resume(&run_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_eq!(
            rig.submits(),
            0,
            "no batch was submitted past the limit the estimate says it would pass"
        );
        let notes = rig.limit_notes();
        let expected = crate::ai_audit::UsageMeter::with_controls(crate::cost_cap::RunControls {
            max_cost_usd: Some(1.0),
            estimate_hint_usd: Some(50.0),
            ..crate::cost_cap::RunControls::default()
        })
        .batch_refusal_reason(Some(0.0))
        .expect("the gate refuses");
        assert!(
            notes.iter().any(|n| n == &expected),
            "the refusal is the command line's sentence, {expected:?}: {notes:?}"
        );
        assert!(
            notes
                .iter()
                .any(|n| n.contains("plus a projected $50.00 would pass the $1.00 limit")),
            "{notes:?}"
        );
    });
}

/// Fail closed: a resume under a spend limit that would submit batches, whose saved estimate is
/// missing or cannot be read, is refused before any model call. The gate could not count the
/// work that remains, and a batch cannot be taken back. Before #926 the resume submitted.
#[test]
#[serial_test::serial(process_env)]
fn run_what_remains_under_a_limit_with_no_usable_saved_estimate_is_refused() {
    on_runtime_workers(async {
        let rig = batch_rig();
        let run_id = interrupted_batch_run(&rig).await;
        let segments = crate::run_store::read_record(&run_id)
            .unwrap()
            .segments
            .len();
        for (saved, says) in [
            (serde_json::Value::Null, "is missing"),
            (serde_json::json!(-3.0), "cannot be read"),
        ] {
            patch_saved_run(&run_id, |v| {
                v["estimate_usd"] = saved.clone();
                v["args"]["max_cost_usd"] = serde_json::json!(1.0);
            });
            let job = rig.resume(&run_id).await;
            let why = job.message.clone().unwrap_or_default();
            assert_eq!(job.status, "failed", "{saved}: {why}");
            assert!(why.contains(says), "{saved}: {why}");
            assert!(why.contains("$1.00 spend limit"), "{why}");
            assert!(why.contains("Nothing was sent to a model"), "{why}");
            assert!(!why.contains('\u{2014}'), "{why}");
            assert_eq!(rig.submits(), 0, "{saved}: no batch was submitted");
        }
        // As a resume refused for an unpriced stored reply (#576): the refused session's segment
        // is taken off the record, so it shows no session that did no work.
        assert_eq!(
            crate::run_store::read_record(&run_id)
                .unwrap()
                .segments
                .len(),
            segments,
            "a refused resume leaves no session on the run"
        );

        // With no limit there is nothing to hold, so the same resume runs.
        patch_saved_run(&run_id, |v| {
            v["estimate_usd"] = serde_json::Value::Null;
            v["args"]["max_cost_usd"] = serde_json::Value::Null;
        });
        let job = rig.resume(&run_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert!(rig.submits() > 0, "the resume with no limit submitted");
    });
}

/// A new app run hands the gate the pre-flight estimate it saves, as `camerata inspect` does. A
/// limit under that estimate refuses the first batch; before #926 the app's gate projected one
/// input token per request and submitted.
#[test]
#[serial_test::serial(process_env)]
fn a_new_app_batch_run_refuses_a_batch_its_preflight_estimate_pushes_over_the_limit() {
    on_runtime_workers(async {
        let rig = batch_rig();
        let job = rig.start(Some(0.01)).await;
        assert_eq!(job.status, "done", "{:?}", job.message);
        let run_id = rig
            .rig
            .state
            .get_last_scan(&rig.rig.project_id)
            .and_then(|r| r.run_id)
            .expect("the scan was saved as a run");
        let estimate = crate::run_store::read_record(&run_id)
            .unwrap()
            .estimate_usd
            .expect("the run saved its pre-flight estimate");
        assert!(estimate > 0.01, "the estimate passes the limit: {estimate}");
        assert_eq!(rig.submits(), 0, "no batch was submitted");
        let notes = rig.limit_notes();
        assert!(
            notes.iter().any(|n| n.starts_with("batch NOT submitted")
                && n.contains(&format!(
                    "plus a projected ${estimate:.2} would pass the $0.01 limit"
                ))),
            "{notes:?}"
        );
    });
}
