//! The live scan view tells the truth (#195, #197): an inspection started from the app on the
//! agent finder, on the stop-and-resume rig ([`crate::cockpit_stop_resume_tests`]): a scripted
//! stand-in reviews three pieces one at a time and charges a fixed amount for each, and the fake
//! `claude` plays the stages after the finder. No live or paid model call.
//!
//! * #195: the stall warning reads the job's idle time. Each piece here makes the job look as if
//!   nothing had happened on it for a very long time just before its turn comes back (as a long
//!   model turn does); the next piece must find the job active again, because the turn that came
//!   back is progress.
//! * #197: the usage meter in the nav reads the app's usage ledger; the scan's own readings are
//!   the cost panel (the cost checkpoint's "Spent") and the actual cost on the report. For a run
//!   that is the only spend of the session, the three agree.

use std::sync::{Arc, Mutex};

use crate::ai_audit::agent_finder::{AgentRun, FollowUp, PieceAgent, PieceLimits, Room};
use crate::cockpit_stop_resume_tests::{on_runtime_workers, request, rig, StandIn};
use crate::{start_audit_job, AppState, AuditJobOptions};

/// The stall warning's threshold in the live scan view (`scan_results.rs`): two minutes.
const STALL_WARNING_MS: u128 = 120_000;

/// The stand-in, with a look at the job between its pieces: at the start of each call it notes
/// how long the job has been idle, and before its answer comes back it ages the job's activity
/// as a long model turn would.
#[derive(Clone)]
struct QuietTurns {
    inner: StandIn,
    state: AppState,
    job: Arc<Mutex<Option<String>>>,
    idle_at_start: Arc<Mutex<Vec<(String, u128)>>>,
}

impl QuietTurns {
    async fn job_id(&self) -> String {
        loop {
            if let Some(id) = self.job.lock().unwrap().clone() {
                return id;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
    }

    fn key(room: &Room) -> String {
        if room.extra_files().is_empty() {
            room.piece_files()
                .first()
                .and_then(|p| p.split('/').next())
                .unwrap_or_default()
                .to_string()
        } else {
            "joints".to_string()
        }
    }
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

#[async_trait::async_trait]
impl PieceAgent for QuietTurns {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        let id = self.job_id().await;
        let idle = self
            .state
            .jobs
            .idle_ms(&id, now_ms())
            .expect("the job is known");
        self.idle_at_start
            .lock()
            .unwrap()
            .push((Self::key(room), idle));
        let answer = self.inner.run(room, brief, limits).await;
        // The turn took a long while and nothing else happened on the job meanwhile.
        self.state.jobs.age_activity_for_test(&id);
        answer
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.inner.follow_up(room, prior, turn, limits).await
    }
}

/// #195: while the agent finder works, every turn that comes back is progress on the job, so the
/// next piece starts on a job that is not idle, and the live view's stall warning (idle above two
/// minutes) stays down. Before the fix nothing the finder did touched the job, so from the second
/// piece on the job read as idle since the moment its activity was last aged.
#[test]
#[serial_test::serial(process_env)]
fn the_agent_finders_turns_keep_the_scan_job_active() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "the_agent_finders_turns_keep_the_scan_job_active",
        ) {
            return;
        }
        let rig = rig();
        let agent = QuietTurns {
            inner: rig.agent.clone(),
            state: rig.state.clone(),
            job: Arc::new(Mutex::new(None)),
            idle_at_start: Arc::new(Mutex::new(Vec::new())),
        };
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(None), AuditJobOptions::default()),
        )
        .await;
        *agent.job.lock().unwrap() = Some(job_id.clone());
        let job = crate::cockpit_resume_tests::finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);

        let seen = agent.idle_at_start.lock().unwrap().clone();
        let keys: Vec<&str> = seen.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(keys, ["alpha", "beta", "gamma", "joints"], "{seen:?}");
        for (key, idle) in &seen[1..] {
            assert!(
                *idle < STALL_WARNING_MS,
                "the {key} call started on a job idle for {idle} ms: the turn before it came back \
                 and did not count as progress, so the live view would warn of a stall over a \
                 finder that is working ({seen:?})"
            );
        }
    });
}

/// #197: the usage meter and the scan's own spend readings show the same whole figure. The run
/// is the only spend of the session, so the usage meter's total is the run's: the finder's three
/// pieces and joints call ($18.50 from the stand-in) and the stages the fake `claude` plays.
/// Before the fix the finder's calls reached the run's meter (and so the cost panel and the
/// actual cost) but never the usage meter, which showed the later stages alone.
#[test]
#[serial_test::serial(process_env)]
fn the_usage_meter_and_the_scans_own_spend_show_the_same_figure() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "the_usage_meter_and_the_scans_own_spend_show_the_same_figure",
        ) {
            return;
        }
        let rig = rig();
        let before = rig.state.usage_ledger.snapshot();
        assert_eq!(before.calls, 0, "nothing was spent before the run");
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(
                &rig.state,
                // A limit well above the run's cost: the cost panel shows, and nothing pauses.
                request(Some(1_000.0)),
                AuditJobOptions::default(),
            ),
        )
        .await;
        let job = crate::cockpit_resume_tests::finished(&rig.state, &job_id).await;
        assert_eq!(job.status, "done", "{:?}", job.message);

        let meter = rig.state.usage_ledger.snapshot();
        let report = job.report.as_ref().expect("the job has its report");
        let actual = report
            .actual_usage
            .as_ref()
            .expect("the report has its usage");
        let panel = job
            .cost_checkpoint
            .as_ref()
            .expect("a run with a spend limit shows the cost panel");
        let cents = |usd: f64| (usd * 100.0).round() as i64;
        assert!(
            actual.cost_usd >= 18.5,
            "the finder's pieces and joints call are in the run's own figure: {}",
            actual.cost_usd
        );
        assert_eq!(
            cents(meter.total_cost_usd),
            cents(actual.cost_usd),
            "the usage meter shows ${:.2} and the run's actual cost is ${:.2}",
            meter.total_cost_usd,
            actual.cost_usd
        );
        assert_eq!(
            cents(meter.total_cost_usd),
            cents(panel.spent_usd),
            "the usage meter shows ${:.2} and the cost panel says spent ${:.2}",
            meter.total_cost_usd,
            panel.spent_usd
        );
        assert_eq!(
            meter.calls, actual.calls,
            "the usage meter and the run count the same calls"
        );
    });
}

/// The job reads done only once its run has let go of the run's folder: the cockpit offers Run
/// what remains the moment the job ends, and a resume refuses a run whose folder is still held
/// ("being worked on right now"). The job's end is held until the run's lock is free (#942, the
/// end hold in `jobs/end_hold.rs`); this reads the lock with a tight poll the moment the job ends.
#[test]
#[serial_test::serial(process_env)]
fn the_job_reads_done_only_once_its_run_has_let_go_of_the_folder() {
    on_runtime_workers(async {
        if !camerata_test_env::python3_on_path_for(
            "the_job_reads_done_only_once_its_run_has_let_go_of_the_folder",
        ) {
            return;
        }
        let rig = rig();
        let job_id = crate::ai_audit::agent_finder::run::with_agent_override(
            Arc::new(rig.agent.clone()) as Arc<dyn PieceAgent>,
            start_audit_job(&rig.state, request(None), AuditJobOptions::default()),
        )
        .await;
        let started = std::time::Instant::now();
        let job = loop {
            let job = rig.state.jobs.get(&job_id).expect("the job exists");
            if job.status != "running" {
                break job;
            }
            assert!(
                started.elapsed() < std::time::Duration::from_secs(300),
                "the job did not end"
            );
            tokio::time::sleep(std::time::Duration::from_millis(1)).await;
        };
        // Read at once, the moment the job reads done.
        let run_id = job
            .report
            .as_ref()
            .and_then(|r| r.run_id.clone())
            .expect("the scan was saved as a run");
        let liveness = crate::run_store::liveness_of(&crate::run_store::runs_dir().join(&run_id));
        assert_eq!(job.status, "done", "{:?}", job.message);
        assert_ne!(
            liveness,
            crate::run_store::Liveness::Live,
            "the job reads done while its run still holds the run's folder, so Run what remains \
             would be refused as being worked on right now"
        );
    });
}

/// #984: the scan job's model client (`start_audit_job` builds it through
/// `JobStore::watch_turns`) tells the job while a turn streams, so the stages after the finder (a
/// group review, a judge) that write for minutes in one turn never read as a stall. The client's
/// legs call the watcher on each content event (`camerata_llm` `turn_progress_tests`); here, the
/// watcher the job hands out moves that job's activity clock and no other.
#[test]
fn the_scan_jobs_model_client_moves_the_jobs_activity_clock_as_a_turn_streams() {
    let jobs = crate::jobs::JobStore::new();
    let id = jobs.create("scan", None);
    let other = jobs.create("scan", None);
    let llm = jobs.watch_turns(
        &id,
        crate::llm::Llm::for_backend(crate::llm::Backend::Api, Some("sk-test".into())),
    );
    jobs.age_activity_for_test(&id);
    jobs.age_activity_for_test(&other);
    llm.turn_progress()
        .expect("the scan job's client has a watcher")
        .note();
    let idle = jobs.idle_ms(&id, now_ms()).expect("known");
    assert!(
        idle < STALL_WARNING_MS,
        "a content event of the job's turn left the job idle for {idle} ms"
    );
    assert!(
        jobs.idle_ms(&other, now_ms()).expect("known") >= STALL_WARNING_MS,
        "another job was touched"
    );
}

/// GET the job poll for `id` through the app's router: the JSON body.
async fn poll(state: &AppState, id: &str) -> serde_json::Value {
    use tower::ServiceExt;
    let resp = crate::router(state.clone())
        .oneshot(
            axum::http::Request::builder()
                .uri(format!("/api/onboard/audit/job/{id}"))
                .body(axum::body::Body::empty())
                .expect("a request"),
        )
        .await
        .expect("the router answers");
    assert_eq!(resp.status(), axum::http::StatusCode::OK);
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .expect("a body");
    serde_json::from_slice(&bytes).expect("JSON")
}

/// #948: the job poll the live view reads serves a wait the provider asked for while it runs:
/// why, and how long until the retry goes out, counted down on the runtime's clock. Once the wait
/// ends the poll serves none, so the live view goes back to watching for a stall.
#[tokio::test(start_paused = true)]
async fn the_job_poll_serves_a_provider_wait_while_it_runs() {
    let state = AppState::new(Arc::new(camerata_worktracker::InMemoryStoryStore::new()));
    let id = state.jobs.create("scan", None);
    assert!(
        poll(&state, &id).await.get("provider_wait").is_none(),
        "no wait before one starts"
    );

    let wait = state.jobs.provider_wait_started(
        &id,
        tokio::time::Instant::now() + std::time::Duration::from_secs(300),
        crate::jobs::ProviderWaitReason::RateLimit,
    );
    tokio::time::advance(std::time::Duration::from_secs(100)).await;
    let body = poll(&state, &id).await;
    let shown = &body["provider_wait"];
    assert_eq!(shown["reason"], "rate_limit", "{body}");
    assert_eq!(shown["retry_in_ms"], 200_000, "{body}");
    let until = shown["until_ms"].as_u64().expect("an end time") as u128;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    assert!(
        (now + 199_000..=now + 201_000).contains(&until),
        "the retry's time is 200 s ahead of the poll: {body}"
    );

    drop(wait);
    assert!(
        poll(&state, &id).await.get("provider_wait").is_none(),
        "the wait is gone once it ends"
    );
}
