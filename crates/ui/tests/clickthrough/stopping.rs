//! #947, clicked through on the whole-app harness (#757): **Stop scan** reads **Stopping...** until
//! the run's lock is free, and only then Cancelled.
//!
//! The rehearsal's batch API answers the inspection's batch passes, with one change in front of it
//! ([`HeldCancel`]): a batch stays in progress until its cancel has answered, and the provider holds
//! every cancel open until the test lets it go. So after the click the run is still canceling its
//! batch at the provider, holding the run's lock, for exactly as long as the test says: no clock
//! decides what the screen shows. The test starts an inspection, waits for its batch, clicks
//! **Stop scan**, reads "Stopping..." with the note and no second Stop, lets the cancel answer, and
//! reads the scan's end. Then it reads the saved run's plan, as **Run what remains** asks for it,
//! and the plan is not refused as busy. Run it with `scripts/clickthrough.sh`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use camerata_server::ai_audit::BatchApi;
use camerata_server::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse,
};
use serde_json::json;
use tokio::sync::Semaphore;

use super::app_server::BATCH_FRONT;
use super::full_app::INSPECTION;
use super::support::{get_status, Seed, Stack};
use crate::rehearsal::Batches;

/// The note the scan screen shows while the stop is not over (the app's `STOPPING_NOTE`).
const STOPPING_NOTE: &str = "Stopping: the run is still canceling its work at the model provider. Run what remains turns on once it has stopped.";

/// Batches submitted through the front, cancels asked and the batches whose cancel answered.
static SUBMITS: AtomicUsize = AtomicUsize::new(0);
static CANCELS: AtomicUsize = AtomicUsize::new(0);
static CANCELED: Mutex<Vec<String>> = Mutex::new(Vec::new());
/// Opened by the test: every cancel waiting on it answers then.
static RELEASE: Semaphore = Semaphore::const_new(0);

/// The rehearsal's batch API with the provider's cancel held open.
struct HeldCancel(Arc<Batches>);

fn held(batches: Arc<Batches>) -> Arc<dyn BatchApi> {
    Arc::new(HeldCancel(batches))
}

fn canceled(batch_id: &str) -> bool {
    CANCELED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .any(|c| c == batch_id)
}

#[async_trait::async_trait]
impl LlmPort for HeldCancel {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.0.realtime().complete(req).await
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.0.realtime().complete_streaming(req, on_delta).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[async_trait::async_trait]
impl BatchApi for HeldCancel {
    fn has_api_key(&self) -> bool {
        self.0.has_api_key()
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, req: &LlmRequest, model: &str) -> Option<u64> {
        self.0.count_input_tokens(req, model).await
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        let id = self.0.submit(items).await?;
        SUBMITS.fetch_add(1, Ordering::SeqCst);
        Ok(id)
    }
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        if canceled(batch_id) {
            return self.0.poll(batch_id).await;
        }
        // In progress until its cancel answers, as a real batch the run is waiting on.
        Ok(BatchStatus {
            processing_status: "in_progress".to_string(),
            request_counts: BatchRequestCounts::default(),
        })
    }
    async fn fetch(&self, batch_id: &str, ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        if canceled(batch_id) {
            // Canceled before it was processed: no row answers.
            return Ok(Vec::new());
        }
        self.0.fetch(batch_id, ttl).await
    }
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        CANCELS.fetch_add(1, Ordering::SeqCst);
        let _permit = RELEASE.acquire().await?;
        CANCELED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(batch_id.to_string());
        Ok(())
    }
}

/// Wait until `ready` holds for what the server's batch API has seen. The deadline only turns a
/// run that never gets there into a failure that says so.
fn until(what: &str, ready: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(120);
    while !ready() {
        assert!(
            Instant::now() < deadline,
            "the run never got to {what}: {} batch(es) submitted, {} cancel(s) asked",
            SUBMITS.load(Ordering::SeqCst),
            CANCELS.load(Ordering::SeqCst)
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn stop_scan_reads_stopping_until_the_run_lets_go_then_run_what_remains_plans() {
    // Set under the harness's serial lock, and taken by this stack's server, so no other test's
    // stack in this process gets the held cancel.
    let stack = Stack::open_app_with(Seed::Inspect, |_| {
        *BATCH_FRONT
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(held);
    });
    stack.open_project("Acme Portal", &INSPECTION);

    // Start an inspection on the seeded repository, as a person does.
    stack.script_platform(&json!({ "folders": [stack.clone] }));
    stack.click("[data-tour='repo-add']", "");
    stack.wait_text(".onboard-repo-chip-name", "acme/portal");
    stack.click(".onboard-cta", "Propose rules");
    stack.click(
        "[data-tour='run-inspection']",
        "Inspect code against selected rules",
    );
    stack.wait_for(
        "the pre-flight's Start to be on",
        "!!document.querySelector('#preflight-start:not([disabled])')",
    );
    let before_start = stack.mark();
    stack.click("#preflight-start", "Start inspection");

    // A batch is live at the provider: Stop.
    until("a batch at the provider", || {
        SUBMITS.load(Ordering::SeqCst) > 0
    });
    stack.click(".audit-thinking .btn-stop", "Stop scan");
    until("the cancel of its batch", || {
        CANCELS.load(Ordering::SeqCst) > 0
    });

    // The provider holds the cancel open: the run still holds its lock, and the screen says so.
    stack.wait_text(".audit-stopping .audit-thinking-label", "Stopping");
    assert_eq!(stack.text(".audit-stopping-note").trim(), STOPPING_NOTE);
    assert!(
        !stack.js_bool("!!document.querySelector('.btn-stop')"),
        "a stopping scan offers no second Stop"
    );

    // The provider answers: the run lets go of its lock and the scan reads its end.
    RELEASE.add_permits(1_024);
    stack.wait_for(
        "the scan to read its end",
        "!document.querySelector('.audit-stopping') && !document.querySelector('.audit-thinking')",
    );

    // The stopped run is saved. Its plan, as Run what remains asks for it, is not refused as busy.
    let started: Vec<_> = stack
        .requests_since(before_start)
        .into_iter()
        .filter(|r| r.method == "POST" && r.path() == "/api/onboard/audit/start")
        .collect();
    assert_eq!(started.len(), 1, "one inspection was started by the click");
    let runs = camerata_server::run_store::runs_dir();
    let run_ids: Vec<String> = std::fs::read_dir(&runs)
        .expect("the state folder holds the run")
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(run_ids.len(), 1, "{run_ids:?}");
    let (status, plan) = get_status(&format!(
        "{}/api/inspections/{}/plan",
        stack.server, run_ids[0]
    ));
    assert_eq!(status, 200, "{plan}");
    assert!(
        !plan.contains("being worked on right now"),
        "Run what remains was refused as busy once the scan read its end: {plan}"
    );
    stack.assert_no_model_calls();
}
