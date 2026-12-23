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
//! and no keychain is read. The developer's provider keys are taken out of the environment. Every
//! Anthropic, OpenRouter and OpenAI URL is the test rig's dead local address
//! (`camerata_server::api_base`, #887 and #914), which refuses each request and keeps what it
//! asked for; every other provider client finds the harness's own proxy ([`Refusals`]), which
//! does the same. The usage meter alone cannot show a
//! call that bypassed the seams, because a refused call never succeeds; `assert_no_model_calls`
//! also checks that neither the dead address nor the proxy saw anything after the stack opened.

use std::collections::{BTreeSet, HashMap};
use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

use axum07::extract::{Request, State};
use axum07::middleware::{self, Next};
use axum07::response::Response;
use camerata_server::ai_audit::agent_finder::run::{
    with_agent_factory_override, AgentFactoryOverride,
};
use camerata_server::ai_audit::agent_finder::{
    AgentRun, ConversationHandle, FollowUp, PieceAgent, PieceLimits, Room,
};
use camerata_server::ai_audit::BatchSeam;
use camerata_server::llm::LlmPort;
use camerata_server::network_wait::with_app_run_model;
use camerata_server::pinned_tools::fixtures::FakeTools;
use camerata_server::usage_ledger::UsageLedger;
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

/// What stands in for the model: the two seams the job reads when it starts, and the replies of
/// the steps that have no seam.
#[derive(Clone)]
struct Judgments {
    model: Arc<dyn LlmPort>,
    finder: AgentFactoryOverride,
    replies: Replies,
}

/// What a step that asks a model once (the chat, a mockup) answers in this test: the body the
/// server sends the app after the model's reply, by the end of the request's path. Empty unless a
/// test fills it with [`AppServer::reply_to`]; the step itself then does not run.
type Replies = Arc<Mutex<HashMap<&'static str, String>>>;

/// One server run: its runtime, and a token its router holds for as long as anything of it lives.
struct Running {
    runtime: tokio::runtime::Runtime,
    alive: Weak<()>,
    /// What this server's usage meter reads.
    meter: Arc<UsageLedger>,
}

/// How long a stopped server's last tasks may take to end.
const STOP_LIMIT: Duration = Duration::from_secs(30);

/// Run every request with the recorded judgments in scope, so an inspection it starts carries
/// them into its own task.
async fn in_scope(
    State((judgments, _alive)): State<(Judgments, Arc<()>)>,
    req: Request,
    next: Next,
) -> Response {
    let recorded = lock(&judgments.replies)
        .iter()
        .find(|(end, _)| req.method() == "POST" && req.uri().path().ends_with(**end))
        .map(|(_, body)| body.clone());
    if let Some(body) = recorded {
        return Response::builder()
            .header("content-type", "application/json")
            .body(body.into())
            .expect("a recorded reply");
    }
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

/// Holds the finder's pieces back while a test looks at the live view of a run that is still
/// working. Open unless a test closes it; a closed gate only delays a piece's first send, so the
/// run itself is unchanged. The live view polls every second and a half, and the recorded run
/// can end inside one poll, so without a hold no poll may ever see it running.
#[derive(Default)]
pub struct FinderGate {
    closed: AtomicBool,
}

// Used by the live scan view lane only; the `clickthrough` binary builds this file too.
#[allow(dead_code)]
impl FinderGate {
    /// Hold every piece before its first send until the returned hold is dropped. Dropping it
    /// opens the gate, so a test that fails while it holds the run (a panicking wait) never
    /// leaves the run stuck behind it.
    #[must_use = "the gate opens again when the hold is dropped"]
    pub fn hold(self: &Arc<Self>) -> GateHold {
        self.closed.store(true, Ordering::SeqCst);
        GateHold(self.clone())
    }

    async fn pass(&self) {
        while self.closed.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// A closed [`FinderGate`]: open again when dropped. (Built by the live scan view lane only.)
#[allow(dead_code)]
pub struct GateHold(Arc<FinderGate>);

impl Drop for GateHold {
    fn drop(&mut self) {
        self.0.closed.store(false, Ordering::SeqCst);
    }
}

/// The inspection screen's own requests, as a test needs them (#1591): the read of the saved
/// decisions, which a test can hold back, and what each Start asked for. (Used by the Start panel
/// lane only; other binaries build this file too.)
#[derive(Clone, Default)]
#[allow(dead_code)]
pub struct ScreenRequests {
    /// Holds every read of a project's saved decisions while a test acts on the screen.
    pub decisions_gate: Arc<FinderGate>,
    starts: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
}

#[allow(dead_code)]
impl ScreenRequests {
    /// The rule ids of every request to `path`, oldest first, each sorted.
    pub fn rules_sent_to(&self, path: &str) -> Vec<Vec<String>> {
        self.starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, body)| {
                let mut ids: Vec<String> = body["rules"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|r| r["id"].as_str().map(str::to_string))
                    .collect();
                ids.sort();
                ids
            })
            .collect()
    }
}

/// Note what a Start asks for, and hold the read of the decisions while its gate is shut.
async fn watch_the_screen(
    State(seen): State<ScreenRequests>,
    request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    if request.method() == axum07::http::Method::GET && path.ends_with("/decisions") {
        seen.decisions_gate.pass().await;
    }
    if !matches!(
        path.as_str(),
        "/api/onboard/plan" | "/api/onboard/audit/start"
    ) {
        return next.run(request).await;
    }
    let (head, body) = request.into_parts();
    let body = axum07::body::to_bytes(body, usize::MAX)
        .await
        .expect("the request's body");
    if let Ok(json) = serde_json::from_slice(&body) {
        seen.starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push((path, json));
    }
    next.run(Request::from_parts(head, body.into())).await
}

/// The finder's transport, behind the gate: each call waits for the gate, then is the
/// rehearsal's own.
struct Gated {
    inner: Arc<dyn PieceAgent>,
    gate: Arc<FinderGate>,
}

#[async_trait::async_trait]
impl PieceAgent for Gated {
    async fn run(
        &self,
        room: &Room,
        brief: &str,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.gate.pass().await;
        self.inner.run(room, brief, limits).await
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.gate.pass().await;
        self.inner.follow_up(room, prior, turn, limits).await
    }

    fn release(&self, conversation: &ConversationHandle) {
        self.inner.release(conversation);
    }

    fn meters_its_own_turns(&self) -> bool {
        self.inner.meters_its_own_turns()
    }

    fn trace_note(&self) -> Option<String> {
        self.inner.trace_note()
    }
}

/// The hosts a model call goes to, as a proxied connection names them.
const MODEL_HOSTS: [&str; 3] = ["api.anthropic.com", "openrouter.ai", "api.openai.com"];

/// The scheduler entry's host for the click-throughs (#794): a temporary home folder, a made-up
/// `camerata` program and a recording stand-in for launchd, so a test that clicks Install or
/// Remove never reaches the real LaunchAgents folder or launchd.
#[derive(Clone)]
pub struct SchedulerRig {
    inner: Arc<RigInner>,
}

struct RigInner {
    dir: tempfile::TempDir,
    calls: Mutex<Vec<String>>,
    loaded: Mutex<bool>,
    fail_bootstrap: Mutex<Option<String>>,
}

impl SchedulerRig {
    fn new() -> Self {
        let dir = tempfile::tempdir().expect("the scheduler rig's folder");
        std::fs::create_dir_all(dir.path().join("home")).expect("the made-up home folder");
        std::fs::write(dir.path().join("camerata"), "made-up program").expect("the program");
        Self {
            inner: Arc::new(RigInner {
                dir,
                calls: Mutex::new(Vec::new()),
                loaded: Mutex::new(false),
                fail_bootstrap: Mutex::new(None),
            }),
        }
    }

    fn host(&self) -> camerata_server::scheduler_entry::SchedulerHost {
        use camerata_server::scheduler_entry::{HostParts, SchedulerHost};
        SchedulerHost::with_parts(HostParts {
            mac: true,
            home: Some(self.inner.dir.path().join("home")),
            program: Some(self.inner.dir.path().join("camerata")),
            launchd: Arc::new(self.clone()),
            probe: Arc::new(self.clone()),
        })
    }

    /// Where the entry file lands in the made-up home folder.
    pub fn entry_path(&self) -> std::path::PathBuf {
        self.inner
            .dir
            .path()
            .join("home/Library/LaunchAgents/com.cantusworks.camerata.scheduler.plist")
    }

    /// Every launchd call so far, oldest first.
    pub fn calls(&self) -> Vec<String> {
        lock(&self.inner.calls).clone()
    }

    /// launchd lets the job go outside Camerata, as `launchctl bootout` or a refusal at login
    /// does (#1002); the entry file stays.
    pub fn let_go_outside_camerata(&self) {
        *lock(&self.inner.loaded) = false;
    }

    /// The next registration is refused with `why`.
    pub fn fail_next_bootstrap(&self, why: &str) {
        *lock(&self.inner.fail_bootstrap) = Some(why.to_string());
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl camerata_server::scheduler_entry::Launchd for SchedulerRig {
    fn is_loaded(&self, label: &str) -> Result<bool, String> {
        lock(&self.inner.calls).push(format!("is_loaded {label}"));
        Ok(*lock(&self.inner.loaded))
    }
    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        lock(&self.inner.calls).push(format!("bootstrap {}", plist.display()));
        if let Some(why) = lock(&self.inner.fail_bootstrap).take() {
            return Err(why);
        }
        *lock(&self.inner.loaded) = true;
        Ok(())
    }
    fn bootout(&self, label: &str) -> Result<(), String> {
        lock(&self.inner.calls).push(format!("bootout {label}"));
        *lock(&self.inner.loaded) = false;
        Ok(())
    }
}

impl camerata_server::scheduler_entry::RunDueProbe for SchedulerRig {
    fn runs_due(&self, _program: &Path) -> Result<(), String> {
        Ok(())
    }
}

/// The router on a free port of 127.0.0.1, on its own runtime, until dropped.
pub struct AppServer {
    pub port: u16,
    /// The scheduler entry's host (#794): what the server wrote and asked launchd.
    pub scheduler: SchedulerRig,
    /// What the finder's scripted wire saw (its turns, the problems it wrote).
    pub finder: Arc<Shared>,
    /// Holds the finder's pieces while a test looks at a run that is still working (the live scan
    /// view lane; the `clickthrough` binary builds this file and never reads it).
    #[allow(dead_code)]
    pub finder_gate: Arc<FinderGate>,
    /// What the inspection screen asks for (the Start panel lane).
    #[allow(dead_code)]
    pub screen: ScreenRequests,
    /// The fake batch API the other passes went through (its accepted items).
    pub batches: Arc<Batches>,
    replies: Replies,
    /// The refusing proxy's count when this server started, and when its stack had opened.
    refused_at_start: usize,
    refused_at_open: AtomicUsize,
    /// The same two counts for the dead API address, which the proxy never sees (#887).
    dead_at_start: usize,
    dead_at_open: AtomicUsize,
    /// The replies the recorded judgments had given when the running server started: its usage
    /// meter starts at zero, after a restart too.
    recorded_at_start: AtomicUsize,
    data_dir: PathBuf,
    judgments: Judgments,
    running: Mutex<Option<Running>>,
    tools: FakeTools,
    /// Every Anthropic call of this process goes to a local address that refuses it at once,
    /// naming it (#887): the seeds save a made-up key and the API backend.
    _dead_api: camerata_server::api_base::DeadApiGuard,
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
        let dead_at_start = camerata_server::api_base::refused_calls().len();

        let spend = Arc::new(Spend::default());
        let finder = Arc::new(Shared {
            spend: spend.clone(),
            hiccups_left: AtomicUsize::new(0),
            hiccups_played: AtomicUsize::new(0),
            hiccup_wait_secs: AtomicU64::new(0),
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
        let finder_gate = Arc::new(FinderGate::default());
        let replies = Replies::default();
        let judgments = Judgments {
            replies: replies.clone(),
            model: Arc::new(BatchSeam::new(batches.clone())),
            finder: {
                let shared = finder.clone();
                let gate = finder_gate.clone();
                Arc::new(move |meter| {
                    Arc::new(Gated {
                        inner: Arc::new(Rehearsal {
                            meter,
                            shared: shared.clone(),
                            kept: Mutex::new(HashMap::new()),
                        }),
                        gate: gate.clone(),
                    }) as Arc<dyn PieceAgent>
                })
            },
        };

        // The scan tools are the rehearsal's fakes, served from memory: the deterministic checks
        // run offline and report a fixed, seeded rate of findings.
        let tools = FakeTools::with_ruff_findings(TOOL_FINDING_EVERY, TOOL_FINDING_SEED);
        let scheduler = SchedulerRig::new();
        let screen = ScreenRequests::default();
        let (port, running) = serve(0, data_dir, &judgments, &tools, &scheduler, &screen);
        Self {
            port,
            scheduler,
            finder,
            finder_gate,
            screen,
            batches,
            replies,
            refused_at_start,
            refused_at_open: AtomicUsize::new(refused_at_start),
            dead_at_start,
            dead_at_open: AtomicUsize::new(dead_at_start),
            recorded_at_start: AtomicUsize::new(0),
            data_dir: data_dir.to_path_buf(),
            judgments,
            running: Mutex::new(Some(running)),
            tools,
            _dead_api: camerata_server::api_base::DeadApiGuard::set(),
            _env: env,
        }
    }
}

/// Serve the stores under `data_dir` on `port` of 127.0.0.1 (0 for any free one), on a runtime of
/// its own, with the seams in scope around every request.
fn serve(
    port: u16,
    data_dir: &Path,
    judgments: &Judgments,
    tools: &FakeTools,
    scheduler: &SchedulerRig,
    screen: &ScreenRequests,
) -> (u16, Running) {
    let state = AppState::from_data_dir(&data_dir.join("camerata"))
        .with_tool_env(tools.env.clone())
        .with_scheduler_host(scheduler.host());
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
    let meter = state.usage_ledger.clone();
    let token = Arc::new(());
    let alive = Arc::downgrade(&token);
    let app = camerata_server::router(state)
        .layer(middleware::from_fn_with_state(
            (judgments.clone(), token),
            in_scope,
        ))
        .layer(middleware::from_fn_with_state(
            screen.clone(),
            watch_the_screen,
        ));

    let listener = TcpListener::bind(("127.0.0.1", port)).expect("the server binds");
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
    (
        port,
        Running {
            runtime,
            alive,
            meter,
        },
    )
}

impl AppServer {
    /// Answer every POST whose path ends with `path_end` with `body`, as the server does once the
    /// model has replied. (Used by the `clickthrough` binary; the other lanes build this file too.)
    #[allow(dead_code)]
    pub fn reply_to(&self, path_end: &'static str, body: &serde_json::Value) {
        lock(&self.replies).insert(path_end, body.to_string());
    }

    /// The fake tools' tooling folder, where the server installs the pinned tools (a temporary
    /// folder, never the real one). The reinstall lane (#1115) changes an install in it.
    #[allow(dead_code)]
    pub fn tooling(&self) -> &Path {
        self.tools.tooling()
    }

    /// Stop the server, wait until nothing of it runs, then start a new one from the same data
    /// folder on the same port (#974). The seams, the zero-token environment, the scheduler rig
    /// and the counts of what model providers were asked for carry over, so
    /// [`Self::provider_connections`] still covers everything since the stack opened. What the
    /// server code keeps in process statics carries over too: the test's process is the server's.
    pub fn restart(&self) {
        self.restart_with(|_| {});
    }

    /// [`Self::restart`], running `between` on the stores' folder (`<data dir>/camerata`) while no
    /// server runs: what it changes on disk is what the new server must read.
    pub fn restart_with(&self, between: impl FnOnce(&Path)) {
        let mut running = lock(&self.running);
        let old = running.take().expect("the server is running");
        let started = Instant::now();
        old.runtime.shutdown_timeout(STOP_LIMIT);
        assert!(
            started.elapsed() < STOP_LIMIT && old.alive.upgrade().is_none(),
            "something of the stopped server still runs after {:?}",
            started.elapsed()
        );
        between(&self.data_dir.join("camerata"));
        self.recorded_at_start
            .store(self.recorded_in_all(), Ordering::SeqCst);
        let (_, new) = serve(
            self.port,
            &self.data_dir,
            &self.judgments,
            &self.tools,
            &self.scheduler,
            &self.screen,
        );
        *running = Some(new);
    }

    /// A token the running server holds: it is gone once nothing of that server is left. (Used by
    /// the restart test only; every whole-app binary builds this file.)
    #[allow(dead_code)]
    pub fn alive(&self) -> Weak<()> {
        lock(&self.running)
            .as_ref()
            .map(|r| r.alive.clone())
            .unwrap_or_default()
    }

    /// The running server's usage meter. (Used by the restart test only.)
    #[allow(dead_code)]
    pub fn meter(&self) -> Arc<UsageLedger> {
        let running = lock(&self.running);
        running
            .as_ref()
            .expect("the server is running")
            .meter
            .clone()
    }

    /// The replies the recorded judgments gave since the running server started. Each is one call
    /// on its usage meter.
    pub fn recorded(&self) -> usize {
        self.recorded_in_all() - self.recorded_at_start.load(Ordering::SeqCst)
    }

    fn recorded_in_all(&self) -> usize {
        self.finder.turns.load(Ordering::SeqCst) + lock(&self.batches.accepted).len()
    }

    /// Note that the stack has opened: what the proxy refuses from now on is the test's, not the
    /// seed's. (Saving a provider key in the seed makes the app read that provider's model list.)
    pub fn opened(&self) {
        self.refused_at_open
            .store(Refusals::shared().count(), Ordering::SeqCst);
        self.dead_at_open.store(
            camerata_server::api_base::refused_calls().len(),
            Ordering::SeqCst,
        );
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
        // Model API calls go to the dead address, around the proxy: its record is read as well. Each
        // entry already names its provider (`Anthropic API POST /v1/messages`, #914).
        let dead = camerata_server::api_base::refused_calls();
        let dead_open = self.dead_at_open.load(Ordering::SeqCst);
        let dead_line = |call: &String| format!("{call} (dead address)");
        let mut after = models(refusals.since(open));
        after.extend(dead.iter().skip(dead_open).map(dead_line));
        let mut during = models(seed);
        during.extend(
            dead.iter()
                .skip(self.dead_at_start)
                .take(dead_open - self.dead_at_start)
                .map(dead_line),
        );
        (after, during)
    }
}

impl Drop for AppServer {
    fn drop(&mut self) {
        // Every task (the server, an inspection still running) is dropped with the runtime.
        if let Some(running) = lock(&self.running).take() {
            running.runtime.shutdown_background();
        }
        // A variable set twice is restored in the reverse order, to the value it had before.
        while let Some(guard) = self._env.pop() {
            drop(guard);
        }
    }
}

/// #887: the whole-app stacks save a made-up Anthropic key and put the project on the API backend
/// (`support::ready_to_inspect`). Their server is this process and holds the test rig's dead API
/// address itself, not only through the offline switch the zero-token environment sets: a call
/// that went around the recorded judgments fails at once, naming the call, and never waits on the
/// refusing proxy's closed connection through the transport's retries.
#[test]
#[serial_test::serial(process_env)]
fn the_whole_app_server_sends_a_made_up_keys_call_to_the_dead_address() {
    // The harness's own lock, as every `Stack` holds: this test sets process variables too.
    let _harness = crate::support::serial();
    let dirs = tempfile::tempdir().expect("a temp folder");
    let (data, state) = (dirs.path().join("seed"), dirs.path().join("state"));
    for dir in [&data, &state] {
        std::fs::create_dir_all(dir).expect("a folder");
    }
    let proxy_at_start = Refusals::shared().count();
    let server = AppServer::start(&data, &state);
    // The server's own guard holds the address even if the offline switch goes.
    let _online = EnvGuard::remove(camerata_server::pinned_tools::OFFLINE_ENV);
    let url = camerata_server::api_base::anthropic_url("/v1/messages");
    assert!(
        url.starts_with("http://127.0.0.1:"),
        "the whole-app server must send Anthropic calls to the dead address, not {url}"
    );
    let llm = camerata_server::llm::Llm::for_backend(
        camerata_server::llm::Backend::Api,
        Some(crate::support::made_up_secret(&["sk", "ant", "test"])),
    );
    let runtime = tokio::runtime::Runtime::new().expect("a runtime");
    let started = std::time::Instant::now();
    let outcome = runtime
        .block_on(async {
            tokio::time::timeout(
                Duration::from_secs(5),
                llm.complete(
                    camerata_server::llm::LlmRequest::new("hello").with_model("claude-sonnet-5-5"),
                ),
            )
            .await
        })
        .expect("the call must fail at once, not wait on a closed connection");
    let err = format!(
        "{:#}",
        outcome.expect_err("no model answers on the dead address")
    );
    assert!(err.contains("POST /v1/messages"), "names the call: {err}");
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "failed after {:?}: {err}",
        started.elapsed()
    );
    assert!(
        Refusals::shared()
            .since(proxy_at_start)
            .iter()
            .all(|line| !line.contains("anthropic.com")),
        "nothing went to the refusing proxy for the Anthropic host"
    );
    drop(_online);
    drop(server);
}

/// #887, round 3: a call to Anthropic after the stack opened goes to the dead address, not the
/// refusing proxy, and the click-throughs' "no model call" proof must still see it.
#[test]
#[serial_test::serial(process_env)]
fn a_call_to_the_dead_address_after_the_stack_opened_is_reported_as_a_model_call() {
    let _harness = crate::support::serial();
    let dirs = tempfile::tempdir().expect("a temp folder");
    let (data, state) = (dirs.path().join("seed"), dirs.path().join("state"));
    for dir in [&data, &state] {
        std::fs::create_dir_all(dir).expect("a folder");
    }
    let server = AppServer::start(&data, &state);
    let call = || {
        let llm = camerata_server::llm::Llm::for_backend(
            camerata_server::llm::Backend::Api,
            Some(crate::support::made_up_secret(&["sk", "ant", "test"])),
        );
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let _ = runtime.block_on(llm.complete(
            camerata_server::llm::LlmRequest::new("hello").with_model("claude-sonnet-5-5"),
        ));
    };
    // A call during the seed is the seed's.
    call();
    server.opened();
    let (after_open, during_seed) = server.provider_connections();
    assert!(
        after_open.is_empty(),
        "nothing after open yet: {after_open:?}"
    );
    assert_eq!(
        during_seed.len(),
        1,
        "the seed's call is counted: {during_seed:?}"
    );
    // A call after the stack opened is the test's.
    call();
    let (after_open, _) = server.provider_connections();
    assert_eq!(
        after_open.len(),
        1,
        "the call after open must be reported: {after_open:?}"
    );
    assert!(
        after_open[0].contains("POST /v1/messages"),
        "{after_open:?}"
    );
    drop(server);
}

/// #914: a made-up OpenRouter key saved after the stack opened starts the model registry's
/// OpenRouter lookup (the key-save refresh). It goes to the dead address, not the real host or the
/// refusing proxy, fails at once and is reported as a model call, so `assert_no_model_calls` sees
/// it exactly as it sees an Anthropic call.
#[test]
#[serial_test::serial(process_env)]
fn a_made_up_openrouter_key_saved_after_the_stack_opened_is_reported_at_once_as_a_model_call() {
    let _harness = crate::support::serial();
    let dirs = tempfile::tempdir().expect("a temp folder");
    let (data, state) = (dirs.path().join("seed"), dirs.path().join("state"));
    for dir in [&data, &state] {
        std::fs::create_dir_all(dir).expect("a folder");
    }
    let proxy_at_start = Refusals::shared().count();
    let server = AppServer::start(&data, &state);
    server.opened();
    let (status, body) = crate::support::post_json(
        &format!(
            "http://127.0.0.1:{}/api/credentials/openrouter_api_key",
            server.port
        ),
        &serde_json::json!({ "value": crate::support::made_up_secret(&["sk", "or", "v1"]) }),
    );
    assert_eq!(status, 200, "{body}");
    // The refresh runs on a task of its own: its refusal is recorded as soon as it is made.
    let started = std::time::Instant::now();
    let after_open = loop {
        let (after_open, _) = server.provider_connections();
        if !after_open.is_empty() || started.elapsed() > Duration::from_secs(2) {
            break after_open;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert_eq!(
        after_open,
        vec!["OpenRouter API GET /api/v1/models (dead address)".to_string()],
        "the OpenRouter lookup must reach the dead address at once and be reported"
    );
    assert!(
        Refusals::shared()
            .since(proxy_at_start)
            .iter()
            .all(|line| !line.contains("openrouter.ai")),
        "nothing went to the refusing proxy for the OpenRouter host"
    );
    drop(server);
}
