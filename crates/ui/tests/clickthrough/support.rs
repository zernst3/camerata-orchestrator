//! What every click-through test stands on: a fresh seeded server on a free port, a request-logging
//! proxy between it and the liveview build, the liveview build itself, and a Chrome tab.
//!
//! Two mounts share it. [`Stack::open`] serves the review lanes of the seeded project (the
//! default liveview mount, against `camerata-server` as a process). [`Stack::open_app`] serves the
//! whole app from the Projects home (`camerata-ui liveview --app`), against the server in this
//! process with the zero-token judgments in scope (see `app_server.rs`), so a test can click
//! through a whole flow, **Start inspection** included.
//!
//! A story extends the harness from its own file, with no change here: a [`Seed`] (a
//! `camerata seed-review` variant and what the story sets up on top of it) and a [`Screen`] (the
//! nav tab that opens its screen, what the screen shows once it is there and the reads it makes
//! when it opens). See `docs/UI_TESTING.md`.
//!
//! Nothing here is left running: every process is killed by [`Stack`]'s drop, which runs when a
//! test panics too, and a watchdog kills them if the test process itself is killed before its drop
//! can run (#775). A missing Chrome fails the test (it never skips).

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use headless_chrome::browser::tab::ModifierKey;
use headless_chrome::protocol::cdp::Emulation;
use headless_chrome::{Browser, LaunchOptionsBuilder, Tab};
use serde_json::{json, Value};

use crate::app_server::AppServer;

#[path = "../common/watchdog.rs"]
mod watchdog;
use watchdog::{watchdog, Killed};
#[path = "app_process.rs"]
pub mod app_process;
#[path = "press.rs"]
mod press;
use press::{Unpressed, PRESS_JS};

/// The fixture the seed command loads.
pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/fixtures/review-demo")
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// How long a test waits for the page or a server before it gives up and says what it saw.
const PATIENCE: Duration = Duration::from_secs(30);

/// What a screen shows while a read it is waiting on has not landed. [`Stack::settle`] waits
/// until none is on the page.
const LOADING_MARKERS: &str = ".review-loading, .sites-loading";

/// How many times a click is tried again when the app re-drew its target under it, or the press
/// landed on something else.
const CLICK_RETRIES: usize = 3;

/// `CAMERATA_CLICK_CPU_SLOWDOWN=<N>`: run every page N times slower than this machine can (Chrome's
/// own CPU throttling, over the DevTools protocol), as a loaded machine does (#917). Unset, or
/// below 2, the page runs at full speed. A value that is not a number fails the test: a slowdown
/// asked for and silently not applied would prove nothing.
fn cpu_slowdown() -> Option<f64> {
    let raw = std::env::var("CAMERATA_CLICK_CPU_SLOWDOWN").ok()?;
    let rate: f64 = raw
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("CAMERATA_CLICK_CPU_SLOWDOWN is {raw:?}, not a number (try 6)"));
    (rate >= 2.0).then_some(rate)
}

/// How long a press has to reach its target once Chrome has sent it. Chrome dispatches the press
/// before it answers, so the target has it at once; this only covers a busy machine.
const PRESS_LANDS: Duration = Duration::from_millis(500);

// ── The binaries ──────────────────────────────────────────────────────────────────────────

/// `target/debug`, where the test binary's own folder (`deps`) sits.
fn target_debug() -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary has a path");
    exe.parent()
        .and_then(Path::parent)
        .expect("the test binary is in target/debug/deps")
        .to_path_buf()
}

/// Build `camerata` (the seed command) and `camerata-server` once per test run, sign them the way
/// every dev build of them is signed, and return their paths. When they are up to date this is a
/// no-op build.
fn binaries() -> &'static (PathBuf, PathBuf) {
    static BUILT: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
    BUILT.get_or_init(|| {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());
        // The variables `cargo test` sets for this test (the package, the manifest, the jobserver)
        // are not the build's: left in, they make the inner build disagree with a build from a
        // shell about what is up to date, and it recompiles the world every time.
        // not a Camerata binary: cargo itself.
        let mut build = Command::new(cargo);
        build
            .args(["build", "-p", "camerata", "-p", "camerata-server"])
            .current_dir(workspace_root());
        for (name, _) in std::env::vars() {
            let from_cargo_test = name.starts_with("CARGO_PKG_")
                || name.starts_with("CARGO_BIN_EXE_")
                || name.starts_with("CARGO_MANIFEST")
                || name.starts_with("CARGO_CRATE_")
                || name.starts_with("CARGO_PRIMARY_")
                || name.starts_with("CARGO_TARGET_TMPDIR")
                || name.starts_with("CARGO_BIN_NAME")
                || name == "CARGO_MAKEFLAGS"
                || name == "MAKEFLAGS"
                || name == "MFLAGS";
            if from_cargo_test {
                build.env_remove(name);
            }
        }
        let status = build.status().expect("cargo runs");
        assert!(
            status.success(),
            "cargo build of camerata and camerata-server failed"
        );
        let dir = target_debug();
        let (camerata, server) = (dir.join("camerata"), dir.join("camerata-server"));
        let _ = Command::new("/bin/bash")
            .arg(workspace_root().join("scripts/sign-dev.sh"))
            .arg(&camerata)
            .arg(&server)
            .status();
        (camerata, server)
    })
}

fn liveview_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_camerata-ui"))
}

// ── Chrome ────────────────────────────────────────────────────────────────────────────────

fn chrome_path() -> PathBuf {
    if let Ok(p) = std::env::var("CAMERATA_CHROME") {
        return PathBuf::from(p);
    }
    PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
}

// ── Small helpers ─────────────────────────────────────────────────────────────────────────

/// A free port on 127.0.0.1 (found by binding and letting go; the window for a race is tiny).
pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("an address")
        .port()
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
    })
}

/// GET `url` and parse the body as JSON.
pub fn get_json(url: &str) -> Value {
    runtime().block_on(async {
        let resp = reqwest::get(url).await.expect("the server answers");
        let status = resp.status();
        let text = resp.text().await.expect("a body");
        assert!(status.is_success(), "GET {url}: {status} {text}");
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("GET {url}: not JSON ({e}): {text}"))
    })
}

/// GET `url` as JSON, or `None` when it cannot be had in two seconds (no answer, an error status
/// or a body that is not JSON): for a failure message, which must never panic or hang while it
/// is being built. Only some click-through binaries use it (support.rs is shared).
#[allow(dead_code)]
pub fn try_get_json(url: &str) -> Option<Value> {
    runtime().block_on(async {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .ok()?;
        let resp = client.get(url).send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        serde_json::from_str(&resp.text().await.ok()?).ok()
    })
}

/// GET `url`, returning the status and the body text.
pub fn get_status(url: &str) -> (u16, String) {
    runtime().block_on(async {
        let resp = reqwest::get(url).await.expect("the server answers");
        let status = resp.status().as_u16();
        (status, resp.text().await.expect("a body"))
    })
}

/// POST JSON, returning the status and the body text.
pub fn post_json(url: &str, body: &Value) -> (u16, String) {
    runtime().block_on(async {
        let resp = reqwest::Client::new()
            .post(url)
            .json(body)
            .send()
            .await
            .expect("the server answers");
        let status = resp.status().as_u16();
        (status, resp.text().await.expect("a body"))
    })
}

// ── The request log (a proxy between the liveview build and the server) ───────────────────

/// One request the liveview build made of the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Req {
    pub method: String,
    /// Path and query, as sent.
    pub target: String,
}

impl Req {
    pub fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or("")
    }
}

type Log = Arc<Mutex<Vec<Req>>>;

/// A TCP proxy that forwards every byte both ways and records the request line of every
/// HTTP/1.1 request on the way up. It exists so a test can say "no request left but the queue
/// reload" about the wire, not about what the app says it did.
struct Proxy {
    port: u16,
    stop: Arc<AtomicBool>,
    /// Requests sent up whose response has not started to come back. Zero means the liveview
    /// build is not waiting on the server for anything.
    inflight: Arc<AtomicUsize>,
}

/// A read the proxy holds back before it reaches the server (and the log): the path it ends with
/// and how long to hold it. A test uses it to make a boot read land late on purpose.
type Hold = Option<(String, Duration)>;

/// The reads the app repeats on a timer while it is open (the usage meter, the connection and
/// notification watchers). They are logged like any other, but the proxy does not count them in
/// flight and [`Stack::settle`] does not wait for them to stop: they never do.
pub const BACKGROUND_POLLS: &[&str] = &[
    "/api/usage",
    "/api/health",
    "/api/integrations/health",
    "/api/notifications",
];

/// Whether `req` is one of the [`BACKGROUND_POLLS`].
pub fn is_background_poll(req: &Req) -> bool {
    BACKGROUND_POLLS.contains(&req.path())
}

impl Proxy {
    fn start(upstream_port: u16, log: Log, hold: Hold) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("the proxy binds");
        let port = listener.local_addr().expect("an address").port();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = stop.clone();
        let inflight = Arc::new(AtomicUsize::new(0));
        let inflight_all = inflight.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming() {
                if stop_flag.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(client) = conn else { continue };
                let Ok(upstream) = TcpStream::connect(("127.0.0.1", upstream_port)) else {
                    continue;
                };
                let (Ok(client_up), Ok(upstream_down)) = (client.try_clone(), upstream.try_clone())
                else {
                    continue;
                };
                let log = log.clone();
                let hold = hold.clone();
                // One request is in flight per connection at a time (no pipelining): `waiting`
                // is set when its head goes up and cleared by the first response bytes.
                let waiting = Arc::new(AtomicBool::new(false));
                let (waiting_up, inflight_up) = (waiting.clone(), inflight_all.clone());
                let inflight_down = inflight_all.clone();
                std::thread::spawn(move || {
                    pump_requests(client_up, upstream, &log, &hold, &waiting_up, &inflight_up);
                });
                std::thread::spawn(move || {
                    let (mut from, mut to) = (upstream_down, client);
                    let mut chunk = [0u8; 16 * 1024];
                    loop {
                        let n = match from.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        if waiting.swap(false, Ordering::SeqCst) {
                            inflight_down.fetch_sub(1, Ordering::SeqCst);
                        }
                        if to.write_all(&chunk[..n]).is_err() {
                            break;
                        }
                    }
                    if waiting.swap(false, Ordering::SeqCst) {
                        inflight_down.fetch_sub(1, Ordering::SeqCst);
                    }
                    let _ = to.shutdown(std::net::Shutdown::Both);
                });
            }
        });
        Self {
            port,
            stop,
            inflight,
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
    }
}

/// Copy client bytes to the server, logging each request head as it passes.
fn pump_requests(
    mut client: TcpStream,
    mut upstream: TcpStream,
    log: &Log,
    hold: &Hold,
    waiting: &AtomicBool,
    inflight: &AtomicUsize,
) {
    let mut buf: Vec<u8> = Vec::new();
    let mut body_left = 0usize;
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = match client.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        buf.extend_from_slice(&chunk[..n]);
        // Heads parsed out of this chunk: logged (and the chunk sent up) only after any hold.
        let mut heads: Vec<Req> = Vec::new();
        loop {
            if body_left > 0 {
                let take = body_left.min(buf.len());
                buf.drain(..take);
                body_left -= take;
                if body_left > 0 {
                    break;
                }
            }
            let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                break;
            };
            let head = String::from_utf8_lossy(&buf[..end]).into_owned();
            buf.drain(..end + 4);
            let mut lines = head.lines();
            let first = lines.next().unwrap_or_default();
            let mut parts = first.split_whitespace();
            let (method, target) = (
                parts.next().unwrap_or_default().to_string(),
                parts.next().unwrap_or_default().to_string(),
            );
            body_left = lines
                .filter_map(|l| l.split_once(':'))
                .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
                .and_then(|(_, v)| v.trim().parse().ok())
                .unwrap_or(0);
            heads.push(Req { method, target });
        }
        // A background poll is not waited on: its response clears nothing it did not set.
        let waited_on = heads.iter().any(|r| !is_background_poll(r));
        if waited_on && !waiting.swap(true, Ordering::SeqCst) {
            inflight.fetch_add(1, Ordering::SeqCst);
        }
        if let Some((ends_with, delay)) = hold {
            if heads.iter().any(|r| r.path().ends_with(ends_with.as_str())) {
                std::thread::sleep(*delay);
            }
        }
        // Logged before the bytes go up, so a response can never beat its own log entry.
        log.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(heads);
        if upstream.write_all(&chunk[..n]).is_err() {
            break;
        }
    }
    let _ = upstream.shutdown(std::net::Shutdown::Both);
}

// ── Seeds ─────────────────────────────────────────────────────────────────────────────────

/// A seeded project: the `camerata seed-review` variant it starts from, and what it sets up on top
/// once the server is up, through the server's own routes as the app would. Every name in a seed is
/// made up, and a value shaped like a secret is built when the test runs ([`made_up_secret`]).
///
/// A story adds its own seed in its own file, and nothing here changes:
///
/// ```ignore
/// #[allow(non_upper_case_globals)]
/// impl Seed {
///     /// The base project with the agent pack's sample linked beside its repository.
///     pub const Pack: Seed = Seed::variant("base").then(link_the_pack_sample);
/// }
///
/// fn link_the_pack_sample(project: &SeededProject) {
///     project.link_repo("acme/agent-pack-sample", &[("README.md", "# A sample\n")]);
/// }
/// ```
///
/// A story that needs a new kind of seeded data adds a `--variant` to `camerata seed-review` and
/// names it in [`Seed::variant`]: the harness passes the name through.
#[derive(Clone, Copy)]
pub struct Seed {
    variant: &'static str,
    setup: Option<fn(&SeededProject)>,
}

// The seeds are named like the variants they were before a story could add its own.
#[allow(non_upper_case_globals)]
impl Seed {
    /// One inspection and the reviewer's work on it: seven held rows.
    pub const Base: Self = Self::variant("base");
    /// The base project with every held row released: the export button shows.
    pub const Clean: Self = Self::variant("clean");
    /// A second inspection after the code moved: stale records, a moved row, a new site.
    pub const Moved: Self = Self::variant("moved");
    /// The base project, ready for an inspection started by a click ([`ready_to_inspect`]).
    pub const Inspect: Self = Self::variant("base").then(ready_to_inspect);

    /// The project `camerata seed-review --variant <name>` writes, as it is.
    pub const fn variant(name: &'static str) -> Self {
        Self {
            variant: name,
            setup: None,
        }
    }

    /// The same, with `setup` run once the server is up and before the page opens.
    pub const fn then(self, setup: fn(&SeededProject)) -> Self {
        Self {
            variant: self.variant,
            setup: Some(setup),
        }
    }
}

/// The seeded project, as a seed's setup sees it.
// The API a story's seed is written against: not every field and helper has a story using it yet.
#[allow(dead_code)]
pub struct SeededProject<'a> {
    /// The server's address (`http://127.0.0.1:PORT`).
    pub server: &'a str,
    /// `http://127.0.0.1:PORT/api/projects/ID`.
    pub api: &'a str,
    pub project: &'a str,
    /// The test's data folder: the seed's stores are under `seed/camerata`, and a clone made by
    /// [`SeededProject::link_repo`] goes under `clone`.
    pub data: &'a Path,
    /// The git clone of the project's repository the seed wrote and linked.
    pub clone: &'a Path,
    /// Whether the server is this process (the whole-app mount) rather than `camerata-server` as a
    /// process. Only this process has the test rig's dead API address (#887): the server binary is
    /// a plain build, without the `test-support` feature.
    pub in_process: bool,
}

#[allow(dead_code)]
impl SeededProject<'_> {
    /// POST `body` to `path` (`/api/...`) on the server, which must answer 200. Its JSON body.
    pub fn post(&self, path: &str, body: &Value) -> Value {
        // #887: a made-up Anthropic key is safe only where a call that got past the recorded
        // judgments goes to the dead API address, which the server as a process does not have.
        assert!(
            self.in_process || !path.starts_with("/api/credentials/anthropic"),
            "a seed saves an Anthropic key ({path}) on the review mount, whose server is a plain \
             build that would send it to the real API: open this seed with `Stack::open_app`"
        );
        let (status, text) = post_json(&format!("{}{path}", self.server), body);
        assert_eq!(status, 200, "the seed's POST {path} failed: {text}");
        serde_json::from_str(&text).unwrap_or(Value::Null)
    }

    /// Make a real git clone of `repo` with `files` and link the project's repo to it (see
    /// [`Stack::link_repo`]).
    pub fn link_repo(&self, repo: &str, files: &[(&str, &str)]) -> PathBuf {
        link_repo(self.api, self.data, repo, files)
    }
}

/// Set the seeded project up the way an inspection started in the app needs it: the API backend,
/// a made-up Anthropic key saved in the app, and the maintainer's own engagement (so Start asks
/// for no spend limit). Its repository is already linked: the base seed writes a real git clone of
/// `acme/portal` under the data folder and records it as the checkout. In a whole-app stack the
/// recorded judgments answer every model pass, so the key is never sent anywhere.
pub fn ready_to_inspect(project: &SeededProject) {
    let id = project.project;
    let saved = project.post(
        "/api/credentials/anthropic_api_key",
        &json!({ "value": made_up_secret(&["sk", "ant", "test"]) }),
    );
    assert_eq!(saved["ok"], true, "{saved}");
    project.post(
        &format!("/api/projects/{id}/backend"),
        &json!({ "backend": "api" }),
    );
    project.post(
        &format!("/api/projects/{id}/client-engagement"),
        &json!({ "client_engagement": false }),
    );
}

/// A value shaped like a secret, `<prefix parts joined by '-'>-<32 hex digits>`, made up when the
/// test runs, so the source never holds a literal that looks like a real key.
pub fn made_up_secret(prefix: &[&str]) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mixed = nanos ^ (u128::from(std::process::id()) << 64);
    format!("{}-{mixed:032x}", prefix.join("-"))
}

// ── Screens ───────────────────────────────────────────────────────────────────────────────

/// A screen of the whole app, as a test reaches it: the nav tab that opens it, what it shows once it
/// is there, and the reads it makes when it opens. [`Stack::open_screen`] clicks the tab, waits for
/// what it shows and then for every boot read to land (see [`Stack::settle`]), so the test's next
/// click or request mark never races the screen's first reads (#747).
///
/// A story adds the screen it builds in its own file, once the screen has its `CockpitView` and
/// nav tab (the whole-app mount serves every tab the cockpit has):
///
/// ```ignore
/// pub const AGENT_PACK: Screen = Screen {
///     tab: "Agent Pack",
///     shows: (".agent-pack-head", "Agent Pack"),
///     boot_reads: &["/agent-pack"],
/// };
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Screen {
    /// The text of its `.cockpit-nav-tab`, exactly.
    pub tab: &'static str,
    /// A selector, and a text an element it matches contains, that the screen shows once it is
    /// there.
    pub shows: (&'static str, &'static str),
    /// The reads the screen makes when it opens, as the end of each one's path (`/review/tree`).
    pub boot_reads: &'static [&'static str],
}

/// The Projects home, where the whole app opens (and its `Projects` tab).
pub const PROJECTS_HOME: Screen = Screen {
    tab: "Projects",
    shows: (".project-gate .h1", "Your projects"),
    boot_reads: &["/api/projects"],
};

// ── The stack ─────────────────────────────────────────────────────────────────────────────

/// What the page serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mount {
    /// The review lanes of the seeded project (`--project`).
    Review,
    /// The whole app, from the Projects home (`--app`).
    App,
    /// The whole app, as `App`, with the server as a process of its own that the test can kill
    /// with SIGKILL (#1188, `app_process.rs`).
    AppProcess,
}

impl Mount {
    /// Whether this mounts the whole app, from the Projects home, on the test rig's server (the
    /// recorded judgments in scope, the dead API address): in this process or in its own.
    fn is_app(self) -> bool {
        matches!(self, Self::App | Self::AppProcess)
    }
}

/// The server a stack's liveview build reads through the proxy.
enum Server {
    /// `camerata-server`, as a process (the review lanes).
    Process(Killed),
    /// The router in this process, with the recorded judgments in scope (the whole app).
    InProcess(Box<AppServer>),
    /// The same server as a process of its own, started again from this test binary (#1188).
    Child(app_process::ProcessServer),
    /// The whole app's server, quit and not yet started again ([`Stack::quit_and_reopen_app`]).
    Stopped,
}

/// Tests share one machine and one Chrome install: run them one at a time.
pub(crate) fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What an app that ended leaves behind (#1188): the seeded data folder with the state folder beside it
/// (the saved runs, the draft), the project and its clone, and the harness's lock, held until the
/// app is opened again so no other test runs between the crash and the reopen.
#[allow(dead_code)]
pub struct Crashed {
    data: tempfile::TempDir,
    project: String,
    clone: PathBuf,
    mount: Mount,
    serial: MutexGuard<'static, ()>,
}

#[allow(dead_code)]
impl Crashed {
    /// The state folder the app wrote its runs under, as the end left it.
    pub fn state_dir(&self) -> PathBuf {
        self.data.path().join("state")
    }

    /// Open the app again over what the crash left: a new server, a new liveview build and a new
    /// Chrome on the same data and state folders, as a person who starts the app again.
    pub fn reopen(self) -> Stack {
        let mount = self.mount;
        Stack::open_over(Seed::Base, None, |_| {}, mount, Some(self))
    }
}

/// A fresh seeded server, the liveview build in front of it and a Chrome tab on the page.
pub struct Stack {
    /// The seeded data folder (kept until the stack drops).
    pub data: tempfile::TempDir,
    /// The server, directly (for the test's own reads: what the server holds is the truth).
    pub server: String,
    /// `http://127.0.0.1:PORT/api/projects/ID`.
    pub api: String,
    pub project: String,
    /// The git clone of the project's repository the seed wrote and linked (`acme/portal`).
    pub clone: PathBuf,
    /// The liveview build's own address.
    pub page: String,
    mount: Mount,
    /// What the liveview build asked of the server, oldest first.
    log: Log,
    pub tab: Arc<Tab>,
    // Drop order matters: the tab and browser first, then the processes and the proxy. The
    // watchdog goes last, once everything it watches is gone.
    _browser: Browser,
    _liveview: Killed,
    _proxy: Proxy,
    _server: Server,
    _watchdog: Killed,
    _logs: tempfile::TempDir,
    /// The folder the processes start in: it lives as long as they do.
    _work: tempfile::TempDir,
    _serial: MutexGuard<'static, ()>,
}

impl Stack {
    /// Close every open undo window: the undo clock jumps past the five seconds. Until a test calls
    /// this, no window closes, however slow the machine is.
    pub fn close_undo_windows(&self) {
        let file = self._logs.path().join("undo-clock");
        let now: u64 = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        std::fs::write(&file, (now + 10_000).to_string()).expect("the undo clock file");
    }

    /// Kill the app the way a crash does (#1188): the server process gets SIGKILL, so no destructor
    /// runs and the run it was working on keeps its lock file, its open segment and its status
    /// exactly as the kill left them. Then the page, the liveview build and the proxy go too, and
    /// the data and state folders stay as they are. Only a stack whose server is a process of its
    /// own can end ([`Stack::open_app_process`]).
    #[allow(dead_code)]
    pub fn crash(self) -> Crashed {
        self.end(false)
    }

    /// Close the app the way an operator does: the server process ends on its own with a success
    /// status, the page and the rest go, and the data and state folders stay. What a run left is
    /// what it wrote before, with nothing killed in the middle (after a **Stop inspection**).
    #[allow(dead_code)]
    pub fn close(self) -> Crashed {
        self.end(true)
    }

    fn end(self, clean: bool) -> Crashed {
        let Stack {
            data,
            project,
            clone,
            mount,
            tab,
            _browser,
            _liveview,
            _proxy,
            _server,
            _watchdog,
            _serial,
            ..
        } = self;
        match _server {
            Server::Child(server) if clean => server.quit(),
            Server::Child(server) => server.sigkill(),
            Server::InProcess(_) | Server::Process(_) | Server::Stopped => panic!(
                "only a stack whose server is a process of its own can end \
                 (Stack::open_app_process)"
            ),
        }
        drop(tab);
        drop(_browser);
        drop(_liveview);
        drop(_proxy);
        drop(_watchdog);
        Crashed {
            data,
            project,
            clone,
            mount,
            serial: _serial,
        }
    }

    /// Seed `seed` into a fresh folder, start the server and the liveview build of the review
    /// lanes, and open the page in a new Chrome. Waits until the review shell has drawn its lane
    /// tabs and its first reads have landed.
    pub fn open(seed: Seed) -> Self {
        Self::open_with(seed, None, |_| {}, Mount::Review)
    }

    /// Seed `seed` into a fresh folder, start the server in this process with the zero-token
    /// judgments in scope and the liveview build of the whole app, and open the page in a new
    /// Chrome. Waits until the Projects home has drawn and its first reads have landed.
    pub fn open_app(seed: Seed) -> Self {
        Self::open_with(seed, None, |_| {}, Mount::App)
    }

    /// [`Self::open_app`] with the server as a process of its own (the test binary started again,
    /// `app_process.rs`), which [`Self::crash`] kills with SIGKILL. The binary defines the entry
    /// test [`app_process::ENTRY`].
    #[allow(dead_code)]
    pub fn open_app_process(seed: Seed) -> Self {
        Self::open_with(seed, None, |_| {}, Mount::AppProcess)
    }

    /// [`Self::open_app`], with `prepare` run over the seeded data folder before the server starts:
    /// for a store state the app's own routes refuse to make now, such as a local folder saved
    /// before a rule existed (#834).
    #[allow(dead_code)]
    pub fn open_app_with(seed: Seed, prepare: impl FnOnce(&Path)) -> Self {
        Self::open_with(seed, None, prepare, Mount::App)
    }

    /// The same as [`Self::open`], with the proxy holding every read whose path ends with
    /// `ends_with` for `delay` before it reaches the server. It makes a boot read land late on
    /// purpose, so a test can show that [`Self::open`] still waits for it.
    pub fn open_holding(seed: Seed, ends_with: &str, delay: Duration) -> Self {
        Self::open_with(
            seed,
            Some((ends_with.to_string(), delay)),
            |_| {},
            Mount::Review,
        )
    }

    /// The same, with the seeded project's inspections recording no commit: the inspection read
    /// a folder with no git history, so the app reads the working tree of whatever clone is
    /// linked. (With a commit recorded it reads that commit, and a changed file shows nothing.)
    pub fn open_without_commit(seed: Seed) -> Self {
        Self::open_with(
            seed,
            None,
            |data_dir| {
                fn clear(v: &mut Value) {
                    match v {
                        Value::Object(o) => {
                            if o.contains_key("repo") && o.contains_key("sha") {
                                o.insert("sha".to_string(), Value::Null);
                            }
                            o.values_mut().for_each(clear);
                        }
                        Value::Array(a) => a.iter_mut().for_each(clear),
                        _ => {}
                    }
                }
                let dir = data_dir.join("camerata/inspections");
                for entry in std::fs::read_dir(&dir).expect("the inspections folder") {
                    let path = entry.expect("an entry").path();
                    // The store also keeps folders here (rule-snapshots/, #560); only the saved
                    // inspection files carry a commit to clear.
                    if path.is_dir() {
                        continue;
                    }
                    let mut json: Value =
                        serde_json::from_str(&std::fs::read_to_string(&path).expect("readable"))
                            .expect("json");
                    clear(&mut json);
                    std::fs::write(&path, json.to_string()).expect("writable");
                }
            },
            Mount::Review,
        )
    }

    fn open_with(seed: Seed, hold: Hold, prepare: impl FnOnce(&Path), mount: Mount) -> Self {
        Self::open_over(seed, hold, prepare, mount, None)
    }

    /// [`Self::open_with`], or, with `again`, the app opened a second time over the folders a
    /// crashed stack left behind (#1188): nothing is seeded, prepared or set up again, and the
    /// server reads the state the crash left.
    fn open_over(
        seed: Seed,
        hold: Hold,
        prepare: impl FnOnce(&Path),
        mount: Mount,
        again: Option<Crashed>,
    ) -> Self {
        let reopened = again.is_some();
        let (serial, data, left) = match again {
            Some(c) => (c.serial, c.data, Some((c.project, c.clone))),
            None => (serial(), tempfile::tempdir().expect("a data folder"), None),
        };
        let (camerata, server_bin) = binaries();
        let work = tempfile::tempdir().expect("a work folder");
        let logs = tempfile::tempdir().expect("a log folder");
        let data_dir = data.path().join("seed");
        let state_dir = data.path().join("state");

        let (project, clone) = match left {
            Some(left) => left,
            None => {
                let seeded = Command::new(camerata)
                    // No test downloads (#587): every Camerata binary a test starts runs offline.
                    .env("CAMERATA_OFFLINE", "1")
                    .args(["seed-review"])
                    .arg(fixture_dir())
                    .arg("--data-dir")
                    .arg(&data_dir)
                    .args(["--variant", seed.variant])
                    .current_dir(work.path())
                    .env("CAMERATA_NO_KEYCHAIN", "1")
                    // Every spawned binary gets a temp state folder: it never resolves (or moves) the
                    // real state folders of the machine running the tests (issue 342).
                    .env("CAMERATA_STATE_DIR", &state_dir)
                    .output()
                    .expect("the seed command runs");
                let stdout = String::from_utf8_lossy(&seeded.stdout).into_owned();
                assert!(
                    seeded.status.success(),
                    "seed-review failed: {stdout}{}",
                    String::from_utf8_lossy(&seeded.stderr)
                );
                let project = stdout
                    .split("Seeded project ")
                    .nth(1)
                    .and_then(|s| s.split_whitespace().next())
                    .expect("the seed names the project")
                    .to_string();
                let clone = PathBuf::from(
                    stdout
                        .split("code: a git repo at ")
                        .nth(1)
                        .and_then(|s| s.split(" (the commit").next())
                        .expect("the seed names its clone"),
                );

                prepare(&data_dir);
                (project, clone)
            }
        };

        let (server_guard, server_port) = match mount {
            Mount::Review => {
                let (child, port) =
                    start_server_process(server_bin, &data, &state_dir, &work, &logs);
                (Server::Process(child), port)
            }
            Mount::App => {
                let server = AppServer::start(&data_dir, &state_dir);
                let port = server.port;
                (Server::InProcess(Box::new(server)), port)
            }
            Mount::AppProcess => {
                let server =
                    app_process::ProcessServer::start(data.path(), logs.path(), app_process::ENTRY);
                let port = server.port;
                (Server::Child(server), port)
            }
        };
        let server = format!("http://127.0.0.1:{server_port}");
        wait_until(PATIENCE, || {
            std::net::TcpStream::connect(("127.0.0.1", server_port)).is_ok()
                && reqwest_ok(&format!("{server}/api/health"))
        })
        .unwrap_or_else(|()| {
            panic!(
                "the server did not come up:\n{}",
                read_log(logs.path(), "server.log")
            )
        });
        let api = format!("{server}/api/projects/{project}");
        // A reopened app has its seed's state already: setup would write it a second time. The one
        // thing a restart loses is the key: a whole-app server keeps its credentials in this
        // process's memory (no keychain under CAMERATA_NO_KEYCHAIN), and a real app's keychain
        // keeps them, so the made-up key the seed saved is saved again before the page opens.
        if reopened && mount.is_app() {
            let (status, body) = post_json(
                &format!("{server}/api/credentials/anthropic_api_key"),
                &json!({ "value": made_up_secret(&["sk", "ant", "test"]) }),
            );
            assert_eq!(
                status, 200,
                "saving the key again after the restart: {body}"
            );
        }
        if let Some(setup) = seed.setup.filter(|_| !reopened) {
            setup(&SeededProject {
                server: &server,
                api: &api,
                project: &project,
                data: data.path(),
                clone: &clone,
                in_process: mount.is_app(),
            });
        }

        // The proxy, and the liveview build pointed at it.
        let log: Log = Arc::default();
        let proxy = Proxy::start(server_port, log.clone(), hold);
        let lv_log = File::create(logs.path().join("liveview.log")).expect("a log file");
        let lv_err = File::create(logs.path().join("liveview.err")).expect("a log file");
        let mut liveview = camerata_test_env::offline_command(liveview_binary());
        match mount {
            Mount::Review => {
                liveview.args(["liveview", "--project", &project, "--port", "0"]);
            }
            Mount::App | Mount::AppProcess => {
                // The app's build guard compares the server's data folder with its own.
                liveview
                    .args(["liveview", "--app", "--port", "0"])
                    .env("CAMERATA_DATA_DIR", &data_dir);
            }
        }
        // The undo windows read this manual clock, not the wall clock (#779): they stay open until
        // a test closes them with `close_undo_windows`.
        let undo_clock = logs.path().join("undo-clock");
        std::fs::write(&undo_clock, "0").expect("the undo clock file");
        let lv_child = liveview
            .env("CAMERATA_UNDO_CLOCK_FILE", &undo_clock)
            .env(
                "CAMERATA_BFF_URL",
                format!("http://127.0.0.1:{}", proxy.port),
            )
            .env("CAMERATA_NO_KEYCHAIN", "1")
            // The same state folder as the server, so the app's folder check agrees with it.
            .env("CAMERATA_STATE_DIR", &state_dir)
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("OPENROUTER_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .current_dir(work.path())
            .stdout(Stdio::from(lv_log))
            .stderr(Stdio::from(lv_err))
            .spawn()
            .expect("the liveview build starts");
        let lv_guard = Killed(lv_child);
        let mut page = String::new();
        wait_until(PATIENCE, || {
            let out = read_log(logs.path(), "liveview.log");
            match out.split("listening on ").nth(1) {
                Some(rest) if rest.contains('\n') => {
                    page = rest.lines().next().unwrap_or_default().trim().to_string();
                    true
                }
                _ => false,
            }
        })
        .unwrap_or_else(|()| {
            panic!(
                "the liveview build did not come up:\n{}{}",
                read_log(logs.path(), "liveview.log"),
                read_log(logs.path(), "liveview.err")
            )
        });

        // Chrome.
        let chrome = chrome_path();
        assert!(
            chrome.exists(),
            "Google Chrome is not at {} (set CAMERATA_CHROME to its binary). The click-through \
             tests never skip.",
            chrome.display()
        );
        let profile = logs.path().join("chrome-profile");
        let options = LaunchOptionsBuilder::default()
            .path(Some(chrome))
            .headless(true)
            .window_size(Some((1440, 1000)))
            .user_data_dir(Some(profile.clone()))
            .idle_browser_timeout(Duration::from_secs(300))
            .build()
            .expect("launch options");
        // The watchdog is up before Chrome is: if this process dies between the two, the
        // profile folder still names every Chrome process to kill.
        let mut pids = vec![lv_guard.0.id()];
        match &server_guard {
            Server::Process(child) => pids.push(child.0.id()),
            Server::Child(server) => pids.push(server.pid()),
            Server::InProcess(_) | Server::Stopped => {}
        }
        let early_watch = watchdog("click-through-watchdog", &pids, &profile);
        let browser = Browser::new(options).expect("Chrome starts");
        pids.extend(browser.get_process_id());
        let watch = watchdog("click-through-watchdog", &pids, &profile);
        drop(early_watch);
        let tab = browser.new_tab().expect("a tab");
        tab.set_default_timeout(PATIENCE);
        if let Some(rate) = cpu_slowdown() {
            tab.call_method(Emulation::SetCPUThrottlingRate { rate })
                .expect("Chrome slows the page's CPU");
        }

        let stack = Self {
            api,
            server,
            project,
            clone,
            page: page.clone(),
            mount,
            log,
            tab,
            data,
            _browser: browser,
            _liveview: lv_guard,
            _proxy: proxy,
            _server: server_guard,
            _watchdog: watch,
            _logs: logs,
            _work: work,
            _serial: serial,
        };
        stack.load_page();
        match &stack._server {
            Server::InProcess(server) => server.opened(),
            Server::Child(server) => server.opened(),
            Server::Process(_) | Server::Stopped => {}
        }
        stack
    }

    /// Navigate to the page, then wait until it has drawn its first screen (the review shell's
    /// lane tabs, or the Projects home) and has settled (see [`Self::settle`]).
    fn load_page(&self) {
        let before = self.mark();
        self.tab.navigate_to(&self.page).expect("the page loads");
        self.tab.wait_until_navigated().expect("the page loaded");
        self.install_helpers();
        match self.mount {
            Mount::Review => {
                self.wait_for("the lane tabs", "T.has('.triage-tab', 'Tree')");
                self.settle(before, &["/review/tree"]);
            }
            Mount::App | Mount::AppProcess => {
                self.wait_for_screen(&PROJECTS_HOME);
                self.settle(before, PROJECTS_HOME.boot_reads);
            }
        }
    }

    /// Wait until the page's first reads have returned and it has drawn them. The lane tabs draw
    /// before the tree read comes back, and a test that marks the request log (or clicks) right
    /// after open would otherwise count the boot read as its own, or have the tab it is clicking
    /// re-drawn under it. Settled means all of these held on three polls running:
    ///  - every one of `boot_reads` (the end of a path) made since `before` is in the log;
    ///  - no request is waiting on the server (the proxy counts them);
    ///  - the page shows none of its loading markers;
    ///  - the log did not grow between polls.
    ///
    /// Three polls, not one, because a response landing and the app's next read (a page of sites
    /// after the tree) are separated by a render with nothing in flight, so one quiet reading is
    /// not proof. No single signal says the page is done: the reads are made by the liveview build,
    /// not by the browser, so the proxy and the page's own markers are the two views we have.
    /// The app's [`BACKGROUND_POLLS`] are neither counted in flight nor waited out: they repeat
    /// for as long as the app is open.
    pub fn settle(&self, before: usize, boot_reads: &[&str]) {
        let start = Instant::now();
        let mut quiet = 0;
        let mut seen = usize::MAX;
        loop {
            let log = self.requests();
            let since = log.get(before..).unwrap_or_default();
            let landed = boot_reads
                .iter()
                .all(|end| since.iter().any(|r| r.path().ends_with(end)));
            let waited_on = log.iter().filter(|r| !is_background_poll(r)).count();
            let idle = self._proxy.inflight.load(Ordering::SeqCst) == 0
                && landed
                && !self.js_bool(&format!("T.has({}, '')", js_str(LOADING_MARKERS)));
            if idle && waited_on == seen {
                quiet += 1;
                if quiet >= 3 {
                    return;
                }
            } else {
                quiet = 0;
            }
            seen = waited_on;
            if start.elapsed() > PATIENCE {
                let missing: Vec<&&str> = boot_reads
                    .iter()
                    .filter(|end| !since.iter().any(|r| r.path().ends_with(**end)))
                    .collect();
                panic!(
                    "timed out waiting for the page's first reads to settle ({} requests so far; \
                     boot reads not seen: {missing:?}). The page said:\n{}\n--- liveview log ---\n{}",
                    log.len(),
                    self.page_text().chars().take(2500).collect::<String>(),
                    read_log(self._logs.path(), "liveview.err")
                );
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    // ── The whole app ──

    /// Wait until `screen` shows what it shows once it is there.
    pub fn wait_for_screen(&self, screen: &Screen) {
        self.wait_text(screen.shows.0, screen.shows.1);
    }

    /// Open the project named `name` from the Projects home with its **Open** button, and wait
    /// for the screen it lands on (`landing`) to show and settle.
    pub fn open_project(&self, name: &str, landing: &Screen) {
        let before = self.mark();
        self.click_in(".pg-card", name, "[data-test='open-project']");
        self.wait_for_screen(landing);
        self.settle(before, landing.boot_reads);
    }

    /// Click `screen`'s nav tab, then wait for the screen to show and settle. The screen must not
    /// be the one showing: a tab that is already open reads nothing again, so its boot reads never
    /// come.
    pub fn open_screen(&self, screen: &Screen) {
        let before = self.mark();
        self.click_marked(
            &format!("the {:?} tab", screen.tab),
            &format!("T.markExact('.cockpit-nav-tab', {})", js_str(screen.tab)),
            |_| {},
        );
        self.wait_for_screen(screen);
        self.settle(before, screen.boot_reads);
    }

    /// Create a project from the Projects home as a person does (#1193, step A2): type `name` into
    /// the "project name" field, press **Create & open**, and wait for the screen it lands on
    /// (`landing`) to show and settle. The Projects home must be showing.
    #[allow(dead_code)]
    pub fn create_project(&self, name: &str, landing: &Screen) {
        self.enter(".pg-create .addressee-input", name);
        let before = self.mark();
        self.click(".pg-create .btn-run", "Create & open");
        self.wait_for_screen(landing);
        self.settle(before, landing.boot_reads);
    }

    /// Add the seeded repository and propose rules, as a person does (#1193): browse to the
    /// repository's folder (the folder dialog answers with the seed's clone) and press **Propose
    /// rules**. The Inspection screen must be showing. The "This run" block comes up with the
    /// proposed rules.
    #[allow(dead_code)]
    pub fn propose_rules(&self) {
        self.script_platform(&json!({ "folders": [self.clone] }));
        self.click("[data-tour='repo-add']", "");
        self.wait_text(".onboard-repo-chip-name", "acme/portal");
        self.click(".onboard-cta", "Propose rules");
        self.wait_for(
            "the rules to be proposed",
            "T.has('[data-tour=\\'run-inspection\\']', 'Inspect code against selected rules')",
        );
    }

    /// Press **Inspect code against selected rules** and wait for the pre-flight to show its
    /// figures (#1193). The rules must be proposed ([`Self::propose_rules`]).
    #[allow(dead_code)]
    pub fn press_inspect(&self) {
        self.click(
            "[data-tour='run-inspection']",
            "Inspect code against selected rules",
        );
        self.wait_for(
            "the pre-flight to show its figures",
            "T.has('#inspection-preflight .preflight-figures', 'Spend limit')",
        );
    }

    /// [`Self::propose_rules`], then [`Self::press_inspect`]: the Inspection screen walked to its
    /// pre-flight, up to but not including the Start press.
    #[allow(dead_code)]
    pub fn open_preflight(&self) {
        self.propose_rules();
        self.press_inspect();
    }

    /// The pre-flight's figure lines, one per line of text (#1193).
    #[allow(dead_code)]
    pub fn preflight_figures(&self) -> Vec<String> {
        self.js_string(
            "T.all('#inspection-preflight .preflight-figures li').map(e => e.textContent.trim()).join('\\n')",
        )
        .lines()
        .map(str::to_string)
        .collect()
    }

    /// The dollars on the pre-flight's figure line that holds `prefix` (`Suggested spend limit: $`).
    #[allow(dead_code)]
    pub fn preflight_dollars(&self, prefix: &str) -> f64 {
        let line = self
            .preflight_figures()
            .into_iter()
            .find(|l| l.contains(prefix))
            .unwrap_or_else(|| panic!("no {prefix:?} line in the pre-flight"));
        line.split(prefix)
            .nth(1)
            .and_then(|rest| {
                rest.trim_start_matches('$')
                    .split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
                    .next()
                    .map(|n| n.replace(',', ""))
            })
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("no dollar figure on {line:?}"))
    }

    /// Record, frame by frame, every change in where the detail pane and its decision buttons are
    /// (idempotent), so a press the guard stops can say what moved the page under it (#1193).
    #[allow(dead_code)]
    pub fn install_layout_probe(&self) {
        self.js(LAYOUT_PROBE_JS);
    }

    /// What [`Self::install_layout_probe`] saw, one line per change.
    fn layout_timeline(&self) -> String {
        self.js_string("(window.__layout || ['no layout probe was installed']).join(' | ')")
    }

    /// Start counting the app's follow-the-cursor scrolls in `window.__followed` (idempotent).
    #[allow(dead_code)]
    pub fn install_follow_probe(&self) {
        self.js(FOLLOW_PROBE_JS);
    }

    /// Put the cursor on the tree row at `place` (`path:line`) and wait for its detail to show,
    /// for the page to have followed the cursor to the row and for the page to settle (#1193).
    ///
    /// The tree follows its cursor with `scrollIntoView` on the focused row, sent after the render
    /// that draws the pane and run two animation frames later. On a slow machine that scroll lands
    /// after the pane is drawn and moves the sticky pane under a pointer already aimed at its
    /// buttons (the press guard then stops the press: the page moved after the last check). The
    /// page's own follow is the real state change, so it is what is waited on: a probe counts the
    /// `scrollIntoView` calls made on a focused row, and the pane is pressed only once one has run
    /// since the click. The detail also draws its decision buttons first and the rest of the pane
    /// (what the place carries, what it duplicates) after, so the page is then let to settle.
    ///
    /// The tree's key hint under the list used to be taller while the tree held the focus, and the
    /// page draws that change after a round trip to the server: pressing a button on the pane took
    /// the focus off the tree and the pane then moved under the press (#1550). The hint now keeps
    /// one height, which `pane_holds_still` proves: it opens its row with
    /// [`Self::open_site_detail_holding_the_tree_focus`]. Here the focus is still taken off the
    /// tree first, by a press on a part of the pane that does nothing, and the hint is waited on
    /// until it has changed, so no redraw is on its way when a decision is pressed.
    #[allow(dead_code)]
    pub fn open_site_detail(&self, place: &str) {
        self.open_site_detail_holding_the_tree_focus(place);
        self.click(".site-detail .site-detail-where", "");
        self.wait_for(
            "the tree's key hint to say the keys are off",
            "T.count('.tree-keys') === 0 || T.has('.tree-keys', 'Keys are off')",
        );
    }

    /// [`Self::open_site_detail`] without the step that takes the focus off the tree: the tree
    /// still holds it when this returns.
    #[allow(dead_code)]
    pub fn open_site_detail_holding_the_tree_focus(&self, place: &str) {
        self.install_follow_probe();
        self.install_layout_probe();
        let before_follow = self.js("window.__followed").as_u64().unwrap_or(0);
        let before = self.mark();
        self.click(".site-row .col-loc", place);
        self.wait_for(
            "the detail pane",
            &format!(
                "T.has('.site-detail .site-detail-where', {})",
                js_str(place)
            ),
        );
        self.wait_for(
            "the page to follow the cursor to its row",
            &format!("window.__followed > {before_follow}"),
        );
        self.settle(before, &[]);
    }

    /// Type `value` into the first field matching `selector`, replacing what it held, and wait
    /// until the page shows the field holding it: the key presses reach the page after the call
    /// returns, so a press or a read made at once would see a half-typed or empty field (#1193).
    /// A caller that needs the page to have acted on the value waits for that effect (a button
    /// switched on, a line shown), not for a pause.
    #[allow(dead_code)]
    pub fn enter(&self, selector: &str, value: &str) {
        self.type_into(selector, "", value);
        self.wait_for(
            &format!("{selector} to hold {value:?}"),
            &format!(
                "document.querySelector({}).value === {}",
                js_str(selector),
                js_str(value)
            ),
        );
    }

    /// Clear the first field matching `selector` as a person does: focusing selects what it
    /// holds and Backspace removes it (typing nothing would send no key at all). Waits until the
    /// field is empty.
    #[allow(dead_code)]
    pub fn clear_field(&self, selector: &str) {
        self.wait_for(
            &format!("{selector} to take focus"),
            &format!("T.focus({}, '')", js_str(selector)),
        );
        self.key("Backspace");
        self.wait_for(
            &format!("{selector} to be empty"),
            &format!("document.querySelector({}).value === ''", js_str(selector)),
        );
    }

    /// Set the Spend limit field of the "This run" block to `limit` (blank clears it), as a person
    /// types it (#1193). The pre-flight must be closed.
    #[allow(dead_code)]
    pub fn set_spend_limit(&self, limit: &str) {
        if limit.is_empty() {
            self.clear_field("#inspection-spend-limit");
        } else {
            self.enter("#inspection-spend-limit", limit);
        }
    }

    /// Close the pre-flight (**Back**), set the Spend limit field to `limit` (blank clears it) and
    /// open the pre-flight again (#1193).
    #[allow(dead_code)]
    pub fn inspect_with_limit(&self, limit: &str) {
        self.click("#preflight-back", "Back");
        self.wait_for(
            "the pre-flight to close",
            "!document.querySelector('#inspection-preflight')",
        );
        self.set_spend_limit(limit);
        self.press_inspect();
    }

    /// Press **Start inspection** on the pre-flight and wait for the run to end on its results,
    /// with the actual cost the run's own meter recorded (#1193). The estimate before the run
    /// uses the same value class, so the wait reads the label: the estimate is on screen from the
    /// start and would not wait for the run at all.
    #[allow(dead_code)]
    pub fn start_and_finish(&self) {
        self.click("#preflight-start", "Start inspection");
        self.wait_for(
            "the run's actual cost on the results",
            "[...document.querySelectorAll('.audit-cost-label')].some(e => \
             e.textContent.trim() === 'Actual cost')",
        );
    }

    /// Start recording every toast the page shows, by its text, from now on. A toast leaves after
    /// a few seconds and a burst of others pushes it out sooner, so a test that must see one reads
    /// this record (see [`Self::toasts_seen`]) rather than racing the screen. The record is the
    /// page's own: a page load clears it, so call this again after a reload.
    #[allow(dead_code)]
    pub fn watch_toasts(&self) {
        self.js(
            r#"(() => {
              window.__toasts = [];
              const look = () => {
                for (const m of document.querySelectorAll('.toast-msg')) {
                  const t = (m.textContent || '').trim();
                  if (t && !window.__toasts.includes(t)) { window.__toasts.push(t); }
                }
              };
              new MutationObserver(look).observe(document.body, { subtree: true, childList: true, characterData: true });
              look();
              return true;
            })()"#,
        );
    }

    /// Every distinct toast text the page has shown since [`Self::watch_toasts`], oldest first.
    #[allow(dead_code)]
    pub fn toasts_seen(&self) -> Vec<String> {
        serde_json::from_str(&self.js_string("JSON.stringify(window.__toasts || [])"))
            .expect("the toast record is JSON")
    }

    /// Wait until a toast with `text` has been shown since [`Self::watch_toasts`], and say so.
    #[allow(dead_code)]
    pub fn wait_for_toast(&self, text: &str) {
        self.wait_for(
            &format!("the toast {text:?}"),
            &format!(
                "(window.__toasts || []).some(t => t.includes({}))",
                js_str(text)
            ),
        );
    }

    /// The in-process server of a whole-app stack: what the recorded judgments were asked.
    pub fn app_server(&self) -> &AppServer {
        match &self._server {
            Server::InProcess(server) => server,
            Server::Process(_) | Server::Child(_) | Server::Stopped => {
                panic!("only a whole-app stack (Stack::open_app) has one")
            }
        }
    }

    /// The server process of a stack opened with [`Self::open_app_process`]: the test's hand on
    /// the finder gate and the finder's counts.
    #[allow(dead_code)]
    pub fn app_process(&self) -> &app_process::ProcessServer {
        match &self._server {
            Server::Child(server) => server,
            Server::InProcess(_) | Server::Process(_) | Server::Stopped => {
                panic!("only a stack opened with Stack::open_app_process has one")
            }
        }
    }

    /// Quit the app and open it again (#1189): the server is dropped, with everything it held in
    /// memory, and started again over the same data and state folders on the same port, so the
    /// page's proxy still reaches it; the page is then loaded afresh and settles on the Projects
    /// home. What the app shows afterwards comes from what it saved.
    pub fn quit_and_reopen_app(&mut self) {
        let Server::InProcess(old) = std::mem::replace(&mut self._server, Server::Stopped) else {
            panic!("only a whole-app stack (Stack::open_app) can quit and reopen");
        };
        let port = old.port;
        // The old server's tasks and its environment go first: the new one sets its own.
        drop(old);
        let data_dir = self.data.path().join("seed");
        let state_dir = self.data.path().join("state");
        let server = AppServer::start_on(&data_dir, &state_dir, port);
        assert_eq!(server.port, port, "the app came back on the same port");
        server.opened();
        self._server = Server::InProcess(Box::new(server));
        self.load_page();
    }

    /// Draw the page in a window of `width` by `height` from now on, as a person who resizes the
    /// app's window would see it (#1550). Returns once the page has that width.
    #[allow(dead_code)]
    pub fn resize(&self, width: u32, height: u32) {
        self.tab
            .call_method(Emulation::SetDeviceMetricsOverride {
                width,
                height,
                device_scale_factor: 1.0,
                mobile: false,
                scale: None,
                screen_width: None,
                screen_height: None,
                position_x: None,
                position_y: None,
                dont_set_visible_size: None,
                screen_orientation: None,
                viewport: None,
                display_feature: None,
                device_posture: None,
            })
            .expect("Chrome resizes the page");
        self.wait_for(
            &format!("the page to be {width} wide"),
            &format!("window.innerWidth === {width}"),
        );
    }

    /// Load the page again, as a reviewer who reloads the app would: everything on screen is
    /// read from the server again.
    pub fn reload(&self) {
        self.load_page();
    }

    /// Load the page with `query` after its path (`inspection=<id>`, #790), the way a link that
    /// opens one inspection would, and install the helpers. The page's first reads are not
    /// awaited: the test waits on what it expects the page to show.
    pub fn load_page_with(&self, query: &str) {
        let url = format!("{}/?{query}", self.page.trim_end_matches('/'));
        self.tab.navigate_to(&url).expect("the page loads");
        self.tab.wait_until_navigated().expect("the page loaded");
        self.install_helpers();
    }

    /// The page's own helper functions (`T.*`), installed after every navigation.
    fn install_helpers(&self) {
        self.tab
            .evaluate(HELPERS_JS, false)
            .expect("the helpers install");
        self.tab
            .evaluate(PRESS_JS, false)
            .expect("the press helpers install");
    }

    // ── What the page says ──

    /// Evaluate JS and return its value.
    pub fn js(&self, expr: &str) -> Value {
        let obj = self
            .tab
            .evaluate(expr, true)
            .unwrap_or_else(|e| panic!("JS failed: {e}\n{expr}"));
        obj.value.unwrap_or(Value::Null)
    }

    pub fn js_bool(&self, expr: &str) -> bool {
        self.js(expr).as_bool().unwrap_or(false)
    }

    pub fn js_string(&self, expr: &str) -> String {
        match self.js(expr) {
            Value::String(s) => s,
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }

    /// The visible text of the first element matching `selector`.
    pub fn text(&self, selector: &str) -> String {
        self.js_string(&format!("T.text({})", js_str(selector)))
    }

    /// Everything on the page, as text (for failure messages).
    pub fn page_text(&self) -> String {
        self.js_string("document.body.innerText")
    }

    /// Wait until `expr` is true in the page. On timeout, panic with what the page said, so the
    /// failure reads as an assertion about the screen.
    pub fn wait_for(&self, what: &str, expr: &str) {
        self.wait_for_reporting(what, expr, |_| String::new());
    }

    /// [`Self::wait_for`], and on timeout the failure also carries what `report` says about the
    /// state the page cannot show (for example the server's view of a run). `report` runs once,
    /// only on the failing path, so a passing wait costs nothing more.
    pub fn wait_for_reporting(&self, what: &str, expr: &str, report: impl FnOnce(&Self) -> String) {
        let start = Instant::now();
        loop {
            if self.js_bool(expr) {
                return;
            }
            if start.elapsed() > PATIENCE {
                let text = self.page_text();
                let extra = report(self);
                panic!(
                    "timed out waiting for {what} ({expr}). The page said:\n{}\n--- liveview log ---\n{}{extra}",
                    text.chars().take(2500).collect::<String>(),
                    read_log(self._logs.path(), "liveview.err")
                );
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// Wait until `selector` has an element whose text contains `text`.
    pub fn wait_text(&self, selector: &str, text: &str) {
        self.wait_for(
            &format!("{text:?} in {selector}"),
            &format!("T.has({}, {})", js_str(selector), js_str(text)),
        );
    }

    // ── What the reviewer does ──

    /// A real mouse click on the first element matching `selector` whose text contains `text`
    /// (any element when `text` is empty). Waits for the element first. A node the app re-drew
    /// between the mark and the press is marked and clicked again (see [`Self::click_marked`]).
    pub fn click(&self, selector: &str, text: &str) {
        self.click_with(selector, text, |_| {});
    }

    /// [`Self::click`], running `between` on the first try after the element is found and before
    /// the press: the moment the app can re-draw it. For the test of the retry.
    pub fn click_with(&self, selector: &str, text: &str, between: impl FnOnce(&Self)) {
        self.click_marked(
            &format!("{selector} {text:?}"),
            &format!("T.mark({}, {})", js_str(selector), js_str(text)),
            between,
        );
    }

    /// A real click on `inner` inside the first `row` whose text contains `text`.
    pub fn click_in(&self, row: &str, text: &str, inner: &str) {
        self.click_marked(
            &format!("{inner} in {row} {text:?}"),
            &format!(
                "T.markIn({}, {}, {})",
                js_str(row),
                js_str(text),
                js_str(inner)
            ),
            |_| {},
        );
    }

    /// Mark the target with `mark_expr` (waiting for it to exist), aim at it and press it
    /// ([`Self::aim_and_press`], in `press.rs`).
    ///
    /// The press is never blind (#917). Before the pointer moves, and again once it is on the
    /// target, the page must hold still: the target's box, the point to press and what is on top
    /// there the same for three animation frames running, with the target on top. The press then
    /// goes out at that very point, and the page's guard stops any part of it that would still
    /// reach something else that acts before the app's listeners see it. A target something else
    /// covers is not pressed: once [`PATIENCE`] runs out the test fails, naming what covers it.
    ///
    /// The app can re-draw the target between the find and the press: Chrome then says the node is
    /// detached, or the page says neither it nor a copy of it in its place is there. Either way:
    /// mark again and retry, at most [`CLICK_RETRIES`] times, then panic with the first message and
    /// the last. A press that landed on something inert (the page moved between the press and its
    /// release) is pressed again the same way. A press that would reach something else that acts,
    /// and any other failure, panics at once.
    fn click_marked(&self, what: &str, mark_expr: &str, between: impl FnOnce(&Self)) {
        let mut between = Some(between);
        let mut first_failure: Option<String> = None;
        for attempt in 0..=CLICK_RETRIES {
            self.wait_for(&format!("{what} to click"), mark_expr);
            // Let the page answer the focus (if the mark gave one) before the press.
            std::thread::sleep(Duration::from_millis(120));
            // `retry` is judged on the browser's own error text, never on our prefix.
            let (failure, retry) = match self.tab.find_element("[data-t-click]") {
                Err(e) => {
                    let text = e.to_string();
                    let retry = text.contains("detached") || text.contains("No node");
                    (format!("the marked element is gone: {text}"), retry)
                }
                Ok(_) => {
                    if let Some(hook) = between.take() {
                        hook(self);
                    }
                    match self.aim_and_press(what) {
                        // The target had it (or the copy the app re-drew in its place, the same
                        // control in the same row, or a control holding the target): done, and
                        // never pressed again (a second press would export or start twice).
                        Ok(verdict) if verdict == "landed" => {
                            self.js("T.unmark()");
                            return;
                        }
                        // The guard stopped a part of the press that would have reached something
                        // else that acts: the app never saw it, but the page moved after the last
                        // check, so the test is no longer where it thinks it is.
                        Ok(verdict) if verdict.starts_with("blocked:") => panic!(
                            "the press on {what} would have landed on {}: the page moved under it \
                             after the last check, and the press was stopped before the app saw \
                             it, so the test cannot go on. How the detail pane and its decision \
                             buttons moved, in milliseconds from the first frame (left, top, \
                             width, height): {}",
                            &verdict["blocked:".len()..],
                            self.layout_timeline()
                        ),
                        // Something else that acts had it: the app may have acted on it.
                        Ok(verdict) if verdict.starts_with("stray:") => panic!(
                            "the press on {what} landed on {}: the app may have acted on it, so \
                             the test cannot go on",
                            &verdict["stray:".len()..]
                        ),
                        // The page moved between the press and its release and something inert
                        // had the click (or nothing did): the target never had it, so press again.
                        Ok(verdict) => (
                            format!(
                                "the press on {what} landed on {} instead",
                                verdict
                                    .strip_prefix("inert:")
                                    .unwrap_or("nothing (no click reached the page)")
                            ),
                            true,
                        ),
                        Err(Unpressed::Gone(text)) => (text, true),
                        Err(Unpressed::Refused(text)) => panic!("{text}"),
                    }
                }
            };
            let first = first_failure.get_or_insert_with(|| failure.clone());
            if !retry || attempt == CLICK_RETRIES {
                if *first == failure {
                    panic!("{first}");
                }
                panic!("{first}\n(last attempt, number {}: {failure})", attempt + 1);
            }
        }
    }

    /// Where the last press went ([`HELPERS_JS`]'s `T.verdict`): the press is dispatched by the
    /// time Chrome answers, but the page's listeners are read in a later call, so this waits up
    /// to [`PRESS_LANDS`] for a press to be recorded at all.
    fn press_verdict(&self) -> String {
        let start = Instant::now();
        loop {
            let verdict = self.js_string("T.verdict()");
            if verdict != "none" || start.elapsed() > PRESS_LANDS {
                return verdict;
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    }

    /// Press one key (a name from the US keyboard layout: `ArrowDown`, `Enter`, `a`, `Escape`).
    pub fn key(&self, key: &str) {
        self.tab
            .press_key(key)
            .unwrap_or_else(|e| panic!("pressing {key} failed: {e}"));
    }

    /// A real mouse press at the page point (`x`, `y`), with no scroll-into-view wait and no
    /// target check. After a real Esc key press headless Chrome stops producing frames, so the
    /// wait inside [`Self::click`] (which resolves on a frame) never returns; a bare press still
    /// lands. The caller says what is under the point (`elementFromPoint`) and what the press did.
    pub fn press_at(&self, x: f64, y: f64) {
        self.tab
            .click_point(headless_chrome::browser::tab::point::Point { x, y })
            .unwrap_or_else(|e| panic!("pressing at ({x}, {y}) failed: {e}"));
    }

    /// Press a key with Control held.
    pub fn ctrl_key(&self, key: &str) {
        self.tab
            .press_key_with_modifiers(key, Some(&[ModifierKey::Ctrl]))
            .unwrap_or_else(|e| panic!("pressing Ctrl+{key} failed: {e}"));
    }

    /// Focus the first element matching `selector` (that contains `text`) and type `value`
    /// into it, replacing what was there.
    pub fn type_into(&self, selector: &str, text: &str, value: &str) {
        self.wait_for(
            &format!("{selector} {text:?} to type into"),
            &format!("T.focus({}, {})", js_str(selector), js_str(text)),
        );
        self.tab
            .send_character(value)
            .unwrap_or_else(|e| panic!("typing into {selector} failed: {e}"));
    }

    // ── What the shell says ──

    /// The progress strip's numbers, as the person sees them, and the Held count.
    pub fn strip(&self) -> Strip {
        Strip::parse(&self.text(".review-strip"))
    }

    /// Wait for the strip to read `expected`, then say so: the end of every test.
    pub fn assert_shell_counts(&self, expected: &Strip) {
        let start = Instant::now();
        loop {
            let seen = self.strip();
            if &seen == expected {
                break;
            }
            if start.elapsed() > PATIENCE {
                panic!(
                    "the strip reads {seen:?}, expected {expected:?}\nstrip text: {:?}",
                    self.text(".review-strip")
                );
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        // And the server agrees with the screen: the strip is the server's counts, not a copy
        // of a stale read.
        let truth = Strip::of_server(&get_json(&format!("{}/review", self.api)));
        assert_eq!(
            &truth, expected,
            "the server's counts disagree with the strip"
        );
    }

    /// Every request the liveview build made of the server so far.
    pub fn requests(&self) -> Vec<Req> {
        self.log
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// How many requests have been made (a mark to pass to [`Self::requests_since`]).
    pub fn mark(&self) -> usize {
        self.requests().len()
    }

    pub fn requests_since(&self, mark: usize) -> Vec<Req> {
        self.requests().split_off(mark)
    }

    /// What the server's own files hold, as one string per file (the decisions file, the edits).
    pub fn store(&self, name: &str) -> Value {
        let path = self.store_path(name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{} is not JSON: {e}", path.display()))
    }

    /// [`Self::store`], or `None` when the file is missing or not JSON: for a failure message,
    /// which must not panic again while it is being built. Only some binaries use it.
    #[allow(dead_code)]
    pub fn try_store(&self, name: &str) -> Option<Value> {
        let text = std::fs::read_to_string(self.store_path(name)).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Where the seeded data folder keeps the store `name` for this project.
    fn store_path(&self, name: &str) -> PathBuf {
        self.data
            .path()
            .join("seed/camerata")
            .join(name)
            .join(format!("{}.json", self.project))
    }

    /// A hash-like fingerprint of every file in the server's data folder, to prove a gesture
    /// wrote nothing.
    pub fn data_fingerprint(&self) -> BTreeMap<String, Vec<u8>> {
        fn walk(root: &Path, at: &Path, out: &mut BTreeMap<String, Vec<u8>>) {
            let Ok(entries) = std::fs::read_dir(at) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else if path.extension().is_some_and(|e| e == "json") {
                    let rel = path
                        .strip_prefix(root)
                        .unwrap_or(&path)
                        .display()
                        .to_string();
                    out.insert(rel, std::fs::read(&path).unwrap_or_default());
                }
            }
        }
        let mut out = BTreeMap::new();
        let root = self.data.path().join("seed");
        walk(&root, &root, &mut out);
        out
    }

    /// Make a real git clone of `repo` (`owner/name`) with `files`, on disk under the data folder,
    /// and link the project's repo to it, so the app can read code at a line. Returns the clone's
    /// folder.
    pub fn link_repo(&self, repo: &str, files: &[(&str, &str)]) -> PathBuf {
        link_repo(&self.api, self.data.path(), repo, files)
    }

    /// The rows the release gate refuses, as the server lists them (held and merged without a
    /// decision).
    pub fn gate_held(&self) -> Vec<Value> {
        let gate = get_json(&format!("{}/review/export-gate", self.api));
        ["held", "merged_without_decision"]
            .iter()
            .flat_map(|k| gate[*k].as_array().cloned().unwrap_or_default())
            .collect()
    }

    /// The seeded server made no model call: its usage meter is still at zero. In a whole-app
    /// stack, also no model provider was asked anything once the stack had opened: a call that went
    /// around the recorded judgments is refused at the harness's proxy, so it never reaches the
    /// meter, and the proxy is where it shows.
    pub fn assert_no_model_calls(&self) {
        // The usage meter counts the replies of the finder and of the batch rows (#197), and in a
        // whole-app stack the recorded judgments give those. Each recorded answer is exactly one
        // call on the meter, so the count stays exact: one more is a real call.
        let recorded = match &self._server {
            Server::InProcess(s) => {
                s.finder.turns.load(std::sync::atomic::Ordering::SeqCst)
                    + s.batches
                        .accepted
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .len()
            }
            Server::Child(s) => s.recorded_answers(),
            Server::Process(_) | Server::Stopped => 0,
        };
        let usage = get_json(&format!("{}/api/usage", self.server));
        assert_eq!(
            usage["calls"],
            json!(recorded),
            "the usage meter counts a call that no recorded answer gave, so a model was called \
             ({recorded} recorded answers): {usage}"
        );
        if recorded == 0 {
            assert_eq!(
                usage["input_tokens"],
                json!(0),
                "tokens were spent: {usage}"
            );
        }
        let connections = match &self._server {
            Server::InProcess(server) => Some(server.provider_connections()),
            Server::Child(server) => Some(server.model_calls()),
            Server::Process(_) | Server::Stopped => None,
        };
        if let Some((after_open, during_seed)) = connections {
            assert!(
                after_open.is_empty(),
                "a model provider was asked for something after the stack opened: {after_open:?} \
                 (during the seed: {during_seed:?})"
            );
        }
    }

    /// The platform's record of what the app asked of the OS, oldest first.
    pub fn platform_calls(&self) -> Vec<Value> {
        match get_json(&format!("{}/__platform/calls", self.page)) {
            Value::Array(a) => a,
            other => panic!("the call log is not a list: {other}"),
        }
    }

    /// Wait for the first platform call named `call` after the first `after` calls, and return
    /// it. The call log keeps what the app asked; a toast saying the same leaves after a few
    /// seconds, so a loaded machine can look for it too late.
    pub fn wait_for_platform_call(&self, what: &str, after: usize, call: &str) -> Value {
        let start = Instant::now();
        loop {
            let calls = self.platform_calls();
            if let Some(found) = calls.iter().skip(after).find(|c| c["call"] == call) {
                return found.clone();
            }
            if start.elapsed() > PATIENCE {
                panic!(
                    "timed out waiting for {what} (a {call} call after the first {after}). \
                     The calls: {calls:?}. The page said:\n{}\n--- liveview log ---\n{}",
                    self.page_text().chars().take(2500).collect::<String>(),
                    read_log(self._logs.path(), "liveview.err")
                );
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Script the answers to the next dialogs and copies.
    pub fn script_platform(&self, script: &Value) {
        let (status, body) = post_json(&format!("{}/__platform/script", self.page), script);
        assert_eq!(status, 204, "scripting the platform failed: {body}");
    }
}

/// Make a real git clone of `repo` (`owner/name`) with `files` under `data/clone`, and link the
/// project at `api` to it. Returns the clone's folder.
fn link_repo(api: &str, data: &Path, repo: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = data.join("clone").join(repo.replace('/', "-"));
    std::fs::create_dir_all(&dir).expect("a clone folder");
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(camerata_server::test_git::DETERMINISTIC_GIT)
            .args(args)
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("git runs");
        assert!(
            out.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q"]);
    git(&[
        "remote",
        "add",
        "origin",
        &format!("https://github.com/{repo}.git"),
    ]);
    for (path, text) in files {
        let full = dir.join(path);
        std::fs::create_dir_all(full.parent().expect("a parent")).expect("a folder");
        std::fs::write(&full, text).expect("a file");
    }
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "commit",
        "-q",
        "-m",
        "the clone the click-through test reads",
    ]);
    let enc = repo.replace('/', "%2F");
    let (status, body) = post_json(&format!("{api}/repos/{enc}/link"), &json!({ "path": dir }));
    assert_eq!(status, 200, "linking {repo} failed: {body}");
    dir
}

/// Start `camerata-server` as a process on a free port, over the seeded data folder: no model
/// credentials, no keychain. Offline over a tooling folder seeded with the pinned tools (#587): its
/// PDF export runs the pinned Typst there, never one on PATH, and nothing is downloaded.
fn start_server_process(
    server_bin: &Path,
    data: &tempfile::TempDir,
    state_dir: &Path,
    work: &tempfile::TempDir,
    logs: &tempfile::TempDir,
) -> (Killed, u16) {
    let data_dir = data.path().join("seed");
    let tooling = data.path().join("tooling");
    {
        let tooling = tooling.clone();
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().expect("a runtime").block_on(
                camerata_server::pinned_tools::fixtures::seed_fakes_under_the_real_pins(&tooling),
            );
        })
        .join()
        .expect("the tooling folder is seeded");
    }
    let server_port = free_port();
    let server_log = File::create(logs.path().join("server.log")).expect("a log file");
    let server_child = Command::new(server_bin)
        .env("CAMERATA_OFFLINE", "1")
        .env("CAMERATA_TOOLING_DIR", &tooling)
        .env("CAMERATA_NO_KEYCHAIN", "1")
        .env("CAMERATA_DATA_DIR", &data_dir)
        .env("CAMERATA_STATE_DIR", state_dir)
        .env("CAMERATA_SERVER_ADDR", format!("127.0.0.1:{server_port}"))
        .env_remove("ANTHROPIC_API_KEY")
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("OPENAI_API_KEY")
        .current_dir(work.path())
        .stdout(Stdio::from(server_log.try_clone().expect("a log handle")))
        .stderr(Stdio::from(server_log))
        .spawn()
        .expect("the server starts");
    (Killed(server_child), server_port)
}

fn reqwest_ok(url: &str) -> bool {
    runtime().block_on(async {
        reqwest::get(url)
            .await
            .is_ok_and(|r| r.status().is_success())
    })
}

fn read_log(dir: &Path, name: &str) -> String {
    std::fs::read_to_string(dir.join(name)).unwrap_or_default()
}

fn wait_until(limit: Duration, mut done: impl FnMut() -> bool) -> Result<(), ()> {
    let start = Instant::now();
    while start.elapsed() < limit {
        if done() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(())
}

/// A string as a JS literal.
pub fn js_str(s: &str) -> String {
    serde_json::to_string(s).expect("a string encodes")
}

// ── The shell counts ──────────────────────────────────────────────────────────────────────

/// The progress strip's numbers: `Undecided 15 of 31 . Confirmed 11 . Ignored 1 . FP 2 .
/// Tech debt 1 . Merged 1 . Held 5`. A term the strip leaves out is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Strip {
    pub unresolved: usize,
    pub total: usize,
    pub confirmed: usize,
    pub ignored: usize,
    pub false_positive: usize,
    pub tech_debt: usize,
    pub merged: usize,
    pub held: usize,
}

impl Strip {
    /// Read the strip's text.
    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        let flat = text.replace('\n', " ");
        for term in flat.split('\u{b7}').map(str::trim) {
            let words: Vec<&str> = term.split_whitespace().collect();
            let num = |w: &str| w.replace(',', "").parse::<usize>().unwrap_or(0);
            match words.as_slice() {
                ["Undecided", n, "of", total] => {
                    s.unresolved = num(n);
                    s.total = num(total);
                }
                ["Confirmed", n] => s.confirmed = num(n),
                ["Ignored", n] => s.ignored = num(n),
                ["FP", n] => s.false_positive = num(n),
                ["Tech", "debt", n] => s.tech_debt = num(n),
                ["Merged", n] => s.merged = num(n),
                ["Held", n] => s.held = num(n),
                _ => {}
            }
        }
        s
    }

    /// One site moves from the bucket it was in (`None` is undecided) to `to`.
    pub fn shift(&mut self, from: Option<&str>, to: &str) {
        if from == Some(to) {
            return;
        }
        *self.bucket(from.unwrap_or("")) -= 1;
        *self.bucket(to) += 1;
    }

    /// One site moves to Confirmed.
    pub fn shift_to_confirmed(&mut self, from: Option<&str>) {
        self.shift(from, "confirmed");
    }

    fn bucket(&mut self, state: &str) -> &mut usize {
        match state {
            "" => &mut self.unresolved,
            "confirmed" => &mut self.confirmed,
            "false_positive" => &mut self.false_positive,
            "tech_debt_later" => &mut self.tech_debt,
            "ignored" => &mut self.ignored,
            "merged" => &mut self.merged,
            other => panic!("no bucket for {other}"),
        }
    }

    /// The same numbers from the server's `GET /review`.
    pub fn of_server(review: &Value) -> Self {
        let c = &review["counts"];
        let n = |k: &str| usize::try_from(c[k].as_u64().unwrap_or(0)).unwrap_or(0);
        Self {
            unresolved: n("unresolved"),
            total: n("total"),
            confirmed: n("confirmed"),
            ignored: n("ignored"),
            false_positive: n("false_positive"),
            tech_debt: n("tech_debt"),
            merged: n("merged"),
            held: n("held"),
        }
    }
}

// ── The page helpers ──────────────────────────────────────────────────────────────────────

/// Installed into the page after each load. `T.mark` tags the element a real click then targets.
/// Counts the `scrollIntoView` calls the app makes on a focused row (its follow-the-cursor scroll),
/// in `window.__followed`. Installed once per page load.
const LAYOUT_PROBE_JS: &str = r#"
if (!window.__layoutProbe) {
  window.__layoutProbe = true;
  window.__layout = [];
  const t0 = performance.now();
  window.__layoutT0 = t0;
  let last = '';
  const scrolls = (el) => {
    const out = [];
    for (let a = el; a; a = a.parentElement) {
      if (a.scrollHeight > a.clientHeight + 1 && a.scrollTop) out.push((a.id || a.className || a.tagName) + '=' + Math.round(a.scrollTop));
    }
    return out.join(';') || 'none';
  };
  // The height of what sits above the pane, ancestor by ancestor up to the scrolling cockpit: a
  // change in one of these moves the pane with no scroll at all.
  const above = (el) => {
    const out = [];
    for (let a = el; a && !(a.classList && a.classList.contains('cockpit-scroll')); a = a.parentElement) {
      let sum = 0;
      for (let p = a.previousElementSibling; p; p = p.previousElementSibling) sum += p.getBoundingClientRect().height;
      if (sum) out.push((a.id || String(a.className).split(' ')[0] || a.tagName) + ':' + Math.round(sum));
    }
    return out.join(';') || 'none';
  };
  const box = (el) => {
    if (!el) return 'absent';
    const r = el.getBoundingClientRect();
    return [r.left, r.top, r.width, r.height].map(Math.round).join(',');
  };
  // Which element of the tree's list changed height (the list is above the pane, so a change
  // there moves it): one line per element, naming it and its heights before and after.
  const heights = new Map();
  const listChanges = () => {
    const out = [];
    const els = document.querySelectorAll('.tree-left > *, .tree-region > *, .tree-region tr, .tree-region .tree-node');
    for (const el of els) {
      const h = Math.round(el.getBoundingClientRect().height);
      const was = heights.get(el);
      if (was !== undefined && was !== h) {
        const name = el.tagName + '.' + String(el.className).split(' ').slice(0, 3).join('.');
        out.push(name + ' "' + (el.textContent || '').trim().slice(0, 40) + '" ' + was + '->' + h);
      }
      heights.set(el, h);
    }
    return out;
  };
  const frame = () => {
    for (const change of listChanges()) {
      if (window.__layout.length < 200) {
        window.__layout.push(Math.round(performance.now() - t0) + 'ms LIST ' + change);
      }
    }
    const pane = document.querySelector('.site-detail');
    const now = 'pane ' + box(pane) + ' confirmed ' + box(document.getElementById('site-detail-decide-confirmed')) +
      ' merge ' + box(document.querySelector('.site-detail-merge')) +
      ' page-scroll ' + Math.round(window.scrollY) + ' scrolled-ancestors ' + (pane ? scrolls(pane) : '-') +
      ' above-pane ' + (pane ? above(pane) : '-') +
      ' lines ' + (pane ? pane.querySelectorAll('.site-detail-line').length : 0);
    if (now !== last && window.__layout.length < 200) {
      window.__layout.push(Math.round(performance.now() - t0) + 'ms ' + now);
      last = now;
    }
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}
"#;

const FOLLOW_PROBE_JS: &str = r#"
if (!window.__followProbe) {
  window.__followProbe = true;
  window.__followed = 0;
  const original = Element.prototype.scrollIntoView;
  Element.prototype.scrollIntoView = function (...args) {
    if (this.classList && this.classList.contains('focused')) {
      window.__followed += 1;
      if (window.__layout && window.__layoutT0 !== undefined && window.__layout.length < 200) {
        const r = this.getBoundingClientRect();
        window.__layout.push(Math.round(performance.now() - window.__layoutT0) + 'ms FOLLOW on ' + this.tagName +
          '.' + this.className + ' at ' + [r.left, r.top, r.width, r.height].map(Math.round).join(','));
      }
    }
    return original.apply(this, args);
  };
}
"#;

const HELPERS_JS: &str = r#"
window.T = {
  all: (sel) => [...document.querySelectorAll(sel)],
  // Matches on the DOM's own text, which a stylesheet's `text-transform` does not change.
  find: (sel, text) => [...document.querySelectorAll(sel)].find(
    (e) => !text || (e.textContent || '').includes(text)),
  has: (sel, text) => !!window.T.find(sel, text),
  text: (sel) => { const e = document.querySelector(sel); return e ? e.innerText : ''; },
  // A control: a press on one acts. A press that lands on one other than the target (or a
  // control holding it) may have made the app do something.
  CONTROL: 'button, a[href], input, select, textarea, label, summary, [role=button], ' +
    '[role=tab], [role=link], [role=menuitem], [role=checkbox], [role=option]',
  // A focusable region. A press in the target's own region is inert; in another, it acts.
  REGION: '[tabindex]:not([tabindex="-1"])',
  // What a control is: its kind, role, label (or text), route and class.
  sig: (e) => !e || !e.tagName ? '' : [e.tagName, e.getAttribute('role') || '',
    e.getAttribute('aria-label') || (e.textContent || '').trim(), e.getAttribute('href') || '',
    typeof e.className === 'string' ? e.className.trim() : ''].join('|'),
  // Where an element sits: the ids of it and of every element holding it, innermost first. The
  // app gives each row, card and tree node an id built from what it shows, so twin controls in
  // two rows differ here and the copy the app re-draws in the same row does not.
  place: (e) => {
    const ids = [];
    for (let a = e; a; a = a.parentElement) if (a.id) ids.push(a.id);
    return ids.join('<');
  },
  // The same control to a reviewer: what it is and where it sits.
  ident: (e) => window.T.sig(e) + '@' + window.T.place(e),
  // A row's kind and text (its file and line, say): what sets apart twins whose rows have no id.
  row: (e) => e.tagName + '|' + (e.textContent || '').trim(),
  describe: (t) => !t || !t.tagName ? 'nothing' : t.tagName.toLowerCase() + (t.id ? '#' + t.id : '') +
    (typeof t.className === 'string' && t.className.trim()
      ? '.' + t.className.trim().split(/\s+/).join('.') : ''),
  // Tag `e` as the target of the next press and listen for the press. The target's own listener
  // says whether it had the press; the page's judges where any press landed (`judge`), so a press
  // on the copy the app re-drew in its place counts, and a press on anything else that acts is
  // named.
  arm: (e) => {
    const T = window.T;
    T.pressed = false;
    T.lastVerdict = null;
    T.pressing = false;
    T.blocked = null;
    T.aimRuns = 0;
    T.aimKey = null;
    T.aimOn = null;
    T.targetIdent = T.ident(e);
    T.targetTag = e.tagName;
    // Twins with the same identity (rows with no id): the child of the lowest element that also
    // holds a twin is the target's row, and a re-drawn copy must sit in a row with its text.
    const twins = [...document.getElementsByTagName(e.tagName)]
      .filter((x) => x !== e && T.ident(x) === T.targetIdent);
    let row = e;
    if (twins.length) {
      for (let a = e.parentElement; a && !twins.some((t) => a.contains(t)); a = a.parentElement) {
        row = a;
      }
    }
    T.targetRow = row === e ? '' : T.row(row);
    T.armed = new AbortController();
    T.bind(e);
    if (!T.watching) {
      T.watching = true;
      document.addEventListener('click', (ev) => { T.lastVerdict = T.judge(ev); },
        { capture: true });
      // #917: while a press is out, any part of it (down, up or click) that would reach something
      // that acts other than the target is stopped here, before the app's own listeners, and
      // named. A window listener in the capture phase runs before every listener of the page.
      for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
        window.addEventListener(type, (ev) => T.guard(ev), { capture: true });
      }
    }
  },
  // Make `e` the element the press is for: the mark, its own listener and what holds it.
  bind: (e) => {
    const T = window.T;
    T.target = e;
    T.targetAncestors = [];
    T.targetAncestorIds = [];
    for (let a = e.parentElement; a; a = a.parentElement) {
      T.targetAncestors.push(a);
      if (a.id) T.targetAncestorIds.push(a.id);
    }
    e.setAttribute('data-t-click', '1');
    e.addEventListener('click', () => { T.pressed = true; },
      { capture: true, signal: T.armed.signal });
  },
  // Where a press landed, judged as it lands (the app may re-draw the page right after):
  // - `landed`: the target, the copy the app re-drew in its place (the same control in the same
  //   place) or a control holding the target;
  // - `stray:<what>`: another control or focusable region, or a node the app listens on (a row,
  //   card, tree node or overlay with a click handler that does not hold the target; the
  //   liveview marks each with `data-dioxus-id`);
  // - `inert:<what>`: nothing that acts.
  judge: (ev) => {
    const T = window.T;
    const path = ev.composedPath().filter((n) => n && n.tagName);
    if (T.target && path.includes(T.target)) return 'landed';
    if (T.target && !T.target.isConnected) {
      const at = path.findIndex((n) => T.ident(n) === T.targetIdent);
      if (at >= 0 && (!T.targetRow || path.slice(at + 1).some((n) => T.row(n) === T.targetRow))) {
        return 'landed';
      }
    }
    return T.classify(path);
  },
  // `judge` for a press that did not reach the target: what in `path` (innermost first) acts.
  classify: (path) => {
    const T = window.T;
    if (T.target && path.includes(T.target)) return 'landed';
    for (const n of path) {
      // An element holding the target (or the copy the app re-drew of one, by its id).
      if (T.targetAncestors.includes(n) || (n.id && T.targetAncestorIds.includes(n.id))) {
        if (n.matches(T.CONTROL)) return 'landed';
        continue;
      }
      if (n.matches(T.CONTROL) || n.matches(T.REGION)) {
        return 'stray:' + T.describe(n) + ', a control that acts';
      }
      if (n.hasAttribute('data-dioxus-id')) {
        return 'stray:' + T.describe(n) + ', a node the app listens on';
      }
    }
    return 'inert:' + T.describe(path[0]);
  },
  // Where the last press went: `landed`, `blocked:<what>` (`guard` stopped it before the app saw
  // it), `stray:<what>`, `inert:<what>` (see `judge`) or `none` (no press reached the page yet).
  verdict: () => window.T.pressed ? 'landed'
    : window.T.blocked ? 'blocked:' + window.T.blocked
    : (window.T.lastVerdict || 'none'),
  mark: (sel, text) => {
    window.T.unmark();
    const e = window.T.find(sel, text);
    if (!e) return false;
    e.scrollIntoView({ block: 'center' });
    window.T.arm(e);
    // A reviewer's press lands in a region that already has focus (they tabbed in or clicked
    // before). Give the region focus first, so the page does not re-draw between the press and
    // the release of this click and send the release to a different element.
    const region = e.closest('[tabindex]');
    if (region && document.activeElement !== region && !e.matches('input, textarea, select')) {
      region.focus();
    }
    return true;
  },
  // Mark the first element matching `sel` whose own text is exactly `text` (a nav tab).
  markExact: (sel, text) => {
    window.T.unmark();
    const e = [...document.querySelectorAll(sel)].find(
      (x) => (x.textContent || '').trim() === text);
    if (!e) return false;
    e.scrollIntoView({ block: 'center' });
    window.T.arm(e);
    return true;
  },
  // Mark `inner` inside the first `row` whose text contains `text`.
  markIn: (row, text, inner) => {
    window.T.unmark();
    const r = window.T.find(row, text);
    const e = r && r.querySelector(inner);
    if (!e) return false;
    e.scrollIntoView({ block: 'center' });
    window.T.arm(e);
    const region = e.closest('[tabindex]');
    if (region && document.activeElement !== region) region.focus();
    return true;
  },
  unmark: () => {
    window.T.pressing = false;
    if (window.T.armed) { window.T.armed.abort(); window.T.armed = null; }
    document.querySelectorAll('[data-t-click]').forEach((e) => e.removeAttribute('data-t-click'));
  },
  focus: (sel, text) => {
    const e = window.T.find(sel, text);
    if (!e) return false;
    e.focus();
    if (e.select) e.select();
    return document.activeElement === e;
  },
  count: (sel) => document.querySelectorAll(sel).length,
};
true
"#;

/// #887: the review mount's server is a plain build with no dead API address, so a seed there may
/// not save an Anthropic key; the refusal comes before any request is made.
#[test]
#[should_panic(expected = "open this seed with `Stack::open_app`")]
fn a_seed_cannot_save_an_anthropic_key_on_the_review_mount() {
    let dir = std::env::temp_dir();
    let project = SeededProject {
        server: "http://127.0.0.1:1",
        api: "http://127.0.0.1:1/api/projects/p",
        project: "p",
        data: &dir,
        clone: &dir,
        in_process: false,
    };
    project.post(
        "/api/credentials/anthropic_api_key",
        &json!({ "value": made_up_secret(&["sk", "ant", "test"]) }),
    );
}
