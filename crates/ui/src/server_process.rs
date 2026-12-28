//! Launch (or reuse) the `camerata-server` BFF as a SUBPROCESS (Phase G, GAP-1 severance).
//!
//! Before this module existed, `main.rs` called `camerata_server::serve(BFF_ADDR)` on a
//! background Tokio runtime — the UI crate compile-depended on the entire server. This
//! module replaces that with a spawned `camerata-server` binary plus an HTTP health poll,
//! so the UI's only relationship to the backend is the wire contract.
//!
//! The launch sequence (see [`ensure_server_running`]):
//!   1. Probe `GET {base}/api/health`. If something is already serving a HEALTHY camerata
//!      BFF on the port (a standalone `cargo run -p camerata-server`, or a server left by
//!      another cockpit instance), REUSE it — do not spawn a duplicate.
//!   2. Otherwise resolve the server binary ([`resolve_server_bin`]) and spawn it with the
//!      bind address in `CAMERATA_SERVER_ADDR` (the env the server's `main.rs` reads).
//!   3. Poll health until ready (bounded) and try again when the child dies, three times.
//!
//! WHAT ELSE IS ON THE ADDRESS ([`make_room`]): another program there is never stopped; the screen
//! names it. A Camerata server that does not answer is waited for as long as it works, since it may
//! be in the middle of an inspection. Only one that was silent and idle for a whole minute is
//! stopped, SIGTERM first (`port_holder`). One data folder has one server
//! (`camerata_api_types::server_lock`), so of two copies of the app that start together the second
//! uses the first one's. The residual risk of reuse (a healthy server built from
//! older code) is closed by `build_guard`: the app compares the build
//! the server reports on `/api/health` with its own and shows a mismatch screen instead of the
//! cockpit.
//!
//! LIFECYCLE: [`ServerGuard`] terminates the spawned child on Drop (SIGTERM first so the
//! server's own shutdown hook can reap in-flight `claude` subprocesses, then SIGKILL).
//! Drop alone is NOT enough: the Dioxus/tao event loop exits the process via
//! `std::process::exit`, which skips Rust destructors. So each spawn also starts a tiny
//! Unix WATCHDOG (`sh` loop, see [`spawn_watchdog`]) that SIGTERMs the server the moment
//! the cockpit process disappears — covering `process::exit` and even a SIGKILL of the
//! cockpit. The workspace forbids `unsafe`, so signals go through `/bin/kill`, not libc.
//! On non-Unix there is no watchdog (Drop-only); a leaked healthy server is then found
//! and REUSED by the next launch, so the failure mode is a stray process, not a broken app.
//! While the app is open `server_watch` starts a server that is gone again.
//! The guard owns the child from the moment it spawns (a start given up on mid health wait
//! still terminates it) and reaps the watchdog once the server is gone (#82).

use std::io::ErrorKind;
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::port_holder::{self, Listener};
use crate::server_line::Line;

/// The server binary's file name on this platform.
#[cfg(windows)]
pub const SERVER_BIN_NAME: &str = "camerata-server.exe";
#[cfg(not(windows))]
pub const SERVER_BIN_NAME: &str = "camerata-server";

// ── binary resolution ───────────────────────────────────────────────────────

/// The ordered candidate list for locating the `camerata-server` binary. PURE — takes its
/// inputs explicitly so tests can exercise the ordering without touching the process env:
///
///   1. `env_override` — the `CAMERATA_SERVER_BIN` value, if set. Always first; an explicit
///      override is trusted verbatim (a bad path fails loudly at spawn, not silently).
///   2. Sibling of the running executable (packaged layout: the app bundle ships
///      `camerata-server` next to `camerata-ui`).
///   3. Dev fallback: `<workspace>/target/debug/camerata-server`, derived from the ui
///      crate's compile-time `CARGO_MANIFEST_DIR` (`crates/ui` → workspace is `../..`).
///      Covers `cargo run -p camerata-ui` when the exe-sibling copy doesn't exist.
pub fn server_bin_candidates(
    env_override: Option<&str>,
    current_exe: Option<&Path>,
    ui_manifest_dir: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(over) = env_override {
        if !over.trim().is_empty() {
            out.push(PathBuf::from(over));
        }
    }
    if let Some(exe) = current_exe {
        if let Some(dir) = exe.parent() {
            out.push(dir.join(SERVER_BIN_NAME));
        }
    }
    if let Some(manifest) = ui_manifest_dir {
        // crates/ui -> crates -> <workspace root>
        if let Some(workspace) = manifest.parent().and_then(Path::parent) {
            out.push(workspace.join("target").join("debug").join(SERVER_BIN_NAME));
        }
    }
    out
}

/// Resolve the server binary for THIS process: first existing candidate wins; an explicit
/// `CAMERATA_SERVER_BIN` override wins unconditionally (even if the path doesn't exist —
/// the spawn error then names the override instead of silently falling back). If nothing
/// exists, returns the first candidate so the caller's error message shows a real path.
pub fn resolve_server_bin() -> PathBuf {
    let env_override = std::env::var("CAMERATA_SERVER_BIN").ok();
    let exe = std::env::current_exe().ok();
    let manifest: Option<&Path> = Some(Path::new(env!("CARGO_MANIFEST_DIR")));
    let candidates = server_bin_candidates(env_override.as_deref(), exe.as_deref(), manifest);
    if let Some(over) = env_override.as_deref() {
        if !over.trim().is_empty() {
            return PathBuf::from(over);
        }
    }
    candidates
        .iter()
        .find(|c| c.exists())
        .cloned()
        .or_else(|| candidates.first().cloned())
        .unwrap_or_else(|| PathBuf::from(SERVER_BIN_NAME))
}

// ── health probing + the reuse-vs-spawn decision ────────────────────────────

/// What the startup sequence should do about the BFF port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchDecision {
    /// A healthy camerata BFF of this app's build, on this app's folders, already answers on the
    /// port — use it, spawn nothing.
    ReuseExisting,
    /// Nothing healthy there — spawn our own server.
    SpawnNew,
    /// A healthy camerata BFF answers, but from another build or on another data or state folder
    /// (#566): do not attach to it, do not spawn over it and do not kill it. The sentence names
    /// both sides.
    Refuse(String),
}

/// What the app expects of a server before it attaches to it (#566): its own build and the folders
/// a server started from its environment resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpectedServer {
    pub ui_build: Option<String>,
    pub folders: crate::build_guard::Folders,
}

impl ExpectedServer {
    /// This app's build and the folders of this process's environment.
    pub fn for_this_app() -> Self {
        Self {
            ui_build: crate::build_guard::UI_COMMIT.map(str::to_string),
            folders: crate::build_guard::Folders::for_this_app(),
        }
    }
}

/// The environment variable that names the address the app starts or attaches to its server on.
/// The server reads the same name for the address it binds.
pub const SERVER_ADDR_ENV: &str = "CAMERATA_SERVER_ADDR";

/// The address the app uses: `CAMERATA_SERVER_ADDR` when set and non-blank, else `default`.
pub fn bff_addr_from(env_value: Option<&str>, default: &str) -> String {
    env_value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .unwrap_or(default)
        .to_string()
}

/// A short-timeout client for health probes, so a wedged socket can't hang startup.
fn probe_client() -> reqwest::Client {
    client_that_waits(Duration::from_millis(750))
}

fn client_that_waits(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(timeout)
        .build()
        .unwrap_or_default()
}

/// The reuse-vs-spawn DECISION, isolated so it's testable against a mock server: probe
/// the base URL once; nothing healthy → [`LaunchDecision::SpawnNew`]; a healthy server is
/// compared with `expected` (build, then data folder, then state folder) before it is reused, and
/// one that differs is [`LaunchDecision::Refuse`]d with a sentence naming both sides.
pub async fn decide_reuse_or_spawn(base_url: &str, expected: &ExpectedServer) -> LaunchDecision {
    decide(&probe_client(), base_url, expected).await
}

async fn decide(
    client: &reqwest::Client,
    base_url: &str,
    expected: &ExpectedServer,
) -> LaunchDecision {
    match crate::build_guard::probe(client, base_url).await {
        None => LaunchDecision::SpawnNew,
        Some(server) => {
            let ui = expected.ui_build.as_deref();
            match crate::build_guard::find_mismatch(ui, &expected.folders, &server) {
                None => LaunchDecision::ReuseExisting,
                Some(mismatch) => {
                    let line = crate::build_guard::mismatch_line(
                        &mismatch,
                        ui,
                        &expected.folders,
                        &server,
                    );
                    LaunchDecision::Refuse(refusal_sentence(base_url, &line))
                }
            }
        }
    }
}

/// The sentence the launcher prints when it refuses a server.
fn refusal_sentence(base_url: &str, line: &str) -> String {
    format!(
        "[camerata-ui] not attaching to the camerata server on {base_url}: {line} An inspection \
         keeps its projects and runs in its own folders. Quit that server, or start the app on \
         its own address and folders: {}",
        crate::build_guard::ISOLATED_LAUNCH_COMMAND
    )
}

/// Outcome of waiting for a just-spawned child to become healthy.
#[derive(Debug, PartialEq, Eq)]
enum WaitOutcome {
    /// The server is up and of this app's build, on this app's folders.
    Ready,
    /// The server is up, but the program is one of another build or uses other folders.
    Unfit,
    /// The child exited before ever becoming healthy (classically `AddrInUse`).
    ChildExited,
    /// The deadline passed with the child still running but never healthy.
    TimedOut,
}

/// Poll `/api/health` until it answers healthy, the guard's child exits or `cfg.health_timeout`
/// elapses. ~150ms cadence — fast enough that startup feels instant once the server binds.
async fn wait_for_health(cfg: &ServerLaunchConfig, guard: &mut ServerGuard) -> WaitOutcome {
    let client = probe_client();
    let deadline = Instant::now() + cfg.health_timeout;
    loop {
        match decide(&client, &cfg.base_url(), &cfg.expected).await {
            LaunchDecision::ReuseExisting => return WaitOutcome::Ready,
            LaunchDecision::Refuse(_) => return WaitOutcome::Unfit,
            LaunchDecision::SpawnNew => {}
        }
        // Child died (e.g. bind failed) — no point polling out the full deadline.
        if guard.child_exited() {
            return WaitOutcome::ChildExited;
        }
        if Instant::now() >= deadline {
            return WaitOutcome::TimedOut;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

// ── the spawned-child guard ─────────────────────────────────────────────────

/// Keeps the spawned `camerata-server` child alive and TERMINATES it when dropped.
/// The reused-existing case holds no child (dropping it does nothing).
///
/// Termination order: SIGTERM first (the server installs a shutdown hook that reaps
/// in-flight `claude` audit subprocesses on SIGTERM — a straight SIGKILL would orphan
/// them), a short grace poll, then SIGKILL. On non-Unix only `Child::kill` is available.
///
/// The guard also owns the exit watchdog started with the child ([`spawn_watchdog`]): once
/// the server is gone the watchdog has nothing left to watch, so Drop waits for it to notice
/// and exit (killing it past [`WATCHDOG_EXIT_GRACE`]) instead of leaving it running (#82).
/// [`ensure_server_running`] wraps the child in a guard the moment it spawns, so a start that
/// is given up on (its future dropped mid health wait) terminates the child too.
#[derive(Debug)]
pub struct ServerGuard {
    child: Option<Child>,
    watchdog: Option<Child>,
}

/// How long [`ServerGuard`]'s Drop waits for the watchdog to exit on its own after the server
/// is gone. The watchdog re-checks every half second, so it normally exits well inside this.
const WATCHDOG_EXIT_GRACE: Duration = Duration::from_millis(1500);

impl ServerGuard {
    /// Guard for the reuse case: nothing to own, Drop is a no-op.
    pub fn reused() -> Self {
        Self {
            child: None,
            watchdog: None,
        }
    }

    fn spawned(child: Child, watchdog: Option<Child>) -> Self {
        Self {
            child: Some(child),
            watchdog,
        }
    }

    /// True when the owned child has exited (or there is none to wait on).
    pub fn child_exited(&mut self) -> bool {
        self.child.is_none() || self.exit_status().is_some()
    }

    /// How the owned child ended; `None` while it runs, and without one.
    pub fn exit_status(&mut self) -> Option<std::process::ExitStatus> {
        self.child.as_mut()?.try_wait().ok().flatten()
    }

    /// Whether the owned child ended because another server already runs on the data folder.
    fn found_another(&mut self) -> bool {
        self.exit_status().and_then(|s| s.code())
            == Some(camerata_api_types::server_lock::ALREADY_RUNNING_EXIT)
    }

    /// True when this guard owns a spawned child (false = reused an existing server).
    /// Introspection for the test suite; the app itself only holds the guard.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn owns_child(&self) -> bool {
        self.child.is_some()
    }

    /// The spawned child's PID, if this guard owns one. Introspection for the test
    /// suite; the app itself only holds the guard.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn pid(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }
}

impl Drop for ServerGuard {
    fn drop(&mut self) {
        if let Some(child) = self.child.take() {
            terminate(child);
        }
        if let Some(watchdog) = self.watchdog.take() {
            reap_watchdog(watchdog);
        }
    }
}

/// How long the app waits for its server to end after SIGTERM before it kills it. The server
/// first gives its children's process trees [`camerata_process_tree::STOP_GRACE`] and then kills
/// what is left (#867), so the app waits longer than that: a server killed sooner would leave a
/// tree that ignores SIGTERM running. A server that ends sooner is not waited for.
pub(crate) const SERVER_STOP_WAIT: Duration =
    camerata_process_tree::STOP_GRACE.saturating_add(Duration::from_secs(3));

/// SIGTERM, a bounded grace poll, then SIGKILL; always reaped.
fn terminate(child: Child) {
    terminate_with(child, send_term);
}

/// SIGTERM to `pid` through `/bin/kill`. The workspace forbids `unsafe`, so the signal does not
/// go through libc. `.output()` (not `.status()`) so a "no such process" gripe from `kill` is
/// captured instead of splattering the app console.
#[cfg(unix)]
fn send_term(pid: u32) {
    let _ = Command::new("kill")
        .arg("-TERM")
        .arg(pid.to_string())
        .output();
}

#[cfg(not(unix))]
fn send_term(_pid: u32) {}

/// [`terminate`], with the SIGTERM sender passed in so a test can see what is signalled.
///
/// A child already reaped (the health wait's `try_wait` saw it exit) is never signalled: its pid
/// is free once reaped, and the OS may already have handed it to an unrelated process. `Child`
/// keeps the status it reaped, so `try_wait` answers from it without asking the OS. A child that
/// exits after this check is a zombie until it is reaped below, so its pid is still ours.
fn terminate_with(mut child: Child, send_term: impl FnOnce(u32)) {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return;
    }
    #[cfg(unix)]
    {
        // Graceful first: SIGTERM triggers the server's shutdown hook (reaps its own
        // `claude` children), then poll briefly before escalating to SIGKILL.
        send_term(child.id());
        let deadline = Instant::now() + SERVER_STOP_WAIT;
        while Instant::now() < deadline {
            match child.try_wait() {
                Ok(Some(_)) => return, // exited and reaped
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(_) => break, // try_wait errored: escalate
            }
        }
    }
    #[cfg(not(unix))]
    let _ = send_term;
    let _ = child.kill();
    let _ = child.wait();
}

/// Wait for a watchdog whose server is gone to exit on its own (it checks every half second, so
/// its `sleep` finishes rather than being orphaned), then kill it if it has not; always reaped.
fn reap_watchdog(mut watchdog: Child) {
    let deadline = Instant::now() + WATCHDOG_EXIT_GRACE;
    while Instant::now() < deadline {
        match watchdog.try_wait() {
            Ok(Some(_)) => return,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    let _ = watchdog.kill();
    let _ = watchdog.wait();
}

// ── the exit watchdog (Unix) ────────────────────────────────────────────────

/// Start a detached `sh` watchdog that SIGTERMs the spawned server if THIS process
/// dies while the server is still running.
///
/// Why it exists: tao/winit exits the app with `std::process::exit`, which never runs
/// Rust destructors, so `ServerGuard::drop` alone would leak the server on a normal
/// quit. The watchdog polls both PIDs (`kill -0`) every half-second:
///   - server exits first (the guard's own Drop killed it) → watchdog just exits;
///   - cockpit exits first (normal quit, `process::exit`, even SIGKILL) → watchdog
///     SIGTERMs the server (its shutdown hook reaps in-flight `claude` children).
///
/// Best-effort by design: if the watchdog can't spawn, the next cockpit launch still
/// reuses/reclaims whatever is on the port.
///
/// Its standard streams are closed: it prints nothing, and an inherited stdout or stderr would
/// keep the app's (or a test harness's) output pipe open after the app has gone. The handle is
/// returned for the [`ServerGuard`] to reap; on `process::exit` it is simply never waited on,
/// and the watchdog outlives the app as designed.
#[cfg(unix)]
fn spawn_watchdog(server_pid: u32) -> Option<Child> {
    let parent_pid = std::process::id();
    let script = format!(
        "while kill -0 {parent_pid} 2>/dev/null && kill -0 {server_pid} 2>/dev/null; do \
             sleep 0.5; \
         done; \
         kill -0 {parent_pid} 2>/dev/null || kill -TERM {server_pid} 2>/dev/null"
    );
    let spawned = Command::new("sh")
        .arg("-c")
        .arg(script)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    match spawned {
        Ok(watchdog) => Some(watchdog),
        Err(e) => {
            eprintln!(
                "[camerata-ui] could not start the server watchdog (pid {server_pid} may \
                 outlive the app if it is quit via process::exit): {e}"
            );
            None
        }
    }
}

/// Non-Unix: no watchdog. Drop still kills the child; a child leaked through
/// `process::exit` is reused (if healthy) or reclaimed by the next launch.
#[cfg(not(unix))]
fn spawn_watchdog(_server_pid: u32) -> Option<Child> {
    None
}

// ── orchestration ───────────────────────────────────────────────────────────

/// Everything [`ensure_server_running`] needs, gathered into one struct so tests can
/// inject a scratch binary/addr/env without touching process-global state.
#[derive(Debug, Clone)]
pub struct ServerLaunchConfig {
    /// The bind address handed to the server via `CAMERATA_SERVER_ADDR` (e.g. `127.0.0.1:8787`).
    pub addr: String,
    /// The server binary to spawn when nothing healthy is on the port.
    pub bin: PathBuf,
    /// Arguments for `bin` (none in production; a test runs a fake server as `/bin/sh <script>`).
    pub args: Vec<String>,
    /// Extra env vars set on the child (tests: redirect `HOME` so the spawned server's
    /// persistence lands in a temp dir instead of the real per-user data dir).
    pub extra_env: Vec<(String, String)>,
    /// How long each spawn attempt waits for the health endpoint before giving up. A server that
    /// ends sooner is not waited for.
    pub health_timeout: Duration,
    /// How long a server already on the address may be silent and idle before it is stopped.
    pub patience: Duration,
    /// The build and folders a server already on the port must match before it is reused (#566).
    pub expected: ExpectedServer,
}

impl ServerLaunchConfig {
    /// The production config for `addr`: resolved binary, inherited env, a minute for the server to
    /// start (it sweeps the data folder before it answers) and for a silent one to answer, and
    /// this app's own build and folders as what a server on the port must match.
    pub fn for_addr(addr: &str) -> Self {
        Self {
            addr: addr.to_string(),
            bin: resolve_server_bin(),
            args: Vec::new(),
            extra_env: Vec::new(),
            health_timeout: Duration::from_secs(60),
            patience: Duration::from_secs(60),
            expected: ExpectedServer::for_this_app(),
        }
    }

    /// `http://{addr}` — what the health poll (and the cockpit) fetches from.
    pub fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }
}

/// Make sure a camerata BFF is serving on `cfg.addr`, spawning one if needed. Returns a
/// [`ServerGuard`] the caller must keep alive for the app's lifetime (dropping it kills
/// a spawned server; the reuse case is a no-op guard).
///
/// The module docs have the order. `line` says on the screen what the app waits for, and in the end
/// why there is no server. It stays empty for a server that is refused: `BuildGuard` shows that one.
pub async fn ensure_server_running(
    cfg: &ServerLaunchConfig,
    line: &Line,
) -> anyhow::Result<ServerGuard> {
    for _ in 0..3 {
        match try_to_start(cfg, line, When::AtLaunch).await? {
            // An unfit one stays for `BuildGuard`, which asks it and shows its screen.
            Started::Up(guard) | Started::Unfit(guard) => return Ok(guard),
            Started::No => {}
        }
    }
    let listeners = port_holder::listeners(&cfg.addr);
    let why = listeners.first().map_or_else(
        || SERVER_DOES_NOT_START.to_string(),
        |by| address_is_taken(&cfg.addr, Some(by)),
    );
    Err(give_up(line, why))
}

/// Say `why` there is no server, on the screen and as the error.
fn give_up(line: &Line, why: String) -> anyhow::Error {
    line.ask(why.clone());
    anyhow::anyhow!("[camerata-ui] {why}")
}

/// When the app looks for its server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum When {
    AtLaunch,
    /// The server the app used is gone or silent.
    WhileOpen,
}

/// What became of one try to have a server.
pub(crate) enum Started {
    /// One of this app's build and folders answers.
    Up(ServerGuard),
    /// The app started one, and the program turned out to be of another build or to use other
    /// folders. The queue sends it nothing ([`Line::holds`]).
    Unfit(ServerGuard),
    /// The started one ended or never answered, so another try may do better.
    No,
}

/// Use the server on the address, or start one. An error is for the person.
pub(crate) async fn try_to_start(
    cfg: &ServerLaunchConfig,
    line: &Line,
    when: When,
) -> anyhow::Result<Started> {
    let mut found = make_room(cfg, line, when, port_holder::listeners)
        .await
        .map_err(|e| give_up(line, e))?;
    if found == LaunchDecision::SpawnNew {
        // The program may have been replaced since the last start: nothing is sent to it before it
        // has said what it is.
        line.hold(true);
        let (mut guard, outcome) = start_once(cfg)
            .await
            .map_err(|e| give_up(line, format!("{SERVER_DOES_NOT_START} ({e})")))?;
        if outcome == WaitOutcome::Ready {
            line.hold(false);
            line.clear();
            return Ok(Started::Up(guard));
        }
        eprintln!(
            "[camerata-ui] no healthy server on {} ({outcome:?})",
            cfg.addr
        );
        if outcome == WaitOutcome::Unfit {
            line.clear();
            return Ok(Started::Unfit(guard));
        }
        if !guard.found_another() {
            return Ok(Started::No);
        }
        // Two copies of the app start one together, and the other one's server is on its way.
        line.say(server_is_silent(None, when));
        found = wait_for_answer(cfg, false).await;
    }
    match found {
        LaunchDecision::ReuseExisting => {
            eprintln!(
                "[camerata-ui] healthy camerata BFF already on {}: reusing it (no spawn)",
                cfg.addr
            );
            line.hold(false);
            line.clear();
            Ok(Started::Up(ServerGuard::reused()))
        }
        // A healthy server of another build or folder: never attach to it, never kill it.
        LaunchDecision::Refuse(why) => {
            line.hold(true);
            line.clear();
            anyhow::bail!(why)
        }
        LaunchDecision::SpawnNew => Err(give_up(
            line,
            format!(
                "Another Camerata server uses this data folder and does not answer on {}. Quit \
                 it, then press Start again.",
                cfg.addr
            ),
        )),
    }
}

/// Why the window must stay open while no server answers.
pub(crate) const KEEP_OPEN: &str =
    "Keep this window open: decisions that are not stored yet are only kept here.";

/// What the screen says while the app waits for a server that does not answer.
fn server_is_silent(server: Option<&Listener>, when: When) -> String {
    let mut after = String::new();
    if when == When::WhileOpen {
        after = format!(" {KEEP_OPEN}");
    }
    if let Some(server) = server {
        after += &format!(" If it never answers, quit {} yourself.", server.name());
    }
    format!(
        "The Camerata server does not answer yet. It may be busy with an inspection, so the app \
         waits for it and does not stop it while it works.{after}"
    )
}

/// What the screen says of a silent and idle server that the app must not stop.
fn server_is_not_ours(server: &Listener) -> String {
    format!(
        "{} does not answer. It was not started by a Camerata app of this version, so the app does \
         not stop it. {KEEP_OPEN} Quit it, then press Start again.",
        server.name()
    )
}

/// Whether the lock on the data folder says that an app started the server with the process id
/// `server`, from this app's build and on its folders.
pub(crate) fn an_app_started(server: u32, expected: &ExpectedServer) -> bool {
    use camerata_api_types::server_lock;
    server_lock::path()
        .and_then(|path| server_lock::holder(&path))
        .is_some_and(|holder| {
            holder.app.is_some()
                && holder.server == server
                && holder.commit == expected.ui_build
                && holder.state_dir == expected.folders.state_dir
        })
}

const SERVER_DOES_NOT_START: &str =
    "The Camerata server does not start. Free some memory and disk \
                                     space, then press Start again.";

/// What the screen says when another program has the server's address.
fn address_is_taken(addr: &str, by: Option<&Listener>) -> String {
    let who = by.map_or("Another program".to_string(), Listener::name);
    format!(
        "{who} uses the address {addr}, which the Camerata server needs. The app has not stopped \
         it. Quit that program, then press Start again."
    )
}

/// How long after the first look at another program on the address the app looks again.
const SECOND_LOOK: Duration = Duration::from_millis(250);

/// What is on the address before the app starts its own server: one to use or refuse, or nothing
/// ([`LaunchDecision::SpawnNew`]).
///
/// A Camerata server that is silent gets all the time it works in: one that has a child process or
/// uses the processor may be in the middle of an inspection. Only one that was silent and idle for
/// the whole of `cfg.patience` is stopped, and while the app is open only one that an app started
/// ([`an_app_started`]): a person may hold theirs in a debugger. Another program never is. The error
/// says which one it is.
///
/// `who_listens` is [`port_holder::listeners`]; a test lets the program leave right after it.
async fn make_room(
    cfg: &ServerLaunchConfig,
    line: &Line,
    when: When,
    who_listens: impl Fn(&str) -> Vec<Listener>,
) -> Result<LaunchDecision, String> {
    let mut found = decide_reuse_or_spawn(&cfg.base_url(), &cfg.expected).await;
    // The other program of the last look, and when it was seen first.
    let mut other: Option<(Listener, Instant)> = None;
    while found == LaunchDecision::SpawnNew && is_held(&cfg.addr) {
        let listeners = who_listens(&cfg.addr);
        let holder = listeners.iter().find(|l| l.on_our_address);
        if holder.is_none() && !listeners.is_empty() {
            // It listens on every address of this machine. The server may start beside it.
            break;
        }
        if let Some(now) = holder.filter(|l| !l.is_server()) {
            // Nobody is asked to quit a program that is leaving. One that ends holds the address
            // for a moment longer, by itself or by a program it has just started, and a server that
            // ends has no program file any more to know it by. So only one that is there at two
            // looks is in the way, and one the system can't name gets all the patience.
            let seen_before = other.take().filter(|(before, _)| before == now);
            if let Some((_, since)) = &seen_before {
                if now.has_a_name() || since.elapsed() >= cfg.patience {
                    return Err(address_is_taken(&cfg.addr, holder));
                }
            }
            other = Some(seen_before.unwrap_or_else(|| (now.clone(), Instant::now())));
            tokio::time::sleep(SECOND_LOOK).await;
            continue;
        }
        line.say(server_is_silent(holder, when));
        let before = holder.and_then(Listener::work);
        found = wait_for_answer(cfg, true).await;
        if found != LaunchDecision::SpawnNew || !is_held(&cfg.addr) {
            break;
        }
        let Some(server) = holder else {
            return Err(address_is_taken(&cfg.addr, None));
        };
        if let (Some(before), Some(now)) = (before, server.work()) {
            if now.is_idle_since(&before, cfg.patience) {
                if when == When::WhileOpen && !an_app_started(server.pid, &cfg.expected) {
                    return Err(server_is_not_ours(server));
                }
                server.stop(&cfg.addr);
            }
        }
    }
    Ok(found)
}

/// The first answer to a health question within `cfg.patience`, however long that one takes. With
/// `only_while_held` the wait is over once nothing holds the address any more, such as after a server
/// that was on its way out. Without it, a server that does not listen yet is waited for too.
async fn wait_for_answer(cfg: &ServerLaunchConfig, only_while_held: bool) -> LaunchDecision {
    let deadline = Instant::now() + cfg.patience;
    let client = client_that_waits(cfg.patience);
    loop {
        let found = decide(&client, &cfg.base_url(), &cfg.expected).await;
        let over = Instant::now() >= deadline || only_while_held && !is_held(&cfg.addr);
        if found != LaunchDecision::SpawnNew || over {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

/// Whether something holds `addr`: anything but a refused connection.
pub(crate) fn is_held(addr: &str) -> bool {
    let addrs = addr.to_socket_addrs().ok().into_iter().flatten();
    addrs
        .map(|a| TcpStream::connect_timeout(&a, Duration::from_millis(500)))
        .any(|answer| !matches!(answer, Err(e) if e.kind() == ErrorKind::ConnectionRefused))
}

/// Start the server and wait until it answers, ends or takes too long. Touches nothing that is on
/// the address.
async fn start_once(cfg: &ServerLaunchConfig) -> anyhow::Result<(ServerGuard, WaitOutcome)> {
    // stdout/stderr inherit by default — server logs land in the app console,
    // exactly where the embedded BFF's logs used to go.
    let child = server_command(cfg).spawn().map_err(|e| {
        anyhow::anyhow!(
            "could not spawn camerata-server at {}: {e}\n\
             (set CAMERATA_SERVER_BIN to the server binary, or `cargo build -p camerata-server`)",
            cfg.bin.display()
        )
    })?;
    eprintln!(
        "[camerata-ui] spawned camerata-server (pid {}) from {} on {}",
        child.id(),
        cfg.bin.display(),
        cfg.addr
    );
    let watchdog = spawn_watchdog(child.id());
    // Owned from the first instant: if this future is dropped during the health wait (the
    // app gives up on the start), the guard's Drop terminates the child and its watchdog.
    let mut guard = ServerGuard::spawned(child, watchdog);
    let outcome = wait_for_health(cfg, &mut guard).await;
    Ok((guard, outcome))
}

/// The command that starts the server: the binary, the bind address in `CAMERATA_SERVER_ADDR` and
/// the config's extra variables. Everything else, `CAMERATA_DATA_DIR` and `CAMERATA_STATE_DIR`
/// among it, is inherited from the app's own environment, so a server the app starts runs on the
/// folders the app expects (pinned by `the_spawned_server_inherits_the_data_and_state_folders`).
fn server_command(cfg: &ServerLaunchConfig) -> Command {
    let mut command = Command::new(&cfg.bin);
    command.args(&cfg.args).env(SERVER_ADDR_ENV, &cfg.addr).env(
        camerata_api_types::server_lock::APP_PID_ENV,
        std::process::id().to_string(),
    );
    for (k, v) in &cfg.extra_env {
        command.env(k, v);
    }
    command
}

#[cfg(all(test, unix))]
#[path = "server_process_stop_tests.rs"]
mod stop_tests;

#[cfg(all(test, unix))]
#[path = "server_process_address_tests.rs"]
mod address_tests;

#[cfg(test)]
mod tests {
    use camerata_test_env::net::OwnAddress;

    use super::*;

    // ── binary resolution (pure candidate ordering) ─────────────────────────

    #[test]
    fn candidates_env_override_comes_first() {
        let c = server_bin_candidates(
            Some("/custom/bin/camerata-server"),
            Some(Path::new("/apps/camerata/camerata-ui")),
            Some(Path::new("/ws/crates/ui")),
        );
        assert_eq!(c[0], PathBuf::from("/custom/bin/camerata-server"));
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn candidates_sibling_of_exe_when_no_override() {
        let c = server_bin_candidates(
            None,
            Some(Path::new("/apps/camerata/camerata-ui")),
            Some(Path::new("/ws/crates/ui")),
        );
        assert_eq!(c[0], Path::new("/apps/camerata").join(SERVER_BIN_NAME));
    }

    #[test]
    fn candidates_dev_fallback_is_workspace_target_debug() {
        let c = server_bin_candidates(None, None, Some(Path::new("/ws/crates/ui")));
        assert_eq!(
            c,
            vec![Path::new("/ws")
                .join("target")
                .join("debug")
                .join(SERVER_BIN_NAME)]
        );
    }

    #[test]
    fn candidates_blank_override_is_ignored() {
        let c = server_bin_candidates(Some("  "), None, Some(Path::new("/ws/crates/ui")));
        assert_eq!(c.len(), 1, "blank override must not produce a candidate");
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn resolve_honors_env_override_even_if_missing() {
        let _env = camerata_test_env::EnvGuard::set(
            "CAMERATA_SERVER_BIN",
            "/nonexistent/override/camerata-server",
        );
        let resolved = resolve_server_bin();
        assert_eq!(
            resolved,
            PathBuf::from("/nonexistent/override/camerata-server")
        );
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn resolve_without_override_prefers_an_existing_candidate() {
        let _env = camerata_test_env::EnvGuard::remove("CAMERATA_SERVER_BIN");
        let resolved = resolve_server_bin();
        // Regardless of which candidate wins, it must be a concrete path ending in the
        // platform binary name — and if any candidate exists on this machine, the
        // resolved one must exist too (first-existing-wins).
        assert_eq!(
            resolved.file_name().and_then(|n| n.to_str()),
            Some(SERVER_BIN_NAME)
        );
        let exe = std::env::current_exe().ok();
        let candidates = server_bin_candidates(
            None,
            exe.as_deref(),
            Some(Path::new(env!("CARGO_MANIFEST_DIR"))),
        );
        if candidates.iter().any(|c| c.exists()) {
            assert!(
                resolved.exists(),
                "an existing candidate was available but not chosen"
            );
        }
    }

    // ── reuse-vs-spawn decision against a mock BFF ──────────────────────────

    const APP_COMMIT: &str = "1111111111111111111111111111111111111111";
    const OTHER_COMMIT: &str = "2222222222222222222222222222222222222222";
    const ACME_DATA: &str = "/Users/auditor/inspections/acme-2026/camerata";
    const ACME_STATE: &str = "/Users/auditor/inspections/acme-2026/state/camerata";
    const DEV_DATA: &str = "/Users/auditor/dev-data/camerata";

    /// What the app expects: its build, on the inspection's folders.
    fn expected() -> ExpectedServer {
        ExpectedServer {
            ui_build: Some(APP_COMMIT.to_string()),
            folders: crate::build_guard::Folders {
                data_dir: Some(ACME_DATA.to_string()),
                state_dir: Some(ACME_STATE.to_string()),
            },
        }
    }

    /// A stub camerata server whose health reports `commit`, `data_dir` and `state_dir`.
    async fn stub_server(commit: &str, data_dir: &str, state_dir: &str) -> wiremock::MockServer {
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/api/health"))
            .respond_with(wiremock::ResponseTemplate::new(200).set_body_json(
                serde_json::json!({ "status": "ok", "service": "camerata-server",
                                    "commit": commit, "dirty": false,
                                    "data_dir": data_dir, "state_dir": state_dir }),
            ))
            .mount(&server)
            .await;
        server
    }

    #[tokio::test]
    async fn decide_reuses_when_health_is_a_camerata_bff() {
        let server = stub_server(APP_COMMIT, ACME_DATA, ACME_STATE).await;
        assert_eq!(
            decide_reuse_or_spawn(&server.uri(), &expected()).await,
            LaunchDecision::ReuseExisting
        );
    }

    /// #566: a healthy server from another build is not attached to; the refusal names both.
    #[tokio::test]
    async fn decide_refuses_a_healthy_server_of_another_build_and_names_both() {
        let server = stub_server(OTHER_COMMIT, ACME_DATA, ACME_STATE).await;
        let LaunchDecision::Refuse(why) = decide_reuse_or_spawn(&server.uri(), &expected()).await
        else {
            panic!("a server of another build must be refused");
        };
        assert!(
            why.contains("commit 11111111"),
            "names the app build: {why}"
        );
        assert!(
            why.contains("commit 22222222"),
            "names the server build: {why}"
        );
    }

    /// #566: a healthy server of the same build on another data folder (a dev server on the same
    /// address) is not attached to; the refusal names both folders.
    #[tokio::test]
    async fn decide_refuses_a_healthy_server_on_another_data_folder_and_names_both() {
        let server = stub_server(APP_COMMIT, DEV_DATA, ACME_STATE).await;
        let LaunchDecision::Refuse(why) = decide_reuse_or_spawn(&server.uri(), &expected()).await
        else {
            panic!("a server on another data folder must be refused");
        };
        assert!(why.contains(ACME_DATA), "names the app's folder: {why}");
        assert!(why.contains(DEV_DATA), "names the server's folder: {why}");
        assert!(
            why.contains(crate::build_guard::ISOLATED_LAUNCH_COMMAND),
            "{why}"
        );
    }

    /// #566: the launcher neither attaches to a refused server nor spawns over it (the binary here
    /// does not exist, so a spawn would fail with "could not spawn").
    #[tokio::test]
    async fn ensure_refuses_a_server_on_another_data_folder_without_spawning() {
        let server = stub_server(APP_COMMIT, DEV_DATA, ACME_STATE).await;
        let cfg = ServerLaunchConfig {
            addr: server.uri().trim_start_matches("http://").to_string(),
            bin: PathBuf::from("/nonexistent/never-spawned"),
            args: Vec::new(),
            extra_env: Vec::new(),
            health_timeout: Duration::from_secs(1),
            patience: Duration::from_secs(1),
            expected: expected(),
        };
        let err = ensure_server_running(&cfg, &no_line())
            .await
            .expect_err("a server on another data folder must be refused")
            .to_string();
        assert!(err.contains(DEV_DATA) && err.contains(ACME_DATA), "{err}");
        assert!(
            !err.contains("could not spawn"),
            "nothing was spawned: {err}"
        );
    }

    /// #566: a server the app starts inherits the app's `CAMERATA_DATA_DIR` and
    /// `CAMERATA_STATE_DIR`, so it runs on the folders the app expects. The "server" here is a
    /// script that writes its environment to a file, started through the real command builder.
    #[cfg(unix)]
    #[test]
    #[serial_test::serial(process_env)]
    fn the_spawned_server_inherits_the_data_and_state_folders() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().expect("scratch");
        let dump = dir.path().join("env.txt");
        let script = dir.path().join("fake-server");
        std::fs::write(&script, "#!/bin/sh\nenv > \"$CAMERATA_ENV_DUMP\"\n").expect("script");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).expect("chmod");
        let _data = camerata_test_env::EnvGuard::set(
            "CAMERATA_DATA_DIR",
            "/Users/auditor/inspections/acme-2026",
        );
        let _state = camerata_test_env::EnvGuard::set(
            "CAMERATA_STATE_DIR",
            "/Users/auditor/inspections/acme-2026/state",
        );
        let cfg = ServerLaunchConfig {
            addr: "127.0.0.1:8790".to_string(),
            bin: script,
            args: Vec::new(),
            extra_env: vec![("CAMERATA_ENV_DUMP".to_string(), dump.display().to_string())],
            health_timeout: Duration::from_secs(1),
            patience: Duration::from_secs(1),
            expected: expected(),
        };
        let status = server_command(&cfg).status().expect("the script runs");
        assert!(status.success());
        let env = std::fs::read_to_string(&dump).expect("the script wrote its environment");
        let lines: Vec<&str> = env.lines().collect();
        for want in [
            "CAMERATA_DATA_DIR=/Users/auditor/inspections/acme-2026",
            "CAMERATA_STATE_DIR=/Users/auditor/inspections/acme-2026/state",
            "CAMERATA_SERVER_ADDR=127.0.0.1:8790",
        ] {
            assert!(lines.contains(&want), "the server must see {want}: {env}");
        }
    }

    #[test]
    fn the_address_comes_from_the_environment_when_set() {
        assert_eq!(bff_addr_from(None, "127.0.0.1:8787"), "127.0.0.1:8787");
        assert_eq!(
            bff_addr_from(Some("  "), "127.0.0.1:8787"),
            "127.0.0.1:8787"
        );
        assert_eq!(
            bff_addr_from(Some(" 127.0.0.1:8790 "), "127.0.0.1:8787"),
            "127.0.0.1:8790"
        );
    }

    #[tokio::test]
    async fn decide_spawns_when_health_absent() {
        // Mock server with NO /api/health mount — the probe gets a 404.
        let server = wiremock::MockServer::start().await;
        assert_eq!(
            decide_reuse_or_spawn(&server.uri(), &expected()).await,
            LaunchDecision::SpawnNew
        );
    }

    #[tokio::test]
    async fn decide_spawns_when_health_is_not_a_camerata_bff() {
        // 200, but some OTHER service answers — must NOT be treated as reusable.
        let server = wiremock::MockServer::start().await;
        wiremock::Mock::given(wiremock::matchers::method("GET"))
            .and(wiremock::matchers::path("/api/health"))
            .respond_with(
                wiremock::ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "status": "ok", "service": "other" })),
            )
            .mount(&server)
            .await;
        assert_eq!(
            decide_reuse_or_spawn(&server.uri(), &expected()).await,
            LaunchDecision::SpawnNew
        );
    }

    #[tokio::test]
    async fn decide_spawns_when_nothing_listens() {
        let nobody = OwnAddress::take();
        assert_eq!(
            decide_reuse_or_spawn(&format!("http://{}", nobody.addr()), &expected()).await,
            LaunchDecision::SpawnNew
        );
    }

    #[tokio::test]
    async fn ensure_reuses_existing_healthy_bff_without_spawning() {
        // With a healthy mock BFF of this app's build and folders on the addr,
        // ensure_server_running must return a no-child guard even though cfg.bin points at a
        // nonexistent binary (proof it never tried to spawn).
        let server = stub_server(APP_COMMIT, ACME_DATA, ACME_STATE).await;
        let addr = server.uri().trim_start_matches("http://").to_string();
        let cfg = ServerLaunchConfig {
            addr,
            bin: PathBuf::from("/nonexistent/never-spawned"),
            args: Vec::new(),
            extra_env: Vec::new(),
            health_timeout: Duration::from_secs(1),
            patience: Duration::from_secs(1),
            expected: expected(),
        };
        let guard = ensure_server_running(&cfg, &no_line())
            .await
            .expect("reuse path");
        assert!(!guard.owns_child());
    }

    // ── no child is left behind (#82) ───────────────────────────────────────

    fn no_line() -> Line {
        Line::new()
    }

    /// Whether `pid` is still in the process table. A zombie counts: a child that exited but was
    /// never waited on is still ours to reap.
    #[cfg(unix)]
    fn present(pid: &str) -> bool {
        Command::new("kill")
            .args(["-0", pid])
            .output()
            .is_ok_and(|o| o.status.success())
    }

    /// The pids of the exit watchdogs ([`spawn_watchdog`]) that watch `server_pid`. A watchdog's
    /// command line names the server pid it watches.
    #[cfg(unix)]
    fn watchdogs_of(server_pid: &str) -> Vec<String> {
        let out = Command::new("pgrep")
            .args(["-f", &format!("kill -0 {server_pid} ")])
            .output()
            .expect("pgrep runs");
        String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .map(str::to_string)
            .collect()
    }

    /// Wait (bounded) for every pid in `pids` to leave the process table. Whatever is still
    /// there at the deadline is killed (so a failing test leaves nothing running) and returned.
    #[cfg(unix)]
    async fn left_behind(pids: &[String]) -> Vec<String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        while pids.iter().any(|p| present(p)) && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let left: Vec<String> = pids.iter().filter(|p| present(p)).cloned().collect();
        for pid in &left {
            let _ = Command::new("kill").args(["-9", pid]).output();
        }
        left
    }

    /// A child the guard has already reaped (the health wait's `try_wait` saw it exit) is not
    /// signalled again: its pid is free, and the OS may have handed it to another process.
    #[cfg(unix)]
    #[test]
    fn terminate_never_signals_a_child_already_reaped() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .expect("sh runs");
        // Reaped: the status is kept, so `try_wait` answers from it from now on.
        child.wait().expect("sh exits");
        assert!(matches!(child.try_wait(), Ok(Some(_))));
        let mut signalled = Vec::new();
        terminate_with(child, |pid| signalled.push(pid));
        assert_eq!(signalled, Vec::<u32>::new(), "a reaped pid was signalled");

        // A live child is still sent SIGTERM first, and is gone afterwards.
        let child = Command::new("sleep").arg("30").spawn().expect("sleep runs");
        let pid = child.id();
        let mut signalled = Vec::new();
        terminate_with(child, |pid| {
            signalled.push(pid);
            send_term(pid);
        });
        assert_eq!(signalled, vec![pid]);
        assert!(
            !present(&pid.to_string()),
            "pid {pid} still in the process table"
        );
    }

    /// The app may give up on a start while the server is still coming up (the window closes,
    /// the launcher's own deadline passes): the start future is dropped mid health wait. The
    /// child it spawned, and the watchdog started with it, must not outlive that.
    #[cfg(unix)]
    #[tokio::test]
    async fn a_start_given_up_on_during_the_health_wait_leaves_no_child() {
        let scratch = tempfile::tempdir().expect("scratch");
        let pid_file = scratch.path().join("pid");
        // A fake server that records its pid and never answers health.
        let script = scratch.path().join("fake-server.sh");
        std::fs::write(
            &script,
            format!("echo $$ > '{}'\nexec sleep 30\n", pid_file.display()),
        )
        .expect("script");
        let own = OwnAddress::take();
        let cfg = ServerLaunchConfig {
            addr: own.addr().to_string(),
            bin: PathBuf::from("/bin/sh"),
            args: vec![script.display().to_string()],
            extra_env: Vec::new(),
            health_timeout: Duration::from_secs(30),
            patience: Duration::from_secs(1),
            expected: expected(),
        };

        // Boxed, so `drop(start)` below drops the future itself.
        let line = no_line();
        let mut start = Box::pin(ensure_server_running(&cfg, &line));
        let began = Instant::now();
        let server_pid = loop {
            tokio::select! {
                result = &mut start => panic!("the start ended before it was given up on: {result:?}"),
                () = tokio::time::sleep(Duration::from_millis(20)) => {}
            }
            if let Ok(text) = std::fs::read_to_string(&pid_file) {
                if !text.trim().is_empty() {
                    break text.trim().to_string();
                }
            }
            assert!(
                began.elapsed() < Duration::from_secs(10),
                "the fake server never started"
            );
        };
        let mut pids = watchdogs_of(&server_pid);
        assert_eq!(pids.len(), 1, "one watchdog per spawn: {pids:?}");
        pids.push(server_pid.clone());

        drop(start);

        let left = left_behind(&pids).await;
        assert!(
            left.is_empty(),
            "still running after the start was dropped: {left:?} (server {server_pid})"
        );
    }

    /// Integration proof for the whole ladder: resolve the REAL built server binary,
    /// spawn it on a scratch port, wait for health, hit an endpoint, drop the guard,
    /// and assert the process AND its exit watchdog are gone. Skips (loudly) if the binary
    /// hasn't been built (`cargo build -p camerata-server` first).
    ///
    /// Nothing is left behind on success or on failure: the scratch HOME is a `TempDir`, the
    /// guard terminates the server and reaps the watchdog when it drops (also while a failed
    /// assertion unwinds) and the final check kills anything it finds still running before it
    /// fails. The server runs offline and off the keychain, like every Camerata binary a test
    /// starts (`camerata_test_env::offline_command`).
    #[tokio::test]
    async fn spawns_real_server_waits_healthy_and_kills_on_drop() {
        let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
        let candidates = server_bin_candidates(None, None, Some(manifest));
        let Some(bin) = candidates.into_iter().find(|c| c.exists()) else {
            eprintln!(
                "SKIP spawns_real_server_waits_healthy_and_kills_on_drop: \
                 camerata-server binary not built (run `cargo build -p camerata-server`)"
            );
            return;
        };

        // A scratch HOME so the child's persistence never touches real user data.
        let scratch = tempfile::tempdir().expect("scratch HOME");
        let scratch = scratch.path();

        // The inspection's own folders (#566): the child is told them, and its health names them.
        let data = scratch.join("data");
        let state = scratch.join("state");
        let own = OwnAddress::take();
        let cfg = ServerLaunchConfig {
            addr: own.addr().to_string(),
            bin,
            args: Vec::new(),
            extra_env: vec![
                ("HOME".to_string(), scratch.display().to_string()),
                ("CAMERATA_DATA_DIR".to_string(), data.display().to_string()),
                (
                    "CAMERATA_STATE_DIR".to_string(),
                    state.display().to_string(),
                ),
                // Keep the child fully offline/inert: no GitHub polling, no download, no
                // keychain prompt from a test.
                ("CAMERATA_GITHUB_TOKEN".to_string(), String::new()),
                (camerata_test_env::OFFLINE_ENV.to_string(), "1".to_string()),
                (
                    camerata_test_env::NO_KEYCHAIN_ENV.to_string(),
                    "1".to_string(),
                ),
            ],
            health_timeout: Duration::from_secs(15),
            patience: Duration::from_secs(1),
            expected: ExpectedServer {
                ui_build: crate::build_guard::UI_COMMIT.map(str::to_string),
                folders: crate::build_guard::Folders {
                    data_dir: Some(data.join("camerata").display().to_string()),
                    state_dir: Some(state.join("camerata").display().to_string()),
                },
            },
        };

        let guard = ensure_server_running(&cfg, &no_line())
            .await
            .expect("server should come up");
        assert!(
            guard.owns_child(),
            "nothing was on the scratch port; must have spawned"
        );
        let pid = guard.pid().expect("spawned guard has a pid");
        #[cfg(unix)]
        let watchdogs = watchdogs_of(&pid.to_string());

        // The server answers a real endpoint, not just /api/health.
        let rules: serde_json::Value = probe_client()
            .get(format!("{}/api/rules", cfg.base_url()))
            .send()
            .await
            .expect("GET /api/rules")
            .json()
            .await
            .expect("rules JSON");
        assert!(rules.is_array(), "expected the rules list, got: {rules}");
        // A second launch with the same expectation finds this server and may reuse it.
        assert_eq!(
            decide_reuse_or_spawn(&cfg.base_url(), &cfg.expected).await,
            LaunchDecision::ReuseExisting,
            "the spawned server runs on the inspection's own folders"
        );

        // Drop the guard → the child must be terminated (SIGTERM path) and reaped, and the
        // watchdog started with it reaped too.
        drop(guard);
        #[cfg(unix)]
        {
            assert_eq!(watchdogs.len(), 1, "one watchdog per spawn: {watchdogs:?}");
            // Guard::drop reaps both itself, so by now neither pid may be in the process table
            // (modulo PID reuse, which a fresh scratch machine won't hit in milliseconds).
            let mut pids = watchdogs;
            pids.push(pid.to_string());
            let alive: Vec<String> = pids.iter().filter(|p| present(p)).cloned().collect();
            let _ = left_behind(&alive).await;
            assert!(
                alive.is_empty(),
                "still in the process table after the guard dropped: {alive:?} (server {pid})"
            );
        }
        // And the port must answer nothing.
        assert_eq!(
            decide_reuse_or_spawn(&cfg.base_url(), &cfg.expected).await,
            LaunchDecision::SpawnNew
        );
    }
}
