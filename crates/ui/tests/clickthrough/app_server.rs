//! The server of the whole-app click-throughs (#757): the real router, in the test's own process,
//! with every model pass of an inspection the app starts answered by the zero-token rehearsal's
//! recorded judgments (#568).
//!
//! The review-lane tests start `camerata-server` as a process. A whole flow needs more: when the
//! test clicks **Start inspection**, the job the server starts must run with no model call. The
//! seams for that are test support (`with_app_run_model`, `with_agent_factory_override`): they
//! exist only in a build with the `test-support` feature, never in the server binary, and they are
//! task-locals the job reads in the request's own task. So this server is the router built from
//! the same `AppState` constructor the server's end-to-end tests use, served on a free port, with
//! a middleware that puts both seams in scope around every request:
//!
//! - the finder's turns go to the REAL API transport over the rehearsal's scripted wire
//!   (`rehearsal::Rehearsal`), whose replies are worked out from the room the run built;
//! - every other pass (the clone judge, the fixes, the group review, calibration) is answered by
//!   the rehearsal's scripted model, behind its fake Message Batches API.
//!
//! The rehearsal kit is the command line's (`crates/cli/tests/rehearsal`), shared, not copied.
//! Here it plays no fault: no 429 burst, no slow batch, no credit error. Nothing reaches a network
//! (every provider client finds a closed proxy) and no keychain is read; the scripted replies never
//! reach the app's usage meter, so `assert_no_model_calls` still means "no model was called".

use std::collections::{BTreeSet, HashMap};
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use axum07::extract::{Request, State};
use axum07::middleware::{self, Next};
use axum07::response::Response;
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::PieceAgent;
use camerata_server::ai_audit::BatchSeam;
use camerata_server::llm::LlmPort;
use camerata_server::network_wait::with_app_run_model;
use camerata_server::pinned_tools::fixtures::FakeTools;
use camerata_server::AppState;
use camerata_test_env::EnvGuard;

use crate::rehearsal::{
    zero_token_env, Batches, Rehearsal, Scale, Shared, Spend, APP_SMALL, TOOL_FINDING_EVERY,
    TOOL_FINDING_SEED,
};

/// The rehearsal's small size with none of its faults: every submit is accepted, every batch ends
/// at its first poll and the finder's first send is answered.
const NO_FAULTS: Scale = Scale {
    name: "click-through",
    slow_polls: 0,
    burst: 0,
    finder_hiccups: 0,
    ..APP_SMALL
};

/// What stands in for the model: the two seams the job reads when it starts.
#[derive(Clone)]
struct Judgments {
    model: Arc<dyn LlmPort>,
    finder: AgentFactoryOverride,
}

/// Run every request with the recorded judgments in scope, so an inspection it starts carries
/// them into its own task.
async fn in_scope(State(judgments): State<Judgments>, req: Request, next: Next) -> Response {
    with_agent_factory_override(
        judgments.finder,
        with_app_run_model(judgments.model, next.run(req)),
    )
    .await
}

/// The router on a free port of 127.0.0.1, on its own runtime, until dropped.
pub struct AppServer {
    pub port: u16,
    /// What the finder's scripted wire saw (its turns, the problems it wrote).
    pub finder: Arc<Shared>,
    /// The fake batch API the other passes went through (its accepted items).
    pub batches: Arc<Batches>,
    runtime: Option<tokio::runtime::Runtime>,
    _tools: FakeTools,
    /// The zero-token environment, restored when the server goes.
    _env: Vec<EnvGuard>,
}

impl AppServer {
    /// Serve the stores under `data_dir` (`<data dir>/camerata`, where `camerata seed-review`
    /// wrote them), keeping runs under `state_dir`.
    pub fn start(data_dir: &Path, state_dir: &Path) -> Self {
        // The process's environment is the server's: the zero-token one (state folder, no
        // keychain, offline, a closed proxy for every provider), the data folder the app's build
        // guard compares, and loopback kept off the proxy (the liveview build and the test's own
        // reads go straight to 127.0.0.1).
        let mut env = zero_token_env(state_dir);
        env.push(EnvGuard::set("CAMERATA_DATA_DIR", data_dir));
        env.push(EnvGuard::set("NO_PROXY", "127.0.0.1,localhost"));
        env.push(EnvGuard::set("no_proxy", "127.0.0.1,localhost"));

        let spend = Arc::new(Spend::default());
        let finder = Arc::new(Shared {
            spend: spend.clone(),
            hiccups_left: AtomicUsize::new(0),
            hiccups_played: AtomicUsize::new(0),
            pauses: AtomicUsize::new(0),
            turns: AtomicUsize::new(0),
            largest_body: AtomicUsize::new(0),
            sentinel_seen: AtomicBool::new(false),
            credit_after: AtomicUsize::new(usize::MAX),
            credit_errors: AtomicUsize::new(0),
            problems: Mutex::new(BTreeSet::new()),
            piece_runs: AtomicUsize::new(0),
            joints_runs: AtomicUsize::new(0),
        });
        let batches = Arc::new(Batches::new(spend, &NO_FAULTS));
        batches.credit_armed.store(false, Ordering::SeqCst);
        let judgments = Judgments {
            model: Arc::new(BatchSeam::new(batches.clone())),
            finder: {
                let shared = finder.clone();
                Arc::new(move |meter| {
                    Arc::new(Rehearsal {
                        meter,
                        shared: shared.clone(),
                        kept: Mutex::new(HashMap::new()),
                    }) as Arc<dyn PieceAgent>
                })
            },
        };

        // The scan tools are the rehearsal's fakes, served from memory: the deterministic checks
        // run offline and report a fixed, seeded rate of findings.
        let tools = FakeTools::with_ruff_findings(TOOL_FINDING_EVERY, TOOL_FINDING_SEED);
        let state =
            AppState::from_data_dir(&data_dir.join("camerata")).with_tool_env(tools.env.clone());
        let app = camerata_server::router(state)
            .layer(middleware::from_fn_with_state(judgments, in_scope));

        let listener = TcpListener::bind("127.0.0.1:0").expect("the server binds");
        let port = listener.local_addr().expect("an address").port();
        listener
            .set_nonblocking(true)
            .expect("a non-blocking listener");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("click-through-server")
            .enable_all()
            .build()
            .expect("the server's runtime");
        {
            let _entered = runtime.enter();
            let listener = tokio::net::TcpListener::from_std(listener).expect("a tokio listener");
            runtime.spawn(async move {
                let _ = axum07::serve(listener, app).await;
            });
        }
        Self {
            port,
            finder,
            batches,
            runtime: Some(runtime),
            _tools: tools,
            _env: env,
        }
    }
}

impl Drop for AppServer {
    fn drop(&mut self) {
        // Every task (the server, an inspection still running) is dropped with the runtime.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}
