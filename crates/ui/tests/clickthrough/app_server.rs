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
//! and no keychain is read. The developer's provider keys are taken out of the environment, and
//! every provider client finds the harness's own proxy ([`Refusals`]), which refuses each
//! connection and keeps what it asked for. The usage meter alone cannot show a call that bypassed
//! the seams, because a refused call never succeeds; `assert_no_model_calls` also checks that the
//! proxy saw nothing.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::net::TcpListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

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

/// The environment variable a lane sets to give the server a Claude Code session folder (#889).
pub const CLAUDE_DIR_ENV: &str = "CAMERATA_CLICKTHROUGH_CLAUDE_DIR";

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

/// The proxy every provider client of an in-process server is pointed at. It refuses each
/// connection and keeps its first line (`CONNECT api.anthropic.com:443 HTTP/1.1`), so a model call
/// that bypassed the seams is seen, not just refused.
///
/// One for the whole test process: a client the server keeps in a static reads the proxy from the
/// environment once, so every in-process server of the process must name the same port.
pub struct Refusals {
    pub port: u16,
    seen: Mutex<Vec<String>>,
}

impl Refusals {
    /// The process's one proxy, started on first use.
    pub fn shared() -> &'static Refusals {
        static SHARED: OnceLock<&'static Refusals> = OnceLock::new();
        SHARED.get_or_init(|| {
            let listener = TcpListener::bind("127.0.0.1:0").expect("the refusing proxy binds");
            let refusals: &'static Refusals = Box::leak(Box::new(Refusals {
                port: listener.local_addr().expect("an address").port(),
                seen: Mutex::new(Vec::new()),
            }));
            std::thread::Builder::new()
                .name("refusing-proxy".into())
                .spawn(move || {
                    for stream in listener.incoming() {
                        let Ok(mut stream) = stream else { continue };
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                        let mut head = [0u8; 512];
                        let n = stream.read(&mut head).unwrap_or(0);
                        let first = String::from_utf8_lossy(&head[..n])
                            .lines()
                            .next()
                            .unwrap_or("(nothing sent)")
                            .to_string();
                        refusals.lock().push(first);
                        // Dropped unanswered: the client sees the connection closed.
                    }
                })
                .expect("the refusing proxy's thread starts");
            refusals
        })
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// How many connections it has refused so far.
    pub fn count(&self) -> usize {
        self.lock().len()
    }

    /// The first line of every connection refused from `from` on.
    pub fn since(&self, from: usize) -> Vec<String> {
        self.lock().iter().skip(from).cloned().collect()
    }
}

/// The hosts a model call goes to, as a proxied connection names them.
const MODEL_HOSTS: [&str; 3] = ["api.anthropic.com", "openrouter.ai", "api.openai.com"];

/// The router on a free port of 127.0.0.1, on its own runtime, until dropped.
pub struct AppServer {
    pub port: u16,
    /// What the finder's scripted wire saw (its turns, the problems it wrote).
    pub finder: Arc<Shared>,
    /// The fake batch API the other passes went through (its accepted items).
    pub batches: Arc<Batches>,
    /// The refusing proxy's count when this server started, and when its stack had opened.
    refused_at_start: usize,
    refused_at_open: AtomicUsize,
    runtime: Option<tokio::runtime::Runtime>,
    _tools: FakeTools,
    /// The zero-token environment, restored (last set, first restored) when the server goes.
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
        // The proxy is the harness's own, which keeps what a provider client asked for, and no
        // provider key of the developer's is in reach (`start_server_process` does the same for
        // the server as a process).
        let refusals = Refusals::shared();
        let proxy = format!("http://127.0.0.1:{}", refusals.port);
        for var in ["HTTPS_PROXY", "HTTP_PROXY", "ALL_PROXY"] {
            env.push(EnvGuard::set(var, &proxy));
        }
        for key in ["ANTHROPIC_API_KEY", "OPENROUTER_API_KEY", "OPENAI_API_KEY"] {
            env.push(EnvGuard::remove(key));
        }
        let refused_at_start = refusals.count();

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
        // A lane that clicks "Delete source" gives the server a Claude Code session folder of its
        // own (#889), beside the state folder the run lives in. No other lane sets it, so their
        // server keeps no storage roots, as before.
        let state = match std::env::var_os(CLAUDE_DIR_ENV) {
            Some(claude) => {
                state.with_storage_roots(camerata_server::client_source::storage::StorageRoots {
                    cli_state_dir: Some(camerata_server::scan_cache::state_dir::dir()),
                    claude_projects_dir: Some(claude.into()),
                    ..Default::default()
                })
            }
            None => state,
        };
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
            refused_at_start,
            refused_at_open: AtomicUsize::new(refused_at_start),
            runtime: Some(runtime),
            _tools: tools,
            _env: env,
        }
    }
}

impl AppServer {
    /// Note that the stack has opened: what the proxy refuses from now on is the test's, not the
    /// seed's. (Saving a provider key in the seed makes the app read that provider's model list.)
    pub fn opened(&self) {
        self.refused_at_open
            .store(Refusals::shared().count(), Ordering::SeqCst);
    }

    /// What model providers were asked for after the stack opened, and before it, during the
    /// seed. Other hosts the app reaches (GitHub) are refused too, but they are not model calls.
    pub fn provider_connections(&self) -> (Vec<String>, Vec<String>) {
        let refusals = Refusals::shared();
        let open = self.refused_at_open.load(Ordering::SeqCst);
        let mut seed = refusals.since(self.refused_at_start);
        seed.truncate(open - self.refused_at_start);
        let models = |lines: Vec<String>| -> Vec<String> {
            lines
                .into_iter()
                .filter(|line| MODEL_HOSTS.iter().any(|host| line.contains(host)))
                .collect()
        };
        (models(refusals.since(open)), models(seed))
    }
}

impl Drop for AppServer {
    fn drop(&mut self) {
        // Every task (the server, an inspection still running) is dropped with the runtime.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
        // A variable set twice is restored in the reverse order, to the value it had before.
        while let Some(guard) = self._env.pop() {
            drop(guard);
        }
    }
}
