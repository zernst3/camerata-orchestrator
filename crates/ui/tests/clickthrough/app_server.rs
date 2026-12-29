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
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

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

/// What the next [`AppServer::start`] is given besides the zero-token defaults (#1186): where a
/// repository's network git steps go (a remote the test serves) and the home folder the server
/// resolves `~` against. A story sets it from `Stack::open_app_with`'s `prepare`, which runs under
/// the stack's serial lock right before the server starts, so no other test can take it.
#[derive(Default)]
pub struct NextServer {
    pub git_remotes: Option<camerata_server::client_source::remote::GitRemotes>,
    pub home: Option<std::path::PathBuf>,
}

static NEXT_SERVER: Mutex<Option<NextServer>> = Mutex::new(None);

/// Give the next server `next`. It is used once.
pub fn give_next_server(next: NextServer) {
    *NEXT_SERVER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(next);
}

/// The environment variable a lane sets to run the server as it ships, with every part that is
/// switched off by default off. Without it every part is on.
pub const PARTS_AS_SHIPPED_ENV: &str = "CAMERATA_CLICKTHROUGH_PARTS_AS_SHIPPED";

/// What stands in for the model: the two seams the job reads when it starts, and the replies of
/// the steps that have no seam.
#[derive(Clone)]
struct Judgments {
    model: Arc<dyn LlmPort>,
    finder: AgentFactoryOverride,
    replies: Replies,
    scan_faults: ScanFaults,
}

/// Failures forced on Propose rules (#1187). Propose rules reads the repositories and makes no
/// model call, so there is no model driver to fail: the fault is the server's own answer, which
/// the desktop must turn into a reason and a Retry. Each queued answer replaces the real one for
/// one `POST /api/onboard/scan`, in order; once the queue is empty the real server answers again.
#[derive(Clone, Default)]
pub struct ScanFaults {
    queue: Arc<Mutex<std::collections::VecDeque<(u16, String)>>>,
}

// Used by the Propose rules lane only; the `clickthrough` binary builds this file too.
#[allow(dead_code)]
impl ScanFaults {
    /// The next Propose rules request is answered with `status` and `body` instead.
    pub fn fail_next(&self, status: u16, body: &str) {
        lock(&self.queue).push_back((status, body.to_string()));
    }

    /// How many forced answers have not been used yet.
    pub fn pending(&self) -> usize {
        lock(&self.queue).len()
    }

    fn take(&self) -> Option<(u16, String)> {
        lock(&self.queue).pop_front()
    }
}

/// A change made to a finished inspection's report on its way to the app, for a result the
/// recorded run does not give ([`AppServer::change_reports`]).
type ReportChange = Arc<Mutex<Option<fn(&mut serde_json::Value)>>>;

/// Hand the app the job's answer with the test's change made to its report.
async fn with_changed_reports(
    State(change): State<ReportChange>,
    req: Request,
    next: Next,
) -> Response {
    let is_job = req.method() == axum07::http::Method::GET
        && req.uri().path().starts_with("/api/onboard/audit/job/");
    let change = *lock(&change);
    let response = next.run(req).await;
    let Some(change) = change.filter(|_| is_job) else {
        return response;
    };
    let body = axum07::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("the job's answer");
    let mut answer: serde_json::Value = serde_json::from_slice(&body).expect("the job is JSON");
    if answer["job"]["report"].is_object() {
        change(&mut answer["job"]["report"]);
    }
    axum07::response::IntoResponse::into_response(axum07::Json(answer))
}

/// What a step that asks a model once (the chat, a mockup) answers in this test: the body the
/// server sends the app after the model's reply, by the end of the request's path. Empty unless a
/// test fills it with [`AppServer::reply_to`]; the step itself then does not run.
type Replies = Arc<Mutex<HashMap<&'static str, String>>>;

/// Run every request with the recorded judgments in scope, so an inspection it starts carries
/// them into its own task.
async fn in_scope(State(judgments): State<Judgments>, req: Request, next: Next) -> Response {
    if req.method() == axum07::http::Method::POST && req.uri().path() == "/api/onboard/scan" {
        if let Some((status, body)) = judgments.scan_faults.take() {
            let status = axum07::http::StatusCode::from_u16(status).expect("a real HTTP status");
            return axum07::response::IntoResponse::into_response((
                status,
                [(axum07::http::header::CONTENT_TYPE, "application/json")],
                body,
            ));
        }
    }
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
                        let n = read_some(&mut stream, &mut head);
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

/// The first bytes `stream` has, or none within its time limit. A read cut short by a signal of the
/// program is asked again (see `common/chrome_process.rs` for when that happens).
pub(crate) fn read_some(stream: &mut std::net::TcpStream, into: &mut [u8]) -> usize {
    loop {
        match stream.read(into) {
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            read => return read.unwrap_or(0),
        }
    }
}

/// Holds the finder's pieces back while a test looks at the live view of a run that is still
/// working. Open unless a test closes it; a closed gate only delays a piece's first send, so the
/// run itself is unchanged. The live view polls every second and a half, and the recorded run
/// can end inside one poll, so without a hold no poll may ever see it running.
///
/// It can also let a number of pieces start and hold the rest ([`Self::hold_after`], #1188): a
/// run cut short with some of its pieces done and stored.
pub struct FinderGate {
    closed: AtomicBool,
    /// How many more pieces may send their first request: `usize::MAX` for no limit.
    first_sends_left: AtomicUsize,
    /// How many of the next pieces fail instead of being reviewed ([`Self::fail_next`]).
    failures_left: AtomicUsize,
    /// How many of the next pieces are read and answer nothing usable ([`Self::unusable_next`]).
    unusable_left: AtomicUsize,
    /// The files of those pieces, so their follow-up turns answer nothing usable either.
    unusable: Mutex<Vec<Vec<String>>>,
    /// The number of the latest hold. A hold that is no longer the latest (a second one was taken
    /// before it was dropped) does not touch the gate when it is dropped.
    latest_hold: AtomicUsize,
}

impl Default for FinderGate {
    fn default() -> Self {
        Self {
            closed: AtomicBool::new(false),
            first_sends_left: AtomicUsize::new(usize::MAX),
            failures_left: AtomicUsize::new(0),
            unusable_left: AtomicUsize::new(0),
            unusable: Mutex::new(Vec::new()),
            latest_hold: AtomicUsize::new(0),
        }
    }
}

// Used by the live scan view lane and the crash lane only; the `clickthrough` binary builds this
// file too.
#[allow(dead_code)]
impl FinderGate {
    /// Hold every piece before its first send until the returned hold is dropped. Dropping it
    /// opens the gate, so a test that fails while it holds the run (a panicking wait) never
    /// leaves the run stuck behind it.
    #[must_use = "the gate opens again when the hold is dropped"]
    pub fn hold(self: &Arc<Self>) -> GateHold {
        let number = self.latest_hold.fetch_add(1, Ordering::SeqCst) + 1;
        self.closed.store(true, Ordering::SeqCst);
        GateHold(self.clone(), number)
    }

    /// Let `n` more pieces send their first request and hold every piece after them, until the
    /// returned hold is dropped. A piece that has started runs to its end (its follow-up turns
    /// are not held), so `n` pieces finish and are stored while the rest wait for their turn.
    #[must_use = "the gate opens again when the hold is dropped"]
    pub fn hold_after(self: &Arc<Self>, n: usize) -> GateHold {
        let number = self.latest_hold.fetch_add(1, Ordering::SeqCst) + 1;
        self.first_sends_left.store(n, Ordering::SeqCst);
        GateHold(self.clone(), number)
    }

    /// The next `n` pieces fail before anything is sent, as a part whose call the provider refused
    /// does: the run ends with those parts missing.
    pub fn fail_next(&self, n: usize) {
        self.failures_left.store(n, Ordering::SeqCst);
    }

    /// Whether this piece is one that fails.
    fn takes_a_failure(&self) -> bool {
        self.failures_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    /// The next `n` pieces read their files and write no problems file, not even when asked once
    /// more: the review ran, and nothing usable came out of it.
    pub fn unusable_next(&self, n: usize) {
        self.unusable_left.store(n, Ordering::SeqCst);
    }

    /// Note this piece as one that answers nothing usable, when it is.
    fn takes_an_unusable_answer(&self, room: &Room) {
        let taken = self
            .unusable_left
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1));
        if taken.is_ok() {
            lock(&self.unusable).push(room.piece_files().to_vec());
        }
    }

    /// What the piece in `room` answered, without its problems files when it is one of those.
    fn answered(&self, room: &Room, mut run: AgentRun) -> AgentRun {
        if lock(&self.unusable)
            .iter()
            .any(|files| files == room.piece_files())
        {
            run.outputs.retain(|path, _| !path.contains("/problems-"));
        }
        run
    }

    /// A piece's first send: waits while the gate is closed or its allowance is spent.
    async fn pass_first(&self) {
        loop {
            if !self.closed.load(Ordering::SeqCst) {
                let left = self.first_sends_left.load(Ordering::SeqCst);
                if left == usize::MAX {
                    return;
                }
                if left > 0
                    && self
                        .first_sends_left
                        .compare_exchange(left, left - 1, Ordering::SeqCst, Ordering::SeqCst)
                        .is_ok()
                {
                    return;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    /// A follow-up turn of a piece that has started: waits only while the gate is closed.
    async fn pass(&self) {
        while self.closed.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// A closed [`FinderGate`]: open again when dropped. (Built by the live scan view lane and the
/// crash lane only.)
#[allow(dead_code)]
pub struct GateHold(Arc<FinderGate>, usize);

impl Drop for GateHold {
    fn drop(&mut self) {
        // A hold that a newer one has taken over lets the newer one stand: dropping it after the
        // newer allowance was stored must not open the gate.
        if self.0.latest_hold.load(Ordering::SeqCst) != self.1 {
            return;
        }
        self.0.closed.store(false, Ordering::SeqCst);
        self.0.first_sends_left.store(usize::MAX, Ordering::SeqCst);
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
    /// Holds every pre-flight, as one that takes minutes, while a test acts on the screen.
    pub plan_gate: Arc<FinderGate>,
    starts: Arc<Mutex<Vec<(String, serde_json::Value)>>>,
    /// How many pre-flights were answered.
    plans_answered: Arc<AtomicUsize>,
    forbidden: Arc<Mutex<Vec<String>>>,
}

#[allow(dead_code)]
impl ScreenRequests {
    /// Every request the server answered with 403, as `METHOD path`, oldest first.
    pub fn forbidden(&self) -> Vec<String> {
        self.forbidden
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The spend limit of every request to `path`, oldest first: `None` for no limit.
    pub fn limits_sent_to(&self, path: &str) -> Vec<Option<f64>> {
        self.starts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|(p, _)| p == path)
            .map(|(_, body)| body["max_cost_usd"].as_f64())
            .collect()
    }

    /// How many pre-flights the server has answered.
    pub fn plans_answered(&self) -> usize {
        self.plans_answered.load(Ordering::SeqCst)
    }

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

/// Note every request the server answers with 403.
async fn note_refusals(
    State(seen): State<ScreenRequests>,
    request: Request,
    next: Next,
) -> Response {
    let line = format!("{} {}", request.method(), request.uri().path());
    let response = next.run(request).await;
    if response.status() == axum07::http::StatusCode::FORBIDDEN {
        seen.forbidden
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(line);
    }
    response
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
            .push((path.clone(), json));
    }
    if path == "/api/onboard/plan" {
        seen.plan_gate.pass().await;
    }
    let answer = next.run(Request::from_parts(head, body.into())).await;
    if path == "/api/onboard/plan" {
        seen.plans_answered.fetch_add(1, Ordering::SeqCst);
    }
    answer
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
        self.gate.pass_first().await;
        if self.gate.takes_a_failure() {
            anyhow::bail!("the recorded failure of a part");
        }
        self.gate.takes_an_unusable_answer(room);
        let run = self.inner.run(room, brief, limits).await?;
        Ok(self.gate.answered(room, run))
    }

    async fn follow_up(
        &self,
        room: &Room,
        prior: &AgentRun,
        turn: &FollowUp,
        limits: &PieceLimits,
    ) -> anyhow::Result<AgentRun> {
        self.gate.pass().await;
        let run = self.inner.follow_up(room, prior, turn, limits).await?;
        Ok(self.gate.answered(room, run))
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
    /// The change made to a finished report ([`Self::change_reports`]).
    report_change: ReportChange,
    /// Failures forced on Propose rules (#1187).
    #[allow(dead_code)]
    pub scan_faults: ScanFaults,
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
    runtime: Option<tokio::runtime::Runtime>,
    _tools: FakeTools,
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
        Self::start_on(data_dir, state_dir, crate::support::own_port())
    }

    /// [`Self::start`] on `port`: the app started again over the same folders,
    /// where the page and its proxy still look for it (#1189, quit and reopen).
    pub fn start_on(data_dir: &Path, state_dir: &Path, port: u16) -> Self {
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
        for var in [
            "HTTPS_PROXY",
            "https_proxy",
            "HTTP_PROXY",
            "http_proxy",
            "ALL_PROXY",
            "all_proxy",
        ] {
            env.push(EnvGuard::set(var, &proxy));
        }
        for key in ["ANTHROPIC_API_KEY", "OPENROUTER_API_KEY", "OPENAI_API_KEY"] {
            env.push(EnvGuard::remove(key));
        }
        let next = NEXT_SERVER
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
            .unwrap_or_default();
        if let Some(home) = &next.home {
            env.push(EnvGuard::set("HOME", home));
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
        let scan_faults = ScanFaults::default();
        let judgments = Judgments {
            replies: replies.clone(),
            scan_faults: scan_faults.clone(),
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
        let state = AppState::from_data_dir(&data_dir.join("camerata"))
            .with_tool_env(tools.env.clone())
            .with_scheduler_host(scheduler.host());
        let state = match next.git_remotes {
            Some(remotes) => state.with_git_remotes(remotes),
            None => state,
        };
        // The click-throughs and screenshots cover the whole app, the parts that are off by default
        // included. The version 1 lane alone runs the app as it ships.
        let state = match std::env::var_os(PARTS_AS_SHIPPED_ENV) {
            Some(_) => state,
            None => state.with_all_features(),
        };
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
        let screen = ScreenRequests::default();
        let report_change = ReportChange::default();
        let app = camerata_server::router(state)
            .layer(middleware::from_fn_with_state(judgments, in_scope))
            .layer(middleware::from_fn_with_state(
                report_change.clone(),
                with_changed_reports,
            ))
            .layer(middleware::from_fn_with_state(
                screen.clone(),
                watch_the_screen,
            ))
            .layer(middleware::from_fn_with_state(
                screen.clone(),
                note_refusals,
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
        Self {
            port,
            scheduler,
            finder,
            scan_faults,
            report_change,
            finder_gate,
            screen,
            batches,
            replies,
            refused_at_start,
            refused_at_open: AtomicUsize::new(refused_at_start),
            dead_at_start,
            dead_at_open: AtomicUsize::new(dead_at_start),
            runtime: Some(runtime),
            _tools: tools,
            _dead_api: camerata_server::api_base::DeadApiGuard::set(),
            _env: env,
        }
    }
}

impl AppServer {
    /// Answer every POST whose path ends with `path_end` with `body`, as the server does once the
    /// model has replied. (Used by the `clickthrough` binary; the other lanes build this file too.)
    #[allow(dead_code)]
    pub fn reply_to(&self, path_end: &'static str, body: &serde_json::Value) {
        lock(&self.replies).insert(path_end, body.to_string());
    }

    /// Every report of an inspection that ends from now on reaches the app with `change` made to
    /// it. (Used by the `clickthrough` binary; the other lanes build this file too.)
    #[allow(dead_code)]
    pub fn change_reports(&self, change: fn(&mut serde_json::Value)) {
        *lock(&self.report_change) = Some(change);
    }

    /// The fake tools' tooling folder, where the server installs the pinned tools (a temporary
    /// folder, never the real one). The reinstall lane (#1115) changes an install in it.
    #[allow(dead_code)]
    pub fn tooling(&self) -> &Path {
        self._tools.tooling()
    }

    /// Where the pinned tools are downloaded from. The reinstall lane holds the download that comes
    /// after eslint's install, so the scan tools can't start before it changed that install.
    #[allow(dead_code)]
    pub fn downloads(&self) -> &camerata_server::pinned_tools::fixtures::FakeSource {
        &self._tools.source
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

// Used by the crash lane's server process (`app_process.rs`); the other lanes never read these.
#[allow(dead_code)]
impl AppServer {
    /// Run `task` on the server's own runtime, so it lives and dies with the server.
    pub fn spawn(&self, task: impl std::future::Future<Output = ()> + Send + 'static) {
        if let Some(runtime) = &self.runtime {
            runtime.spawn(task);
        }
    }

    /// How many finder pieces (not the joints pass) have been sent to the finder's wire so far.
    pub fn piece_runs(&self) -> usize {
        self.finder.piece_runs.load(Ordering::SeqCst)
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

/// A second `hold_after` taken before the first hold is dropped: the first hold's drop must not
/// open the gate (it used to reset the new allowance to no limit).
#[test]
fn a_second_hold_taken_before_the_first_is_dropped_keeps_the_gate_held() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .expect("a runtime");
    let gate = Arc::new(FinderGate::default());
    let first = gate.hold_after(0);
    // The new hold is stored first and the old one dropped after, as the control server does.
    let second = gate.hold_after(1);
    drop(first);
    let waited = |gate: &Arc<FinderGate>| {
        runtime.block_on(async {
            tokio::time::timeout(Duration::from_millis(300), gate.pass_first())
                .await
                .is_ok()
        })
    };
    assert!(waited(&gate), "the one piece the second hold allows passes");
    assert!(
        !waited(&gate),
        "the next piece is held: dropping the first hold did not open the gate"
    );
    drop(second);
    assert!(
        waited(&gate),
        "the gate opens when the latest hold is dropped"
    );
}
