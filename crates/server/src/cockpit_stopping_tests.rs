//! #947: the cockpit's Stop reads "stopping" until the run's lock is free.
//!
//! After Stop, the job's body still holds the run's lock while each live batch is canceled at the
//! provider. The job used to read "cancelled" at the click, so "Run what remains" asked in that
//! window was refused as busy while the screen said the run had stopped. Now the job reads
//! "stopping" until its body has let go of the lock, and "cancelled" only then.
//!
//! The test holds the provider's cancel open: nothing here waits on a clock to pass. The
//! inspection is the stop and resume rig's ([`crate::cockpit_stop_resume_tests`]): its agent
//! finder runs on the scripted stand-in, and the stages after it go to a fake Message Batches API
//! whose batches stay in progress and whose cancel answers only when the test lets it.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::{Notify, Semaphore};

use super::*;
use crate::ai_audit::{BatchApi, BatchSeam};
use crate::cockpit_stop_resume_tests::{on_big_stacks, request, rig};
use crate::llm::{
    BatchItem, BatchRequestCounts, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest,
    LlmResponse,
};

/// A provider whose batches stay in progress and whose cancel is held until the test releases it.
/// A batch reads "ended" once its cancel has answered, as a real batch does once its cancel is
/// done; until then the run's body keeps polling it, with the run's lock held.
struct HeldCancel {
    submits: AtomicUsize,
    /// Every cancel asked, by batch id, in order.
    cancels: Mutex<Vec<String>>,
    /// The batches whose cancel has answered.
    canceled: Mutex<Vec<String>>,
    /// Told each time a batch is submitted and each time a cancel is asked.
    changed: Notify,
    /// Opened by the test: every cancel waiting on it answers then.
    release: Semaphore,
}

impl Default for HeldCancel {
    fn default() -> Self {
        Self {
            submits: AtomicUsize::new(0),
            cancels: Mutex::default(),
            canceled: Mutex::default(),
            changed: Notify::new(),
            release: Semaphore::new(0),
        }
    }
}

impl HeldCancel {
    fn cancels(&self) -> Vec<String> {
        self.cancels.lock().unwrap().clone()
    }

    /// Wait until `ready` holds, woken by every submit and cancel. The deadline only turns a run
    /// that never gets there into a failure that says so.
    async fn until(&self, what: &str, ready: impl Fn(&Self) -> bool) {
        let wait = async {
            loop {
                // Registered before the check, so a change between the two is not missed.
                let changed = self.changed.notified();
                tokio::pin!(changed);
                changed.as_mut().enable();
                if ready(self) {
                    return;
                }
                changed.await;
            }
        };
        if tokio::time::timeout(std::time::Duration::from_secs(300), wait)
            .await
            .is_err()
        {
            panic!(
                "the run never got to {what}: {} batch(es) submitted, cancels asked {:?}",
                self.submits.load(Ordering::SeqCst),
                self.cancels()
            );
        }
    }
}

#[async_trait::async_trait]
impl LlmPort for HeldCancel {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("this test expects no real-time model call")
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[async_trait::async_trait]
impl BatchApi for HeldCancel {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, _items: Vec<BatchItem>) -> anyhow::Result<String> {
        let n = self.submits.fetch_add(1, Ordering::SeqCst);
        self.changed.notify_waiters();
        Ok(format!("msgbatch_acme_held_{n}"))
    }
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        let ended = self.canceled.lock().unwrap().iter().any(|c| c == batch_id);
        Ok(BatchStatus {
            processing_status: if ended { "ended" } else { "in_progress" }.to_string(),
            request_counts: BatchRequestCounts::default(),
        })
    }
    async fn fetch(&self, _batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        Ok(Vec::new())
    }
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        self.cancels.lock().unwrap().push(batch_id.to_string());
        self.changed.notify_waiters();
        // Held open until the test lets every cancel answer.
        let _permit = self.release.acquire().await?;
        self.canceled.lock().unwrap().push(batch_id.to_string());
        Ok(())
    }
}

/// `POST` `uri` through the app's router, as the cockpit sends it; the status.
async fn post(state: &AppState, uri: &str) -> StatusCode {
    use tower::ServiceExt;
    router(state.clone())
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri(uri)
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
}

/// The runs of the state folder something is working on right now (the run's lock is held).
fn live_runs() -> Vec<String> {
    let mut live: Vec<String> = std::fs::read_dir(crate::run_store::runs_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| crate::run_store::liveness_of(&e.path()) == crate::run_store::Liveness::Live)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    live.sort();
    live
}

/// #947: the cockpit's Stop on an app inspection whose batch is live. While the provider holds
/// the cancel open the job reads "stopping" and the run is still locked, so the screen never
/// says the run has stopped while "Run what remains" would be refused as busy. Once the cancel
/// answers and the body lets go of the lock, the job reads "cancelled", and at that very instant
/// (the job store's end hook) no run is locked. Before the fix the job read "cancelled" at the
/// click, with the run still locked.
#[test]
#[serial_test::serial(process_env)]
fn a_stopped_app_inspection_reads_stopping_until_its_run_lock_is_free() {
    on_big_stacks(async {
        if !camerata_test_env::python3_on_path_for("a_stopped_app_inspection_reads_stopping") {
            return;
        }
        let rig = rig();
        // The API backend, so the stages after the finder go to the batch API. The key never
        // leaves the process: the fake below answers every call.
        let _key = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-a-real-key");
        let _poll = camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1");
        rig.state
            .projects
            .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
            .unwrap();
        // The engine finder: its scan passes are what the batch carries. No warm call either, so
        // the first thing the run sends is the batch.
        let project = rig.state.projects.get(&rig.project_id).unwrap();
        rig.state
            .projects
            .set_review_settings(
                &rig.project_id,
                camerata_api_types::project::ReviewSettings {
                    finder: camerata_api_types::project::ProjectFinder::Engine,
                    ..project.review
                },
            )
            .unwrap()
            .unwrap();
        let _no_warm = camerata_test_env::EnvGuard::set(
            crate::efficiency::EFFICIENCY_ENV,
            "terse_output=off,warm_schedule=off,batch_warm=off",
        );
        let provider = Arc::new(HeldCancel::default());
        let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(provider.clone()));

        // What the job reads at the instant it reads its end, and a wake-up for the test.
        let ends: Arc<Mutex<Vec<String>>> = Arc::default();
        let ended = Arc::new(Notify::new());
        let _hook = {
            let (ends, ended) = (ends.clone(), ended.clone());
            rig.state.jobs.on_end_for_tests(Arc::new(move |_, job| {
                ends.lock().unwrap().push(format!(
                    "read {}: runs still locked {:?}",
                    job.status,
                    live_runs()
                ));
                ended.notify_one();
            }))
        };

        let mut req = request(None);
        req.mode = Some("batch".to_string());
        let job_id = crate::network_wait::with_app_run_model(
            model,
            crate::ai_audit::agent_finder::run::with_agent_override(
                Arc::new(rig.agent.clone()),
                start_audit_job(&rig.state, req, AuditJobOptions::default()),
            ),
        )
        .await;

        // A batch is live at the provider: the Stop.
        let started = job_id.clone();
        tokio::select! {
            () = provider.until("a batch submit", |p| p.submits.load(Ordering::SeqCst) > 0) => {}
            job = crate::cockpit_resume_tests::finished(&rig.state, &started) => {
                panic!("the job ended before any batch was submitted: {} {:?}", job.status, job.message)
            }
        }
        assert_eq!(
            post(
                &rig.state,
                &format!("/api/onboard/audit/job/{job_id}/cancel")
            )
            .await,
            StatusCode::NO_CONTENT,
            "the cockpit's Stop"
        );

        // The stop asks the provider to cancel the live batch, and the provider holds the cancel
        // open. The batch reads in progress until the cancel answers, so the job's body is still
        // at work, holding the run's lock.
        provider
            .until("the cancel of the live batch", |p| !p.cancels().is_empty())
            .await;
        let job = rig.state.jobs.get(&job_id).unwrap();
        assert_eq!(
            job.status,
            "stopping",
            "the job read {} while its run is still locked {:?} and the provider has not \
             answered the cancel",
            job.status,
            live_runs()
        );
        assert_eq!(
            live_runs().len(),
            1,
            "the run is locked while the cancel is held"
        );
        assert!(
            ends.lock().unwrap().is_empty(),
            "{:?}",
            ends.lock().unwrap()
        );

        // The provider answers: the body ends, lets go of the lock and the job reads its end.
        provider.release.add_permits(1_024);
        let read_end = async {
            while ends.lock().unwrap().is_empty() {
                ended.notified().await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(300), read_end)
            .await
            .expect("the job read its end once the cancel answered");
        assert_eq!(
            *ends.lock().unwrap(),
            vec!["read cancelled: runs still locked []".to_string()],
            "the job reads cancelled only once its run's lock is free"
        );
        assert_eq!(rig.state.jobs.get(&job_id).unwrap().status, "cancelled");
    });
}
