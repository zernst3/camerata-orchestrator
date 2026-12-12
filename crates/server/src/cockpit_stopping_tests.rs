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
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig, WORKER_STACK};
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
    on_runtime_workers(async {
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

/// A stand-in piece agent that reads its piece in full and reports one problem at the first line
/// of its first file, so the stages after the finder have something to send as a batch. Every
/// rule of the checklist is answered clean, and the joints call finds nothing.
#[derive(Clone, Default)]
struct FindsOne;

impl FindsOne {
    fn checklist_rules(room: &crate::ai_audit::agent_finder::Room) -> Vec<String> {
        let text = room
            .read("_camerata/checklist.md", 1, 2_000)
            .map(|r| r.text)
            .unwrap_or_default();
        text.lines()
            .filter_map(|l| l.split_once('\t').map(|(_, rest)| rest))
            .filter_map(|l| l.strip_prefix("## "))
            .filter_map(|l| l.split_once(": ").map(|(id, _)| id.trim().to_string()))
            .collect()
    }

    fn script(
        room: &crate::ai_audit::agent_finder::Room,
    ) -> Vec<crate::ai_audit::agent_finder::ScriptStep> {
        use crate::ai_audit::agent_finder::ScriptStep;
        let out = |file: &str, text: String| ScriptStep::Write {
            path: format!("_camerata/out/{file}"),
            text,
        };
        if !room.extra_files().is_empty() {
            return vec![
                out("problems-1.json", "[]".to_string()),
                out("leads-answers.json", "[]".to_string()),
            ];
        }
        let mut steps = Vec::new();
        for (path, lines) in room.piece_line_counts() {
            let mut first = 1;
            while first <= lines {
                steps.push(ScriptStep::Read {
                    path: path.clone(),
                    first_line: first,
                    count: 1_000,
                });
                first += 1_000;
            }
        }
        let place = room.piece_files().first().cloned().unwrap_or_default();
        let code = room
            .read(&place, 1, 1)
            .ok()
            .and_then(|r| {
                r.text
                    .lines()
                    .next()
                    .and_then(|l| l.split_once('\t'))
                    .map(|(_, code)| code.trim().to_string())
            })
            .unwrap_or_default();
        let problems = serde_json::json!([{
            "n": 1, "path": place, "line": 1, "end_line": 1, "severity": "high",
            "title": format!("Input is not checked in {place}"), "code": code,
            "what": "The function trusts the value its caller passes in.",
            "why": "A caller can pass a value the function does not expect.",
            "business": "The product's data can quietly go wrong.",
            "fix": "Check the value before it is used.", "sure": "yes", "effort": "low",
            "label": "unchecked-input"
        }]);
        let answers: Vec<serde_json::Value> = Self::checklist_rules(room)
            .iter()
            .map(|id| {
                serde_json::json!({"rule": id, "answer": "clean", "places": [{"path": place, "line": 1}]})
            })
            .collect();
        steps.push(out("problems-1.json", problems.to_string()));
        steps.push(out(
            "checklist.json",
            serde_json::json!({"citations": [], "answers": answers}).to_string(),
        ));
        steps.push(out(
            "card.md",
            "Entry points: none. It trusts its callers.".to_string(),
        ));
        steps.push(out("unread.json", "[]".to_string()));
        steps
    }
}

#[async_trait::async_trait]
impl crate::ai_audit::agent_finder::PieceAgent for FindsOne {
    async fn run(
        &self,
        room: &crate::ai_audit::agent_finder::Room,
        brief: &str,
        limits: &crate::ai_audit::agent_finder::PieceLimits,
    ) -> anyhow::Result<crate::ai_audit::agent_finder::AgentRun> {
        crate::ai_audit::agent_finder::ScriptedAgent::new(Self::script(room))
            .with_usage(crate::ai_audit::agent_finder::TurnUsage {
                input_tokens: 1_000,
                output_tokens: 100,
                cache_read_input_tokens: 0,
                cache_creation_input_tokens: 0,
                cost_usd: Some(0.01),
            })
            .run(room, brief, limits)
            .await
    }

    async fn follow_up(
        &self,
        _room: &crate::ai_audit::agent_finder::Room,
        _prior: &crate::ai_audit::agent_finder::AgentRun,
        turn: &crate::ai_audit::agent_finder::FollowUp,
        _limits: &crate::ai_audit::agent_finder::PieceLimits,
    ) -> anyhow::Result<crate::ai_audit::agent_finder::AgentRun> {
        anyhow::bail!("no follow-up was expected: {}", turn.message)
    }
}

/// #947: a Stop while a stage's batch is live, at a provider that never answers the cancel. The
/// stage's cancel is bounded ([`crate::ai_audit::stage_batch::StageSettings::cancel_timeout`], one
/// second here): the job reads "stopping" after the click, then "cancelled" once the bound has
/// passed and the body has let go of the run's lock, and the run's notes say the batch could not
/// be cancelled at the provider. Before the bound the body waited on the cancel for as long as the
/// provider took, so the job read "stopping" with no end.
#[test]
#[serial_test::serial(process_env)]
fn a_stop_whose_cancel_the_provider_never_answers_reads_cancelled_after_the_bound() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for("a_stop_whose_cancel_the_provider_never") {
            return;
        }
        let rig = rig();
        let _key = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-test-not-a-real-key");
        let _poll = camerata_test_env::EnvGuard::set("CAMERATA_BATCH_POLL_SECS", "1");
        rig.state
            .projects
            .set_backend(&rig.project_id, crate::project::ProjectBackend::Api)
            .unwrap();
        let _no_warm = camerata_test_env::EnvGuard::set(
            crate::efficiency::EFFICIENCY_ENV,
            "terse_output=off,warm_schedule=off,batch_warm=off",
        );
        // The provider never lets a cancel answer: nothing below adds a permit.
        let provider = Arc::new(HeldCancel::default());
        let model: Arc<dyn LlmPort> = Arc::new(BatchSeam::new(provider.clone()));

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
                Arc::new(FindsOne),
                crate::ai_audit::stage_batch::with_stage_cancel_timeout(
                    std::time::Duration::from_secs(1),
                    start_audit_job(&rig.state, req, AuditJobOptions::default()),
                ),
            ),
        )
        .await;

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
        assert_eq!(
            rig.state.jobs.get(&job_id).unwrap().status,
            "stopping",
            "the run still holds its lock at the click"
        );

        // The cancel is asked and never answered; the bound ends the wait on it.
        let read_end = async {
            while ends.lock().unwrap().is_empty() {
                ended.notified().await;
            }
        };
        if tokio::time::timeout(std::time::Duration::from_secs(60), read_end)
            .await
            .is_err()
        {
            panic!(
                "the job still read {} a minute after the Stop, with cancels asked {:?} and runs \
                 locked {:?}",
                rig.state.jobs.get(&job_id).unwrap().status,
                provider.cancels(),
                live_runs()
            );
        }
        assert!(
            !provider.cancels().is_empty(),
            "the stop asked the provider to cancel"
        );
        assert_eq!(
            *ends.lock().unwrap(),
            vec!["read cancelled: runs still locked []".to_string()],
            "the job reads cancelled once its run's lock is free"
        );
        let job = rig.state.jobs.get(&job_id).unwrap();
        assert_eq!(job.status, "cancelled");
        // The stop wrote on the run's record that the batch could not be canceled at the
        // provider and may still be billed.
        let runs: Vec<_> = std::fs::read_dir(crate::run_store::runs_dir())
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .collect();
        assert_eq!(runs.len(), 1, "{runs:?}");
        let record = std::fs::read_to_string(runs[0].join("run.json")).unwrap();
        assert!(
            record.contains(
                "these batches could not be canceled and may still be billed: msgbatch_acme_held_0"
            ),
            "the run's record does not say the batch may still be billed: {record}"
        );
    });
}

/// [`on_runtime_workers`] on a current-thread runtime, on a thread with the same 2 MiB stack: a
/// task the test spawns runs only once the test itself waits, so the test can act between the
/// spawn and the task's first poll.
fn on_one_runtime_worker<F: std::future::Future<Output = ()> + Send + 'static>(fut: F) {
    std::thread::Builder::new()
        .name("runtime-worker".to_string())
        .stack_size(WORKER_STACK)
        .spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(fut);
        })
        .unwrap()
        .join()
        .expect("the work finishes on a 2 MiB runtime worker");
}

/// #947: a Stop that lands after the job is started but before its task has first run. The job's
/// end is held before the task is spawned, so the job reads "stopping" (its body has not run, let
/// alone let go of anything), then "cancelled" once the body has seen the Stop and ended. The
/// inspection is the stop and resume rig's, on its stand-in finder.
#[test]
#[serial_test::serial(process_env)]
fn a_stop_before_the_job_first_runs_reads_stopping_then_cancelled() {
    on_one_runtime_worker(async {
        if !camerata_test_env::python3_on_path_for("a_stop_before_the_job_first_runs") {
            return;
        }
        let rig = rig();
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()),
            start_audit_job(&rig.state, request(None), AuditJobOptions::default()),
        )
        .await;
        assert_eq!(
            rig.state.jobs.get(&job_id).unwrap().status,
            "running",
            "{:?}",
            rig.state.jobs.get(&job_id).unwrap().message
        );
        // Nothing has yielded since the spawn: the job's task has not run yet.
        rig.state.jobs.cancel(&job_id);
        assert_eq!(
            rig.state.jobs.get(&job_id).unwrap().status,
            "stopping",
            "a Stop before the job's task first runs"
        );
        let job = crate::cockpit_resume_tests::finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "cancelled", "{:?}", job.message);
    });
}
