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
use std::sync::{
    Arc, Mutex, MutexGuard, OnceLock, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard,
};
use std::time::{Duration, Instant};

use camerata_api_types::decisions::DecisionState;
use camerata_api_types::review_view::SiteRow;
use camerata_ui_core::tree::views::surface_of_row;
use camerata_ui_core::triage::KindSurface;
use headless_chrome::browser::tab::ModifierKey;
use headless_chrome::browser::DEFAULT_ARGS;
use headless_chrome::protocol::cdp::Emulation;
use headless_chrome::protocol::cdp::Target::CreateTarget;
use headless_chrome::{Browser, Tab};
use serde_json::{json, Value};

use crate::app_server::AppServer;

#[path = "../common/watchdog.rs"]
pub(crate) mod watchdog;
use watchdog::{watchdog, Killed};
#[path = "app_lifecycle.rs"]
mod app_lifecycle;
#[path = "app_process.rs"]
pub mod app_process;
#[path = "inspection_steps.rs"]
mod inspection_steps;
#[path = "press.rs"]
mod press;
#[path = "site_detail.rs"]
mod site_detail;
use app_lifecycle::Crashed;
use press::{Unpressed, PRESS_JS};
#[path = "../common/wait.rs"]
pub(crate) mod wait;
use wait::wait_on;
#[path = "../common/browser_link.rs"]
mod browser_link;
use browser_link::BrowserLink;
#[path = "../common/chrome_process.rs"]
mod chrome_process;
use chrome_process::ChromeProcess;

/// The fixture the seed command loads.
pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../server/fixtures/review-demo")
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// How long a test waits for the page or a server before it gives up and says what it saw.
const PATIENCE: Duration = Duration::from_secs(30);

/// How long a test waits for a whole inspection to end. The server looks for its batches every 10
/// seconds and a run needs two or three looks, so on a busy machine [`PATIENCE`] is too short.
pub(crate) const RUN_PATIENCE: Duration = Duration::from_secs(180);

/// How long Chrome may leave one evaluation without an answer. A page that is busy answers in
/// seconds; one that is gone never does, and its call would wait for as long as Chrome serves the
/// run ([`SharedChrome::start`]).
const ANSWER_LIMIT: Duration = Duration::from_secs(120);

/// How often a wait looks at its condition.
const POLL: Duration = Duration::from_millis(40);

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

/// How many times `camerata seed-review` has run for each variant in this process.
static SEED_RUNS: Mutex<BTreeMap<String, usize>> = Mutex::new(BTreeMap::new());

/// How many times the seed command has run for `variant` in this test binary run: a seed is run
/// once and copied for each test (#1105), so this stays at one however many tests open it.
#[allow(dead_code)]
pub(crate) fn seed_runs(variant: &str) -> usize {
    SEED_RUNS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(variant)
        .copied()
        .unwrap_or(0)
}

/// Run `camerata seed-review` over the fixture for `variant` into `data_dir` and return what it
/// said.
fn run_seed(
    camerata: &Path,
    variant: &str,
    data_dir: &Path,
    state_dir: &Path,
    cwd: &Path,
) -> String {
    *SEED_RUNS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(variant.to_string())
        .or_default() += 1;
    let seeded = Command::new(camerata)
        // No test downloads (#587): every Camerata binary a test starts runs offline.
        .env("CAMERATA_OFFLINE", "1")
        .args(["seed-review"])
        .arg(fixture_dir())
        .arg("--data-dir")
        .arg(data_dir)
        .args(["--variant", variant])
        .current_dir(cwd)
        .env("CAMERATA_NO_KEYCHAIN", "1")
        // Every spawned binary gets a temp state folder: it never resolves (or moves) the
        // real state folders of the machine running the tests (issue 342).
        .env("CAMERATA_STATE_DIR", state_dir)
        .env("CAMERATA_DATA_DIR", data_dir)
        .output()
        .expect("the seed command runs");
    let stdout = String::from_utf8_lossy(&seeded.stdout).into_owned();
    assert!(
        seeded.status.success(),
        "seed-review failed: {stdout}{}",
        String::from_utf8_lossy(&seeded.stderr)
    );
    stdout
}

/// A fresh seed of `variant` into `data_dir`, run now whatever has been seeded before: for the
/// test that checks a copy against it.
#[allow(dead_code)]
pub(crate) fn seed_afresh(variant: &str, data_dir: &Path, state_dir: &Path) -> String {
    let (camerata, _) = binaries();
    std::fs::create_dir_all(state_dir).expect("a state folder");
    run_seed(camerata, variant, data_dir, state_dir, state_dir)
}

/// The seeded folder for one test, at `data_dir`: a copy of the variant's template, which is
/// seeded the first time the variant is asked for and kept for the run. Returns what the seed
/// command said, as if it had just run into `data_dir`. A test's copy is a folder of its own:
/// the template is never handed out, so nothing a test writes reaches another.
pub(crate) fn seeded_copy(variant: &'static str, data_dir: &Path) -> String {
    let (camerata, _) = binaries();
    let template = template_for(camerata, variant);
    let status = Command::new("cp")
        .arg("-a")
        .arg(&template.data_dir)
        .arg(data_dir)
        .status()
        .expect("cp runs");
    assert!(
        status.success(),
        "copying the {variant} seed to {} failed",
        data_dir.display()
    );
    let old = template.data_dir.to_string_lossy().into_owned();
    let new = data_dir.to_string_lossy().into_owned();
    rewrite_folder_name(data_dir, &old, &new);
    template.stdout.replace(&old, &new)
}

/// A variant's seed, kept for the run.
struct Template {
    data_dir: PathBuf,
    stdout: String,
}

fn template_for(camerata: &Path, variant: &'static str) -> &'static Template {
    static TEMPLATES: Mutex<BTreeMap<&'static str, &'static Template>> =
        Mutex::new(BTreeMap::new());
    let mut templates = TEMPLATES.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(template) = templates.get(variant) {
        return template;
    }
    let root = run_scratch().join("seeds").join(variant);
    let data_dir = root.join("seed");
    let state_dir = root.join("state");
    std::fs::create_dir_all(&root).expect("a folder for the seed");
    let stdout = run_seed(camerata, variant, &data_dir, &state_dir, &root);
    // A copy carries the data folder only: each test's server gets an empty state folder. A seed
    // that wrote to its state folder would have that lost in every copy, and no test would say so.
    if let Err(why) = seed_left_state_folder_empty(variant, &state_dir) {
        panic!("{why}");
    }
    let template: &'static Template = Box::leak(Box::new(Template { data_dir, stdout }));
    templates.insert(variant, template);
    template
}

/// Every file under `dir`, as a path relative to it, sorted.
fn files_under(dir: &Path) -> Vec<String> {
    fn walk(dir: &Path, base: &Path, into: &mut Vec<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, base, into);
            } else {
                let name = path.strip_prefix(base).unwrap_or(&path);
                into.push(name.display().to_string());
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, dir, &mut files);
    files.sort();
    files
}

/// Fails, naming the files, if the seed of `variant` wrote anything to its state folder: the copy
/// of a seed (`seeded_copy`) carries the data folder and not that one (#1105).
pub(crate) fn seed_left_state_folder_empty(variant: &str, state_dir: &Path) -> Result<(), String> {
    let written = files_under(state_dir);
    if written.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the {variant} seed wrote to its state folder ({}): {}. A seed is copied once per test \
         and the copy does not carry the state folder, so a test would not see what the seed \
         wrote there; make the seed write it to the data folder or stop copying the seed.",
        state_dir.display(),
        written.join(", ")
    ))
}

/// Write `new` where the copied folder's text names `old` (the seed's own folder): the one place
/// the seed writes its own path is the settings file, and a copy that kept the template's path
/// would point at the template. Folders named `.git` hold no folder name and are left alone.
fn rewrite_folder_name(dir: &Path, old: &str, new: &str) {
    for entry in std::fs::read_dir(dir).expect("a readable folder").flatten() {
        let path = entry.path();
        if entry.file_name() == ".git" {
            continue;
        }
        if path.is_dir() {
            rewrite_folder_name(&path, old, new);
            continue;
        }
        let bytes = std::fs::read(&path).expect("a readable file");
        let Ok(text) = String::from_utf8(bytes) else {
            continue;
        };
        if text.contains(old) {
            std::fs::write(&path, text.replace(old, new)).expect("a writable file");
        }
    }
}

/// This run's scratch folder (Chrome's profile, the kept seeds and each test's folders), and the
/// watchdog that removes it, with Chrome, once the test process is gone, on every exit path. The
/// watchdog starts with the folder, so a run that only seeds (never starts Chrome) leaves nothing
/// behind either.
struct Scratch {
    dir: PathBuf,
    _watch: Killed,
}

/// The name of a run's scratch folder starts with this and its process id, then `-`, then a random
/// part of fixed width: no run's folder name is the beginning of another's.
pub(crate) fn scratch_prefix(pid: u32) -> String {
    format!("camerata-clickthrough-{pid}-")
}

fn run_scratch() -> &'static Path {
    static SCRATCH: OnceLock<Scratch> = OnceLock::new();
    &SCRATCH
        .get_or_init(|| {
            let dir = tempfile::Builder::new()
                .prefix(&scratch_prefix(std::process::id()))
                .rand_bytes(8)
                .tempdir()
                .expect("this run's scratch folder")
                .keep();
            let watch = watchdog("click-through-watchdog", &[], &dir);
            Scratch { dir, _watch: watch }
        })
        .dir
}

/// A folder for one test (its work, data or log folder), inside this run's scratch folder so the
/// run's watchdog removes it too when the test process is killed before the folder's drop runs.
fn test_folder(kind: &str) -> tempfile::TempDir {
    let parent = run_scratch().join("tests");
    std::fs::create_dir_all(&parent).expect("the folder for the tests' folders");
    tempfile::Builder::new()
        .prefix(&format!("{kind}-"))
        .tempdir_in(&parent)
        .expect("a folder for one test")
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

/// Say a line on the process's standard error, past the test runner's capture. `eprintln!` is
/// captured per test and dropped when the test passes, and nothing in the click-through scripts
/// passes `--nocapture`; the report of a Chrome that died has to survive a green test.
macro_rules! say {
    ($($arg:tt)*) => {{
        let _ = writeln!(std::io::stderr().lock(), $($arg)*);
    }};
}

/// Send `kill -9` to the process `pid` with the shell's own `kill`, so no `kill` program from
/// `procps` is needed. A process that is not there is not an error.
pub(crate) fn kill_9(pid: u32) {
    // not a Camerata binary: the shell.
    let _ = Command::new("/bin/sh")
        .args(["-c", "kill -9 \"$1\" 2>/dev/null", "kill-9"])
        .arg(pid.to_string())
        .status();
}

/// The Chrome of this test binary run (#1105). It starts when the first test needs it and stays
/// up for the run; every test opens its own browser context in it (`Target.createBrowserContext`),
/// so no test sees another's cookies, storage, history or cache, and disposes of the context
/// when its stack drops. It is replaceable: if it crashes, hangs or loses its browser link, the
/// next test finds that out before it opens a page and gets a new one, and the report says which
/// test last had a page in the old one. The watchdog kills every Chrome (and removes the scratch
/// folder with their profiles) once this process is gone, on every exit path.
pub(crate) struct SharedChrome {
    /// Dropped (and so killed) first, before the connections to it.
    process: ChromeProcess,
    browser: Browser,
    /// The browser-level connection that makes and disposes of each test's context.
    link: BrowserLink,
    _watch: Killed,
}

/// Which Chrome the run has now and who last used it.
struct ChromeHolder {
    chrome: Option<Arc<SharedChrome>>,
    /// How many Chromes this run has started.
    started: u32,
    /// The test that last asked for a page in the current Chrome.
    last_user: String,
}

static HOLDER: Mutex<ChromeHolder> = Mutex::new(ChromeHolder {
    chrome: None,
    started: 0,
    last_user: String::new(),
});

/// Tests that check things about the run's Chrome itself share this: a test that needs it to stay
/// the same Chrome between two calls holds it for reading, and a test that kills or replaces
/// Chrome holds it for writing, so the two never overlap. (A plain stack needs neither: the
/// replacement happens before its page is opened.)
static CHROME_USERS: RwLock<()> = RwLock::new(());

/// Held by a test that needs the run's Chrome to stay the same Chrome for as long as it lives.
#[allow(dead_code)]
pub(crate) fn keeping_this_chrome() -> RwLockReadGuard<'static, ()> {
    CHROME_USERS.read().unwrap_or_else(PoisonError::into_inner)
}

/// Held by a test that kills or replaces the run's Chrome: no test that keeps it is running.
#[allow(dead_code)]
pub(crate) fn replacing_chrome() -> RwLockWriteGuard<'static, ()> {
    CHROME_USERS.write().unwrap_or_else(PoisonError::into_inner)
}

fn holder() -> MutexGuard<'static, ChromeHolder> {
    HOLDER.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The name of the test that runs on this thread (the test runner names its threads after them).
fn running_test() -> String {
    std::thread::current()
        .name()
        .unwrap_or("a thread without a name")
        .to_string()
}

/// The run's Chrome: started on first use, and replaced (with a report) if it is no longer
/// answering.
pub(crate) fn shared_chrome() -> Arc<SharedChrome> {
    let mut holder = holder();
    let asking = running_test();
    if let Some(chrome) = holder.chrome.clone() {
        match chrome.alive() {
            Ok(()) => {
                holder.last_user = asking;
                return chrome;
            }
            Err(why) => report_dead(&chrome, &why, &holder.last_user, &asking),
        }
    }
    holder.started += 1;
    let fresh = Arc::new(SharedChrome::start(holder.started));
    holder.chrome = Some(fresh.clone());
    holder.last_user = asking;
    fresh
}

/// Replace `dead` (a Chrome that gave `why` when a page was asked of it) with a new one, unless
/// another caller already has.
fn replace_chrome(dead: &Arc<SharedChrome>, why: &str) -> Arc<SharedChrome> {
    let mut holder = holder();
    let asking = running_test();
    if let Some(current) = holder.chrome.clone() {
        if !Arc::ptr_eq(&current, dead) {
            return current;
        }
    }
    report_dead(dead, why, &holder.last_user, &asking);
    holder.started += 1;
    let fresh = Arc::new(SharedChrome::start(holder.started));
    holder.chrome = Some(fresh.clone());
    holder.last_user = asking;
    fresh
}

/// Say which Chrome went, how it is or how it ended, and which test had it, then stop it for good.
fn report_dead(chrome: &SharedChrome, why: &str, last_user: &str, asking: &str) {
    say!(
        "click-through: the run's Chrome (process {}) is not usable ({why}); {}. The last test to \
         open a page in it was `{last_user}`: if that test failed with a page that went away, it \
         went there. `{asking}` gets a new Chrome.",
        chrome.pid(),
        chrome.process.state()
    );
    chrome.process.stop();
}

impl SharedChrome {
    /// Start Chrome number `n` of this run, with a profile folder of its own inside the scratch
    /// folder (a Chrome that was killed leaves its lock in the old profile).
    fn start(n: u32) -> Self {
        let chrome = chrome_path();
        assert!(
            chrome.exists(),
            "Google Chrome is not at {} (set CAMERATA_CHROME to its binary). The click-through \
             tests never skip.",
            chrome.display()
        );
        // The scratch folder is what the watchdog removes; Chrome's profile is inside it.
        let scratch = run_scratch();
        let profile = scratch.join(format!("chrome-{n}"));
        // not a Camerata binary: Chrome.
        let mut command = Command::new(chrome);
        command
            // A free port of Chrome's own choice, which it says on its error output.
            .arg("--remote-debugging-port=0")
            .args(["--verbose", "--log-level=0", "--no-first-run"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .args(DEFAULT_ARGS)
            // No background traffic: Chrome's update, sync and safe-browsing calls go nowhere
            // from a test machine, and each refused one costs startup time and noise.
            .args(QUIET_CHROME)
            .arg(format!("--window-size={},{}", WINDOW.0, WINDOW.1))
            .args(["--headless", "--disable-gpu"]);
        // The scratch folder's watchdog has been up since the folder was made: if this process
        // dies before Chrome's own watchdog, the profile folder still names every Chrome to kill.
        let process = ChromeProcess::start(&mut command, &scratch.join(format!("chrome-{n}.log")))
            .unwrap_or_else(|e| panic!("{e}"));
        let watch = watchdog("click-through-watchdog", &[process.id()], scratch);
        let url = process
            .wait_for_devtools(PATIENCE)
            .unwrap_or_else(|e| panic!("{e}"));
        // Tests wait on servers for minutes at a time and Chrome serves the whole run.
        let browser = chrome_process::connect(&url, Duration::from_secs(24 * 3600))
            .unwrap_or_else(|e| panic!("{e}; {}", process.state()));
        let link = BrowserLink::open(&url, PATIENCE)
            .unwrap_or_else(|e| panic!("the shared Chrome's browser link: {e}"));
        Self {
            process,
            browser,
            link,
            _watch: watch,
        }
    }

    /// Whether Chrome answers on its browser link now (a crashed Chrome, a hung one and a lost
    /// link all say no, the hung one after [`PATIENCE`]).
    fn alive(&self) -> Result<(), String> {
        self.link.contexts().map(|_| ())
    }

    /// The process id of this run's Chrome: the same for every test.
    pub(crate) fn pid(&self) -> u32 {
        self.process.id()
    }

    /// Ask Chrome for its version over the connection the pages use ([`Self::alive`] asks over the
    /// other one).
    #[allow(dead_code)]
    pub(crate) fn answers_the_pages_client(&self) -> Result<(), String> {
        self.browser
            .get_version()
            .map(|_| ())
            .map_err(|e| format!("{e}; {}", self.process.state()))
    }

    /// A tab in a browser context of its own. The context is disposed of when the guard drops.
    /// Tests run one at a time, so every context that exists before this one is made was left by
    /// an earlier test (its disposal failed): such a context is disposed of first, because its
    /// page could still reach a later test's server on a reused port. A context that will not go
    /// is an error, and the caller restarts Chrome.
    fn try_open_context(self: &Arc<Self>) -> Result<(Arc<Tab>, Context), String> {
        for left in self.link.contexts()? {
            say!(
                "click-through: a browser context an earlier test left open ({left}) is disposed of"
            );
            self.link.dispose_context(&left).map_err(|e| {
                format!("the context {left} an earlier test left open will not go: {e}")
            })?;
        }
        let still = self.link.contexts()?;
        if !still.is_empty() {
            return Err(format!(
                "contexts are still open after they were disposed of: {still:?}"
            ));
        }
        let id = self.link.create_context()?;
        let context = Context {
            chrome: self.clone(),
            id,
        };
        let tab = self
            .new_tab_in(&context.id)
            .map_err(|e| format!("no tab in the test's browser context: {e}"))?;
        // A page in a browser context of its own gets the default window, not the size the
        // browser was started with: lay it out in the viewport the 1440 by 1000 window gave
        // every page before (its height less the browser's own bar).
        tab.call_method(Emulation::SetDeviceMetricsOverride {
            width: WINDOW.0,
            height: VIEWPORT_HEIGHT,
            device_scale_factor: 0.0,
            mobile: false,
            scale: None,
            screen_width: None,
            screen_height: None,
            position_x: None,
            position_y: None,
            dont_set_visible_size: None,
            screen_orientation: None,
            display_feature: None,
            device_posture: None,
            viewport: None,
        })
        .map_err(|e| format!("Chrome would not size the test's page: {e}"))?;
        Ok((tab, context))
    }

    /// A tab in the browser context `context_id`.
    fn new_tab_in(&self, context_id: &str) -> anyhow::Result<Arc<Tab>> {
        self.browser.new_tab_with_options(CreateTarget {
            url: "about:blank".to_string(),
            left: None,
            top: None,
            width: Some(WINDOW.0),
            height: Some(WINDOW.1),
            window_state: None,
            browser_context_id: Some(context_id.to_string()),
            enable_begin_frame_control: None,
            new_window: None,
            background: None,
            for_tab: None,
            hidden: None,
        })
    }

    /// Make a browser context with a page in it and never dispose of it, as a test whose disposal
    /// failed leaves one: for the test that the next stack clears it. Returns its id.
    #[allow(dead_code)]
    pub(crate) fn leave_a_page_open(&self) -> String {
        let id = self.link.create_context().expect("a context to leave open");
        self.new_tab_in(&id).expect("a page in the context");
        id
    }

    /// The browser contexts open now, apart from the default one.
    #[allow(dead_code)]
    pub(crate) fn open_contexts(&self) -> Vec<String> {
        self.link.contexts().expect("Chrome lists its contexts")
    }
}

/// Chrome flags that keep it off the network it does not need.
const QUIET_CHROME: &[&str] = &[
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-sync",
    "--no-default-browser-check",
    // Nothing slides: a press lands where it was read. `Stack::with_motion` turns it on.
    "--force-prefers-reduced-motion",
];

/// The window Chrome starts with.
const WINDOW: (u32, u32) = (1440, 1000);

/// The height a page is laid out in inside that window (the browser's own bar takes the rest).
const VIEWPORT_HEIGHT: u32 = 913;

/// A page in a browser context of its own in the run's Chrome. If the Chrome does not give one
/// (it died, or a context left by an earlier test would not go), the Chrome is replaced and the
/// page asked of the new one; the report names the test that last had the old one.
fn open_page() -> (Arc<Tab>, Context) {
    let chrome = shared_chrome();
    match chrome.try_open_context() {
        Ok(page) => page,
        Err(why) => {
            let fresh = replace_chrome(&chrome, &why);
            fresh.try_open_context().unwrap_or_else(|again| {
                panic!(
                    "no page in the run's Chrome, and none in a new one: first ({why}), then \
                     ({again})"
                )
            })
        }
    }
}

/// A test's browser context: disposed of when it drops, on every path, a panic included. A
/// disposal that fails is said aloud, and the next page asked of Chrome clears the context or
/// replaces Chrome.
struct Context {
    chrome: Arc<SharedChrome>,
    id: String,
}

impl Drop for Context {
    fn drop(&mut self) {
        if let Err(why) = self.chrome.link.dispose_context(&self.id) {
            say!(
                "click-through: the browser context {} could not be disposed of ({why}); the \
                 next test clears it or gets a new Chrome",
                self.id
            );
        }
    }
}

// ── Small helpers ─────────────────────────────────────────────────────────────────────────

/// A port on 127.0.0.1 that is this test program's until it ends, also while no server listens on
/// it: before the first one starts, and between a quit of the app and its next start.
pub fn own_port() -> u16 {
    let own = camerata_test_env::net::OwnAddress::take();
    let port = own.addr().port();
    std::mem::forget(own);
    port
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
    /// The first 2 MiB of the request's body (all of it when shorter), as text: enough to read the
    /// small fields of a JSON body, such as the model a chat request names.
    pub body: String,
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
    /// While set, every request is cut off before it reaches the server, as when it is gone.
    away: Arc<AtomicBool>,
    /// The read whose answer comes late, when a test has asked for one.
    late: Late,
    /// The write whose answer never comes, when a test has asked for one.
    lost: Lost,
    /// How the path ends of the writes that are cut off, while a test has asked for it.
    cut: Cut,
}

/// How the path ends of every write that is cut off before it reaches the server, while anything
/// else is answered ([`Stack::cut_writes`]).
type Cut = Arc<Mutex<Option<String>>>;

/// How the path ends of the next write whose ANSWER is lost: the server does it and the app never
/// hears of it ([`Stack::lose_answer`]).
type Lost = Arc<Mutex<Option<String>>>;

/// Text in the target of the next read whose ANSWER is held back, and for how long. The server
/// reads at once, so the answer is as old as the wait when it lands ([`Stack::answer_late`]).
type Late = Arc<Mutex<Option<(String, Duration)>>>;

/// A read the proxy holds back before it reaches the server (and the log): the path it ends with
/// how long to hold it, and whether only the first such read is held (the later ones, such as a
/// poll, pass at once). A test uses it to make a boot read land late on purpose.
///
/// With the delay [`FAIL_ONCE`] the proxy does not hold the read: it answers the first one whose
/// target contains the text with a 503 and never sends it up (a read that fails once, so a test
/// can show the app says so and retries it).
type Hold = Option<(String, Duration, bool)>;

/// The `Hold` delay that means "fail the first matching read once" (see [`Hold`]).
const FAIL_ONCE: Duration = Duration::MAX;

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
        let away = Arc::new(AtomicBool::new(false));
        let away_all = away.clone();
        let failed_already = Arc::new(AtomicBool::new(false));
        let late = Late::default();
        let late_all = late.clone();
        let lost = Lost::default();
        let lost_all = lost.clone();
        let cut = Cut::default();
        let cut_all = cut.clone();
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
                // How long this connection's next answer waits.
                let answer_wait = Arc::new(Mutex::new(Duration::ZERO));
                let hooks = Hooks {
                    failed_already: failed_already.clone(),
                    late: late_all.clone(),
                    answer_wait: answer_wait.clone(),
                    lost: lost_all.clone(),
                    cut: cut_all.clone(),
                    answer_lost: Arc::new(AtomicBool::new(false)),
                };
                let answer_lost = hooks.answer_lost.clone();
                let inflight_down = inflight_all.clone();
                let away = away_all.clone();
                let away_down = away_all.clone();
                std::thread::spawn(move || {
                    pump_requests(
                        (client_up, upstream),
                        &log,
                        &hold,
                        &away,
                        &waiting_up,
                        &inflight_up,
                        &hooks,
                    );
                });
                std::thread::spawn(move || {
                    let (mut from, mut to) = (upstream_down, client);
                    let mut chunk = [0u8; 16 * 1024];
                    loop {
                        let n = match from.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        let wait = std::mem::take(
                            &mut *answer_wait.lock().unwrap_or_else(PoisonError::into_inner),
                        );
                        std::thread::sleep(wait);
                        if answer_lost.load(Ordering::SeqCst) {
                            // Before the connection ends: the app asks again at once.
                            away_down.store(true, Ordering::SeqCst);
                            break;
                        }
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
            away,
            late,
            lost,
            cut,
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

/// What one connection shares with the proxy: the read that failed once and the late answer.
struct Hooks {
    failed_already: Arc<AtomicBool>,
    late: Late,
    /// How long this connection's next answer waits.
    answer_wait: Arc<Mutex<Duration>>,
    lost: Lost,
    cut: Cut,
    /// This connection ends in place of its next answer.
    answer_lost: Arc<AtomicBool>,
}

impl Hooks {
    /// Whether this request is a write that must not reach the server.
    fn cuts(&self, req: &Req) -> bool {
        let cut = self.cut.lock().unwrap_or_else(PoisonError::into_inner);
        req.method == "POST"
            && cut
                .as_ref()
                .is_some_and(|ending| req.path().ends_with(ending.as_str()))
    }

    /// A request goes up: when it is the one whose answer comes late or never, say so to the way
    /// down.
    fn sent(&self, req: &Req) {
        let target = req.target.as_str();
        let mut lost = self.lost.lock().unwrap_or_else(PoisonError::into_inner);
        if req.method == "POST"
            && lost
                .take_if(|ending| req.path().ends_with(ending.as_str()))
                .is_some()
        {
            self.answer_lost.store(true, Ordering::SeqCst);
        }
        let mut late = self.late.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, wait)) = late.take_if(|(needle, _)| target.contains(needle.as_str())) {
            *self
                .answer_wait
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = wait;
        }
    }
}

/// Copy client bytes to the server, logging each request head as it passes.
fn pump_requests(
    (mut client, mut upstream): (TcpStream, TcpStream),
    log: &Log,
    hold: &Hold,
    away: &AtomicBool,
    waiting: &AtomicBool,
    inflight: &AtomicUsize,
    hooks: &Hooks,
) {
    let mut buf: Vec<u8> = Vec::new();
    let mut body_left = 0usize;
    // A request whose body is still going by, with what is kept of it: as bytes until all of it is
    // in, since a read can end in the middle of a letter.
    let mut partial: Option<(Req, Vec<u8>, usize)> = None;
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let n = match client.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        if away.load(Ordering::SeqCst) {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        // Heads parsed out of this chunk: logged (and the chunk sent up) only after any hold.
        let mut heads: Vec<Req> = Vec::new();
        loop {
            if body_left > 0 {
                let take = body_left.min(buf.len());
                if let Some((_, body, need)) = partial.as_mut() {
                    let want = need.saturating_sub(body.len()).min(take);
                    body.extend_from_slice(&buf[..want]);
                }
                buf.drain(..take);
                body_left -= take;
                if body_left > 0 {
                    break;
                }
                // The whole body went by: the head is logged with what was kept of it.
                if let Some((mut req, body, _)) = partial.take() {
                    req.body = String::from_utf8_lossy(&body).into_owned();
                    heads.push(req);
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
            let req = Req {
                method,
                target,
                body: String::new(),
            };
            if body_left > 0 {
                partial = Some((req, Vec::new(), body_left.min(2 * 1024 * 1024)));
            } else {
                heads.push(req);
            }
        }
        // The end of a cut write never goes up, so the server drops what it has of it.
        if heads.iter().any(|req| hooks.cuts(req)) {
            break;
        }
        // A read told to fail once is answered here and never reaches the server.
        if let Some((needle, delay, _)) = hold {
            if *delay == FAIL_ONCE
                && heads.len() == 1
                && heads[0].target.contains(needle.as_str())
                && !hooks.failed_already.swap(true, Ordering::SeqCst)
            {
                log.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .extend(heads);
                let _ = client.write_all(
                    b"HTTP/1.1 503 Service Unavailable\r\ncontent-length: 0\r\nconnection: keep-alive\r\n\r\n",
                );
                continue;
            }
        }
        // A background poll is not waited on: its response clears nothing it did not set.
        let waited_on = heads.iter().any(|r| !is_background_poll(r));
        if waited_on && !waiting.swap(true, Ordering::SeqCst) {
            inflight.fetch_add(1, Ordering::SeqCst);
        }
        if let Some((ends_with, delay, first_only)) = hold {
            let matches = heads.iter().any(|r| r.path().ends_with(ends_with.as_str()));
            // The log holds every read sent up before this one.
            let seen_before = *first_only
                && log
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .iter()
                    .any(|r| r.path().ends_with(ends_with.as_str()));
            if *delay != FAIL_ONCE && matches && !seen_before {
                std::thread::sleep(*delay);
            }
        }
        for head in &heads {
            hooks.sent(head);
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
    /// Writes the rule library the seed loads into the folder it is given, in place of the
    /// bundled one (`CAMERATA_CORPUS_PATH`). The inspection's rule snapshot is that library.
    rules: Option<fn(&Path)>,
    /// The folder of a fixture of the story's own, under `crates/ui/tests/fixtures`, in place of
    /// the demo project every other seed loads (#1789).
    fixture: Option<&'static str>,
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
            rules: None,
            fixture: None,
        }
    }

    /// The same, with `setup` run once the server is up and before the page opens.
    pub const fn then(self, setup: fn(&SeededProject)) -> Self {
        Self {
            setup: Some(setup),
            ..self
        }
    }

    /// The same, seeded from the fixture in `crates/ui/tests/fixtures/<folder>`: the four files of
    /// `camerata seed-review`.
    #[allow(dead_code)]
    pub const fn with_fixture(self, folder: &'static str) -> Self {
        Self {
            fixture: Some(folder),
            ..self
        }
    }

    /// The same, seeded from the rule library `rules` writes into the folder it is given (#488):
    /// the seeded inspection's rule snapshot holds those rules.
    #[allow(dead_code)]
    pub const fn with_rules(self, rules: fn(&Path)) -> Self {
        Self {
            rules: Some(rules),
            ..self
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
    /// Where the project's onboarding draft is saved, for [`Self::post`].
    pub fn draft_path(&self) -> String {
        format!("/api/onboard/draft?project_id={}", self.project)
    }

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

/// A screen of the whole app, as a test reaches it: the entry of the project menu that opens it,
/// what it shows once it is there, and the reads it makes when it opens. [`Stack::open_screen`]
/// goes to the menu, presses the entry, waits for what the screen shows and then for every boot
/// read to land (see [`Stack::settle`]), so the test's next click or request mark never races the
/// screen's first reads (#747).
///
/// A story adds the screen it builds in its own file, once the screen has its `CockpitView` and
/// menu entry (the whole-app mount serves every console the cockpit has):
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
    /// The name of its entry in the project menu, exactly.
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

/// The Inspection: the setup screen of an inspection. The one copy (#1509): a test reaches the places on it with [`Stack::open_inspection`].
#[allow(dead_code)]
pub const INSPECTION: Screen = Screen {
    tab: "Inspection",
    shows: (".onboard-title", "Inspection"),
    boot_reads: &["/api/inspections", "/api/corpus-rules"],
};

/// The Rules screen of a project.
#[allow(dead_code)]
pub const RULES: Screen = Screen {
    tab: "Rules",
    shows: (".h1", "Rules"),
    boot_reads: &["/rule-drift", "/repo-health"],
};

/// The places of the Inspection page, by the names of the navigation map (#1178). Today they are
/// sections of one long page; when a story moves one to a screen or an overlay of its own, only
/// [`Stack::open_inspection`] learns the new way there.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectionPlace {
    Main,
    ReviewFindings,
    ClientPackage,
    SavedInspections,
    Schedule,
    ChooseRules,
    InspectionSettings,
    ProjectSettings,
    /// The other lists of the one table, one per button. `ReviewFindings` is the Queue.
    Conventions,
    NoConvention,
    NotAssessed,
    RuleOptions,
    /// Only with more than one repository.
    Patterns,
    /// The run's progress, while one goes.
    RunStatus,
    /// What the run costs: the estimate before it, the actual cost after.
    RunCost,
    /// The pre-flight with the button that starts a run and spends money.
    Start,
    /// The review's own settings, behind the gear on its strip.
    ReviewSettings,
}

impl InspectionPlace {
    /// A selector, and a text an element it matches contains, that says the place shows.
    #[allow(dead_code)]
    pub fn shows(self) -> (&'static str, &'static str) {
        match self {
            Self::Main => INSPECTION.shows,
            Self::ReviewFindings => (REVIEW_SHOWS, ""),
            Self::ClientPackage => (".audit-export-panel", "Prepared by"),
            Self::SavedInspections => (".saved-inspections", ""),
            Self::Schedule => (SCHEDULE_SHOWS, ""),
            Self::ChooseRules => ("[data-tour='rules']", "1. Choose rules"),
            Self::InspectionSettings => (SETTINGS_SHOW, "Inspection settings"),
            Self::ProjectSettings => (".onboard-repo-block", "Repositories"),
            Self::Conventions => (
                ".kind-switch [data-kind='Conventions'][aria-pressed='true']",
                "",
            ),
            Self::NoConvention => (
                ".kind-switch [data-kind='No convention'][aria-pressed='true']",
                "",
            ),
            Self::NotAssessed => (
                ".kind-switch [data-kind='Not assessed'][aria-pressed='true']",
                "",
            ),
            Self::RuleOptions => (
                ".kind-switch [data-kind='Rule options'][aria-pressed='true']",
                "",
            ),
            Self::Patterns => (
                ".kind-switch [data-kind='Patterns across services'][aria-pressed='true']",
                "",
            ),
            Self::RunStatus => (".job-progress-label", ""),
            Self::RunCost => (".audit-cost-label", ""),
            Self::Start => (PREFLIGHT_START, ""),
            Self::ReviewSettings => (REVIEW_SETTINGS_SHOW, ""),
        }
    }

    /// The button over the one table that shows this place, for a place that is a list of it.
    fn view_label(self) -> Option<&'static str> {
        match self {
            Self::Conventions => Some("Conventions"),
            Self::NoConvention => Some("No convention"),
            Self::NotAssessed => Some("Not assessed"),
            Self::RuleOptions => Some("Rule options"),
            Self::Patterns => Some("Patterns across services"),
            _ => None,
        }
    }
}

/// What says that the review of an inspection is read: the gear on its strip, or the lane tabs of
/// the old screens ([`Stack::show_old_screens`]).
pub const REVIEW_SHOWS: &str = "[data-control='review-settings'], #review-lane-tree";
/// The first field of the review settings.
const REVIEW_SETTINGS_SHOW: &str = "#rs-rate";
/// The one overlay with every setting of the inspection.
#[allow(dead_code)]
pub const SETTINGS_SHOW: &str = "[data-overlay='inspection-settings']";

/// The row of buttons over the one table, for a test that looks at the row itself.
#[allow(dead_code)]
pub const VIEW_BUTTONS: &str = ".kind-switch";

/// What takes a person from one screen of a project to another, for a test that reads it or asks
/// that it is not there. A test goes to a screen with [`Stack::open_screen`].
#[allow(dead_code)]
pub const SCREEN_BUTTON: &str = ".project-menu-entry > span";
/// The name of the screen that shows ([`Stack::screen_name`]).
#[allow(dead_code)]
pub const SCREEN_NAME: &str = "[data-control='crumb-here']";
/// The bar the screens of a project have above them.
#[allow(dead_code)]
pub const SCREEN_BAR: &str = ".top-bar";
/// The way back to Projects, in [`SCREEN_BAR`].
const BACK_TO_PROJECTS: &str = "[data-control='crumb-projects']";
/// The way from a screen of the project to its menu, in [`SCREEN_BAR`]. The menu has none.
const TO_THE_MENU: &str = "[data-control='crumb-project']";
/// The project menu.
const PROJECT_MENU: &str = ".project-menu";

/// The Escalated filter of the one table (it was the Escalations lane).
#[allow(dead_code)]
pub const ESCALATED_CHIP: &str = "[data-chip='escalated']";
pub const ENGINE_CHIP: &str = "[data-chip='engine-check']";

/// The file in the log folder whose presence asks the page for the old screens.
const OLD_SCREENS: &str = "old-screens";
/// The button of the Inspection page that shows the one table (**Queue**; **Review** on the old
/// screens).
const REVIEW_OPEN: &str = "#review-open";

/// The Schedule health view's first row.
const SCHEDULE_SHOWS: &str = "[data-control='scheduler-entry-sentence']";
const SCHEDULE_BUTTON: &str = "[data-control='inspection-view-schedule-health']";
pub const RUN_INSPECTION: &str = "[data-tour='run-inspection']";

/// The **Propose rules** button.
const PROPOSE_RULES: &str = ".onboard-cta";
/// The pre-flight's **Start inspection**, for a test that reads how it looks or what it says. A
/// test presses it with [`Stack::press_start`].
#[allow(dead_code)]
pub const PREFLIGHT_START: &str = "#preflight-start";

/// JavaScript: a function that takes the name of a button above the results' table ("Queue") and
/// answers with the number on it, 0 when there is no such button.
#[allow(dead_code)]
pub const TABLE_BUTTON_NUMBER: &str = r#"(button) => [...document.querySelectorAll('.kind-tab')]
    .map(e => e.textContent.trim().match(/^([A-Za-z ]*[a-z])\s*([\d,]+)$/))
    .filter(m => m && m[1] === button).map(m => parseInt(m[2].replace(/,/g, ''), 10))[0] || 0"#;

/// JavaScript: a function that answers with the name of the one button above the results' table
/// that is on, and with a text no button has when there is none or more than one.
const VIEW_ON: &str = "() => { const on = T.all('.kind-switch [aria-pressed=\"true\"]'); \
    return on.length === 1 ? on[0].dataset.kind : `${on.length} buttons on`; }";

/// JavaScript: whether a button above the one table other than **Queue** is on.
const ANOTHER_VIEW_ON: &str =
    "T.all('.kind-switch [aria-pressed=\"true\"]').some(e => e.dataset.kind !== 'Queue')";

/// A switched-off Start is `disabled`, or `aria-disabled` when it must still say why on focus.
fn start_is_on_js() -> String {
    format!("!!document.querySelector('{PREFLIGHT_START}:not([aria-disabled]):not([disabled])')")
}

// ── The stack ─────────────────────────────────────────────────────────────────────────────

/// What the page serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mount {
    /// The review lanes of the seeded project (`--project`).
    Review,
    /// The same, for an inspection so big that the Tree reads for a long time: the page is not
    /// waited on to go quiet.
    ReviewStreaming,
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
    // Drop order matters: the tab and its browser context first, then the processes and the
    // proxy. Chrome itself is the run's (`shared_chrome`). The watchdog goes last, once
    // everything it watches is gone.
    _context: Context,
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
        self.move_undo_clock(10_000);
    }

    /// The time it takes to look at the row that has come up by itself: a decision key is for that
    /// row now. The undo windows stay open.
    pub fn look_at_the_next_row(&self) {
        self.move_undo_clock(400);
    }

    fn move_undo_clock(&self, ms: u64) {
        let file = self._logs.path().join("undo-clock");
        let now: u64 = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        std::fs::write(&file, (now + ms).to_string()).expect("the undo clock file");
    }

    /// Move the review timer's clocks forward by `ms` (#1544): to the timer, `ms` of time pass at
    /// once. Real time keeps running on top.
    #[allow(dead_code)]
    pub fn move_review_clock(&self, ms: u64) {
        let file = self._logs.path().join("review-clock");
        let now: u64 = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
            .unwrap_or(0);
        std::fs::write(&file, (now + ms).to_string()).expect("the review clock file");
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

    /// [`Self::open`], with `prepare` run over the seeded data folder before the server starts, as
    /// [`Self::open_app_with`] does for the whole app: for rows the seed's fixture does not have
    /// (#1609).
    #[allow(dead_code)]
    pub fn open_prepared(seed: Seed, prepare: impl FnOnce(&Path)) -> Self {
        Self::open_with(seed, None, prepare, Mount::Review)
    }

    /// [`Self::open_app`], with the proxy holding every request whose path ends with `ends_with`
    /// for `delay` before it reaches the server, as [`Self::open_holding`] does for the review
    /// lanes.
    #[allow(dead_code)]
    pub fn open_app_holding(seed: Seed, ends_with: &str, delay: Duration) -> Self {
        Self::open_with(
            seed,
            Some((ends_with.to_string(), delay, false)),
            |_| {},
            Mount::App,
        )
    }

    /// [`Self::open_app_holding`], for the first such read only: later reads of the same path (a
    /// poll) pass at once (#1394).
    #[allow(dead_code)]
    pub fn open_app_holding_first(seed: Seed, ends_with: &str, delay: Duration) -> Self {
        Self::open_with(
            seed,
            Some((ends_with.to_string(), delay, true)),
            |_| {},
            Mount::App,
        )
    }

    /// The same as [`Self::open`], with the proxy holding every read whose path ends with
    /// `ends_with` for `delay` before it reaches the server. It makes a boot read land late on
    /// purpose, so a test can show that [`Self::open`] still waits for it.
    pub fn open_holding(seed: Seed, ends_with: &str, delay: Duration) -> Self {
        Self::open_with(
            seed,
            Some((ends_with.to_string(), delay, false)),
            |_| {},
            Mount::Review,
        )
    }

    /// Hold back the ANSWER of the next read whose target contains `needle`: the server reads
    /// now, and what it read lands `delay` later, after whatever was saved meanwhile.
    pub fn answer_late(&self, needle: &str, delay: Duration) {
        *self
            ._proxy
            .late
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((needle.to_string(), delay));
    }

    /// Lose the ANSWER of the next write to a path that ends with `ending`: the server does it and
    /// the connection ends before the app hears of it. The server is away from that moment until
    /// [`Self::server_away`] brings it back: an app that could ask again would learn what became
    /// of the write, and how soon it asks is not the test's to know.
    pub fn lose_answer(&self, ending: &str) {
        *self
            ._proxy
            .lost
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(ending.to_string());
    }

    /// The same as [`Self::open`], for a seed whose Tree reads for a long time (see
    /// [`Mount::ReviewStreaming`]).
    pub fn open_streaming(seed: Seed) -> Self {
        Self::open_with(seed, None, |_| {}, Mount::ReviewStreaming)
    }

    /// The same as [`Self::open`], with the first read whose target contains `needle` failing
    /// with a 503 once (and every later one answered as normal).
    pub fn open_failing_once(seed: Seed, needle: &str) -> Self {
        Self::open_with(
            seed,
            Some((needle.to_string(), FAIL_ONCE, true)),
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
            None => (serial(), test_folder("data"), None),
        };
        // Chrome and its watchdog are up before anything else is written to the run's scratch
        // folder, so every exit path removes it.
        let _ = shared_chrome();
        let (camerata, server_bin) = binaries();
        let work = test_folder("work");
        let logs = test_folder("logs");
        let data_dir = data.path().join("seed");
        let state_dir = data.path().join("state");

        let (project, clone) = match left {
            Some(left) => left,
            None => {
                // A seed with rules or a fixture of its own is not one of the kept templates (#1105):
                // it runs here.
                let stdout = if seed.rules.is_some() || seed.fixture.is_some() {
                    // No test downloads (#587): every Camerata binary a test starts runs offline. The
                    // shared helper sets the switch, so the command can be built over several statements.
                    let mut seed_command = camerata_test_env::offline_command(camerata);
                    if let Some(write) = seed.rules {
                        let rules = work.path().join("rules");
                        write(&rules);
                        seed_command.env("CAMERATA_CORPUS_PATH", &rules);
                    }
                    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
                    let fixture = seed.fixture.map_or_else(fixture_dir, |name| own.join(name));
                    let seeded = seed_command
                        .args(["seed-review"])
                        .arg(fixture)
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
                    let said = String::from_utf8_lossy(&seeded.stdout).into_owned();
                    assert!(
                        seeded.status.success(),
                        "seed-review failed: {said}{}",
                        String::from_utf8_lossy(&seeded.stderr)
                    );
                    said
                } else {
                    seeded_copy(seed.variant, &data_dir)
                };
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
            Mount::Review | Mount::ReviewStreaming => {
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
        wait_until("the server to answer /api/health", PATIENCE, || {
            std::net::TcpStream::connect(("127.0.0.1", server_port)).is_ok()
                && reqwest_ok(&format!("{server}/api/health"))
        })
        .unwrap_or_else(|timed_out| {
            panic!(
                "the server did not come up ({timed_out}):\n{}",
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
            Mount::Review | Mount::ReviewStreaming => {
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
        // The review timer's clocks run on real time, moved forward by what this file says (#1544):
        // a test lets idle minutes pass at once with `move_review_clock`.
        let review_clock = logs.path().join("review-clock");
        std::fs::write(&review_clock, "0").expect("the review clock file");
        let lv_child = liveview
            .env("CAMERATA_UNDO_CLOCK_FILE", &undo_clock)
            .env("CAMERATA_REVIEW_CLOCK_FILE", &review_clock)
            // Not there until a test asks for the old screens ([`Stack::show_old_screens`]).
            .env("CAMERATA_OLD_SCREENS_FILE", logs.path().join(OLD_SCREENS))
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
        wait_until(
            "the liveview build to say where it listens",
            PATIENCE,
            || {
                let out = read_log(logs.path(), "liveview.log");
                match out.split("listening on ").nth(1) {
                    Some(rest) if rest.contains('\n') => {
                        page = rest.lines().next().unwrap_or_default().trim().to_string();
                        true
                    }
                    _ => false,
                }
            },
        )
        .unwrap_or_else(|timed_out| {
            panic!(
                "the liveview build did not come up ({timed_out}):\n{}{}",
                read_log(logs.path(), "liveview.log"),
                read_log(logs.path(), "liveview.err")
            )
        });

        // Chrome: the run's one, and a browser context of this test's own in it.
        let (tab, context) = open_page();
        let mut pids = vec![lv_guard.0.id()];
        match &server_guard {
            Server::Process(child) => pids.push(child.0.id()),
            Server::Child(server) => pids.push(server.pid()),
            Server::InProcess(_) | Server::Stopped => {}
        }
        // The watchdog of this test's processes (Chrome has its own, for the whole run).
        let watch = watchdog(
            "click-through-watchdog",
            &pids,
            &logs.path().join("no-profile"),
        );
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
            _context: context,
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
        self.go_to(&self.page);
        self.install_helpers();
        match self.mount {
            Mount::Review => {
                self.wait_text(REVIEW_SHOWS, "");
                self.settle(before, &["/review/tree"]);
            }
            // The Tree keeps reading sites for as long as the inspection is big: it never goes
            // quiet, so the test waits on what it expects instead.
            Mount::ReviewStreaming => {
                self.wait_text(REVIEW_SHOWS, "");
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

    /// Open the project named `name` from the Projects home with its **Open** button, go on to
    /// `landing` from its menu, and wait for that screen to show and settle.
    pub fn open_project(&self, name: &str, landing: &Screen) {
        self.click_in(".pg-card", name, "[data-test='open-project']");
        self.open_screen(landing);
    }

    /// Wait until the breadcrumb cuts the project name and no other name.
    #[allow(dead_code)]
    pub fn wait_only_the_project_name_cut(&self) {
        self.wait_reads(
            "only the project name to be cut",
            "[...document.querySelectorAll('.top-bar-crumbs > :not(.top-bar-slash)')] \
             .filter(e => e.scrollWidth > e.clientWidth).map(e => e.dataset.control).join(' ')",
            "crumb-project",
        );
    }

    /// Go to the menu of the open project, from any of its screens, and wait for it to show.
    #[allow(dead_code)]
    pub fn go_to_menu(&self) {
        self.wait_for(
            "the open project",
            &format!("T.count({}) === 1", js_str(SCREEN_BAR)),
        );
        if self.js_bool(&format!("T.count({}) === 1", js_str(TO_THE_MENU))) {
            self.click(TO_THE_MENU, "");
        }
        self.wait_for_menu();
    }

    /// Wait for the menu of the open project to show.
    #[allow(dead_code)]
    pub fn wait_for_menu(&self) {
        self.wait_for(
            "the project menu",
            &format!("T.count({}) === 1", js_str(PROJECT_MENU)),
        );
    }

    /// Go to `screen` by the project menu, then wait for the screen to show and settle.
    pub fn open_screen(&self, screen: &Screen) {
        self.go_to_menu();
        let before = self.mark();
        self.open_screen_meanwhile(screen);
        self.settle(before, screen.boot_reads);
    }

    /// [`Self::open_screen`] while an answer is held back ([`Self::answer_late`]): the screen shows,
    /// and nothing waits for the page to go quiet, which it does only once that answer is there.
    #[allow(dead_code)]
    pub fn open_screen_meanwhile(&self, screen: &Screen) {
        self.go_to_menu();
        self.click_marked(
            &format!("the {:?} entry of the menu", screen.tab),
            &format!(
                "T.markExact({}, {})",
                js_str(SCREEN_BUTTON),
                js_str(screen.tab)
            ),
            |_| {},
        );
        self.wait_for_screen(screen);
    }

    /// Press **Back** in the bar on top: one level up.
    #[allow(dead_code)]
    pub fn press_back(&self) {
        self.click("[data-control='nav-back']", "Back");
    }

    /// Leave the open project for the Projects home, and wait for it to show and settle.
    #[allow(dead_code)]
    pub fn go_to_projects(&self) {
        let before = self.mark();
        self.go_to_projects_meanwhile();
        self.settle(before, PROJECTS_HOME.boot_reads);
    }

    /// [`Self::go_to_projects`] while something goes on that keeps the page from going quiet, such
    /// as an inspection that runs or an answer that is held back.
    #[allow(dead_code)]
    pub fn go_to_projects_meanwhile(&self) {
        self.click(BACK_TO_PROJECTS, "Projects");
        self.wait_for_screen(&PROJECTS_HOME);
    }

    /// Wait for the menu of the open project to offer exactly the screens `names`, in this order,
    /// and the way back to Projects.
    #[allow(dead_code)]
    pub fn wait_for_consoles(&self, names: &[&str]) {
        self.go_to_menu();
        let last = std::iter::once("Back to Projects");
        let offered: Vec<&str> = names.iter().copied().chain(last).collect();
        self.wait_reads(
            "the screens of the project, in order",
            &format!(
                "T.all({}).map(e => e.textContent.trim()).join('|')",
                js_str(SCREEN_BUTTON)
            ),
            offered.join("|"),
        );
    }

    /// The name of the project's screen that shows.
    #[allow(dead_code)]
    pub fn screen_name(&self) -> String {
        self.text(SCREEN_NAME).trim().to_string()
    }

    /// Wait for the project's screen named `name` to be the one that shows.
    #[allow(dead_code)]
    pub fn wait_screen_name(&self, name: &str) {
        self.wait_reads(
            &format!("the screen {name:?} to be the one that shows"),
            &format!("T.text({}).trim()", js_str(SCREEN_NAME)),
            name,
        );
    }

    /// From here on the page draws the screens the one table replaced (#1624): the lane tabs, the
    /// Review button and the old findings table. For the tests of their code, which stays until
    /// the one table has taken over the last of it. Call it before the review shows; a page that
    /// is the review alone is loaded again.
    #[allow(dead_code)]
    pub fn show_old_screens(&self) {
        std::fs::write(self._logs.path().join(OLD_SCREENS), "").expect("the old screens file");
        if matches!(self.mount, Mount::Review | Mount::ReviewStreaming) {
            self.load_page();
        }
    }

    /// Put the table's **Engine Check** filter on or off: with it on, the cards of the sample are
    /// beside the table.
    #[allow(dead_code)]
    pub fn engine_check(&self, on: bool) {
        self.wait_text(ENGINE_CHIP, "");
        let pressed = format!("[...document.querySelectorAll({})].some(e => e.getAttribute('aria-pressed') === 'true')", js_str(ENGINE_CHIP));
        if self.js_bool(&pressed) != on {
            self.click(ENGINE_CHIP, "");
        }
        self.wait_reads("the Engine Check filter", &pressed, on);
    }

    /// Pick `slug` in the **Order** select over the table. It is drawn with the table, after the
    /// rest of the results, so it is waited for: a pick before that is a pick of nothing, which a
    /// person cannot make.
    #[allow(dead_code)]
    pub fn pick_order(&self, slug: &str) {
        const SELECT: &str = "[data-control=\"review-order\"]";
        self.wait_for(
            "the Order select",
            &format!("T.count({}) === 1", js_str(SELECT)),
        );
        let picked = self.js_bool(&format!(
            "(() => {{ const s = document.querySelector({}); s.value = {}; \
             s.dispatchEvent(new Event('change', {{ bubbles: true }})); return true; }})()",
            js_str(SELECT),
            js_str(slug)
        ));
        assert!(
            picked,
            "the Order select went away before {slug} was picked"
        );
    }

    /// Open the review settings with the gear and wait for their fields.
    #[allow(dead_code)]
    pub fn open_review_settings(&self) {
        self.click("[data-control='review-settings']", "");
        self.wait_text(REVIEW_SETTINGS_SHOW, "");
    }

    /// Close the review settings and wait for them to go.
    #[allow(dead_code)]
    pub fn close_review_settings(&self) {
        self.close_settings();
    }

    /// Open the settings of the inspection with the gear at the head of the page, and wait for
    /// what the server answers them.
    #[allow(dead_code)]
    pub fn open_settings(&self) {
        self.click("[data-control='inspection-settings-gear']", "Settings");
        self.wait_settings();
    }

    /// Wait for the settings to be open and read.
    #[allow(dead_code)]
    pub fn wait_settings(&self) {
        self.wait_text(SETTINGS_SHOW, "Finder and models");
    }

    /// Wait for the window that shows a rule to read: with the rule `id` in it, or closed.
    #[allow(dead_code)]
    pub fn wait_rule_text(&self, id: Option<&str>) {
        const WINDOW: &str = "[data-overlay='rule-text']";
        match id {
            Some(id) => self.wait_for(
                &format!("the text of {id}"),
                &format!("T.count(\"{WINDOW} [data-rule='{id}']\") === 1"),
            ),
            None => self.wait_for(
                "the text of a rule to close",
                &format!("T.count(\"{WINDOW}\") === 0"),
            ),
        }
    }

    /// **Back** in the settings, and wait for them to go.
    #[allow(dead_code)]
    pub fn close_settings(&self) {
        self.click(
            &format!("{SETTINGS_SHOW} [data-control='overlay-back']"),
            "Back",
        );
        self.wait_for(
            "the settings closed",
            &format!("T.count({}) === 0", js_str(SETTINGS_SHOW)),
        );
    }

    /// Open the settings, do `with_them` and close them again.
    #[allow(dead_code)]
    pub fn in_settings(&self, with_them: impl FnOnce()) {
        self.open_settings();
        with_them();
        self.close_settings();
    }

    /// Press one of the buttons above the one table (**Queue**, **Conventions** and the others)
    /// and wait for it to be the one that is on.
    #[allow(dead_code)]
    pub fn show_view(&self, label: &str) {
        self.click(&format!("{VIEW_BUTTONS} [data-kind='{label}']"), "");
        self.wait_view(label);
    }

    /// Wait for the button `label` above the one table to be the one that is on, however it got
    /// there (a key, a link, the end of a run).
    #[allow(dead_code)]
    pub fn wait_view(&self, label: &str) {
        self.wait_for(
            &format!("the table on {label}"),
            &format!("({VIEW_ON})() === {}", js_str(label)),
        );
    }

    /// The number on one of the buttons above the one table.
    #[allow(dead_code)]
    pub fn view_count(&self, label: &str) -> u64 {
        let text = self.text(&format!(
            ".kind-switch [data-kind='{label}'] .triage-tab-count"
        ));
        text.trim()
            .replace(',', "")
            .parse()
            .unwrap_or_else(|_| panic!("the number on {label}: {text:?}"))
    }

    /// The labels of the buttons above the one table, in order.
    #[allow(dead_code)]
    pub fn view_labels(&self) -> Vec<String> {
        self.js_string("T.all('.kind-switch [data-kind]').map(e => e.dataset.kind).join('|')")
            .split('|')
            .map(ToString::to_string)
            .collect()
    }

    /// Open the review shell on the inspection that has just finished (the **Review** button of
    /// the finished run) and wait for its tree to draw (#1192).
    pub fn open_review(&self) {
        self.open_review_even_empty();
        self.wait_for("the review tree", "T.count('.tree-node') > 0");
    }

    /// [`Self::open_review`] for an inspection that may have found nothing: its tree has been
    /// read, and may hold no row.
    #[allow(dead_code)]
    pub fn open_review_even_empty(&self) {
        // The page opens on the Queue, so its table may be read already, or be on its way: a press
        // on the button that is on reads nothing again. `settle` waits out the table's own
        // "Loading the tree".
        self.wait_text(REVIEW_OPEN, "");
        let on = format!("T.count(\"{REVIEW_OPEN}[aria-pressed='true']\") > 0");
        let shown = format!("T.count({}) > 0", js_str(REVIEW_SHOWS));
        let reads: &[&str] = if self.js_bool(&format!("({on}) || ({shown})")) {
            &[]
        } else {
            &["/review/tree"]
        };
        let before = self.mark();
        self.click(REVIEW_OPEN, "");
        self.wait_text(REVIEW_SHOWS, "");
        self.settle(before, reads);
    }

    /// [`Self::open_review`] while the server is away: nothing is read, so nothing is waited for.
    #[allow(dead_code)]
    pub fn open_review_without_the_server(&self) {
        self.click(REVIEW_OPEN, "");
    }

    /// [`Self::open_review`] by keyboard.
    #[allow(dead_code)]
    pub fn open_review_by_keyboard(&self) {
        self.js("document.getElementById('review-open').focus()");
        self.key("Enter");
        self.wait_for("the review tree", "T.count('.tree-node') > 0");
    }

    /// Add the seeded repository and propose rules, as a person does (#1193): browse to the
    /// repository's folder (the folder dialog answers with the seed's clone) and press **Propose
    /// rules**. The Inspection screen must be showing. The "This run" block comes up with the
    /// proposed rules.
    #[allow(dead_code)]
    pub fn propose_rules(&self) {
        self.add_repository();
        self.press_propose_rules();
        self.wait_for(
            "the rules to be proposed",
            "T.has('[data-tour=\\'run-inspection\\']', 'Inspect code against selected rules')",
        );
    }

    /// Browse to the seeded repository's folder (the folder dialog answers with the seed's clone)
    /// and wait for the repository to be listed: the first half of [`Self::propose_rules`].
    #[allow(dead_code)]
    pub fn add_repository(&self) {
        self.script_platform(&json!({ "folders": [self.clone] }));
        self.click("[data-tour='repo-add']", "");
        self.wait_text(".onboard-repo-chip-name", "acme/portal");
    }

    /// Press **Propose rules** and wait for nothing: for a test whose proposal fails.
    #[allow(dead_code)]
    pub fn press_propose_rules(&self) {
        self.click(PROPOSE_RULES, "Propose rules");
    }

    /// Wait for **Propose rules** to be there and switched on: no proposal is running.
    #[allow(dead_code)]
    pub fn wait_for_propose_on(&self) {
        self.wait_for(
            "Propose rules to be offered",
            &format!("T.has('{PROPOSE_RULES}:not([disabled])', 'Propose rules')"),
        );
    }

    /// Whether proposed rules are on screen: **Inspect code against selected rules** comes with
    /// them.
    #[allow(dead_code)]
    pub fn rules_are_proposed(&self) -> bool {
        self.js_bool(&format!("T.count({}) > 0", js_str(RUN_INSPECTION)))
    }

    /// Mark the findings table's **Export CSV** as `[data-test='<mark>']` for a click, and say
    /// whether it is there. The proposed rules above it have an Export CSV of their own, in the
    /// toolbar that holds the Inspect button.
    #[allow(dead_code)]
    pub fn mark_findings_export(&self, mark: &str) -> bool {
        self.js_bool(&format!(
            "(() => {{ const one = document.querySelector('[data-control=\"review-export-csv\"]'); \
             if (one) {{ one.setAttribute('data-test', {}); return true; }} \
             const bar = [...document.querySelectorAll('.findings-toolbar')]\
             .find(b => !b.querySelector({})); if (!bar) return false; \
             const btn = [...bar.querySelectorAll('button')]\
             .find(b => b.textContent.trim() === 'Export CSV'); if (!btn) return false; \
             btn.setAttribute('data-test', {}); return true; }})()",
            js_str(mark),
            js_str(RUN_INSPECTION),
            js_str(mark)
        ))
    }

    /// Press **Inspect code against selected rules** and wait for the pre-flight to show its
    /// figures (#1193). The rules must be proposed ([`Self::propose_rules`]). The figures of a
    /// pre-flight that a changed choice made old do not count.
    #[allow(dead_code)]
    ///
    /// The page may show the figures of an earlier pre-flight still, so this first sees the new one
    /// being worked out. The page draws its changes in order: once these figures show, everything the
    /// app drew before them has been drawn.
    pub fn press_inspect(&self) {
        self.js("(() => { window.__planUnderWay = false; \
             const o = new MutationObserver(() => { \
             if (!document.querySelector('#preflight-loading')) return; \
             window.__planUnderWay = true; o.disconnect(); }); \
             o.observe(document.body, { subtree: true, childList: true, attributes: true }); })()");
        self.click(
            "[data-tour='run-inspection']",
            "Inspect code against selected rules",
        );
        self.wait_for(
            "the new pre-flight to show its figures",
            "window.__planUnderWay && !document.querySelector('#preflight-loading') && \
             !document.querySelector('#preflight-changed') && \
             T.has('#inspection-preflight .preflight-figures', 'Spend limit')",
        );
    }

    /// [`Self::propose_rules`], then [`Self::press_inspect`]: the Inspection screen walked to its
    /// pre-flight, up to but not including the Start press.
    #[allow(dead_code)]
    pub fn open_preflight(&self) {
        self.propose_rules();
        self.press_inspect();
    }

    /// Press **Start inspection** on the pre-flight and wait for the run to end on its results,
    /// with the actual cost the run's own meter recorded (#1193). The estimate before the run
    /// uses the same value class, so the wait reads the label: the estimate is on screen from the
    /// start and would not wait for the run at all.
    #[allow(dead_code)]
    pub fn start_and_finish(&self) {
        self.click("#preflight-start", "Start inspection");
        self.wait_for_within(
            "the run's actual cost on the results",
            "[...document.querySelectorAll('.audit-cost-label')].some(e => \
             e.textContent.trim() === 'Actual cost')",
            RUN_PATIENCE,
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
        self.go_to(&url);
        self.install_helpers();
    }

    fn go_to(&self, url: &str) {
        self.tab
            .navigate_to(url)
            .and_then(|tab| tab.wait_until_navigated())
            .unwrap_or_else(|e| {
                panic!("{}", self.with_chrome(format!("loading {url} failed: {e}")))
            });
    }

    /// `failure`, and how the run's Chrome is or how it ended: for a call to the page that failed.
    fn with_chrome(&self, failure: String) -> String {
        format!(
            "{failure}\nChrome: {}",
            self._context.chrome.process.state()
        )
    }

    /// The page's own helper functions (`T.*`), installed after every navigation.
    fn install_helpers(&self) {
        for (helpers, script) in [("helpers", HELPERS_JS), ("press helpers", PRESS_JS)] {
            self.tab.evaluate(script, false).unwrap_or_else(|e| {
                let failure = format!("installing the page's {helpers} failed: {e}");
                panic!("{}", self.with_chrome(failure))
            });
        }
    }

    // ── Reaching the inspection (#1509) ──
    //
    // Every move on the Inspection page is one of these or of the flow helpers above. No other
    // file names the selectors they press (scripts/check-clickthrough-nav-seam.sh).

    /// Go to `place` of the Inspection page of the open project, from any of its screens, and wait
    /// for the place to show. A place that already shows is left as it is.
    ///
    /// Some places are there only once the inspection got to them: [`InspectionPlace::ChooseRules`]
    /// and [`InspectionPlace::Start`] after [`Self::propose_rules`], [`InspectionPlace::RunStatus`]
    /// while a run goes, [`InspectionPlace::ReviewFindings`], the other lists of the table,
    /// [`InspectionPlace::ReviewSettings`] and [`InspectionPlace::ClientPackage`] after a run,
    /// [`InspectionPlace::SavedInspections`] when the project has a saved run and no results open.
    #[allow(dead_code)]
    pub fn open_inspection(&self, place: InspectionPlace) {
        // Schedule is a step below the page: Back leads to it.
        let schedule_shows = self.screen_name() == "Schedule";
        if schedule_shows {
            if matches!(place, InspectionPlace::Schedule) {
                return self.wait_text(SCHEDULE_SHOWS, "");
            }
            self.press_back();
            self.wait_screen_name("Inspection");
        } else if !self.js_bool(&format!("T.has({}, 'Inspection')", js_str(SCREEN_NAME))) {
            self.open_screen(&INSPECTION);
        }
        self.wait_for_screen(&INSPECTION);
        let (selector, text) = place.shows();
        let shown = format!("T.has({}, {})", js_str(selector), js_str(text));
        match place {
            InspectionPlace::Schedule => self.click(SCHEDULE_BUTTON, "Schedule health"),
            InspectionPlace::Start if !self.js_bool(&shown) => self.press_inspect(),
            InspectionPlace::InspectionSettings if !self.js_bool(&shown) => self.open_settings(),
            InspectionPlace::Main
                if self.js_bool(&format!("T.count({}) > 0", js_str(SETTINGS_SHOW))) =>
            {
                self.close_settings();
            }
            InspectionPlace::ReviewSettings if !self.js_bool(&shown) => {
                self.open_inspection(InspectionPlace::ReviewFindings);
                self.open_review_settings();
            }
            // Another list of the table shows: the Queue is read already, so its button is enough.
            InspectionPlace::ReviewFindings if self.js_bool(ANOTHER_VIEW_ON) => {
                self.show_view("Queue");
            }
            InspectionPlace::ReviewFindings
                if !self.js_bool(&format!("T.count({}) > 0", js_str(REVIEW_SHOWS))) =>
            {
                self.open_review();
            }
            _ => {
                if let (Some(label), false) = (place.view_label(), self.js_bool(&shown)) {
                    self.show_view(label);
                }
            }
        }
        self.wait_text(selector, text);
    }

    /// Press **Inspect code against selected rules** and wait for nothing: for a test whose
    /// pre-flight shows something other than its figures. [`Self::press_inspect`] waits for them.
    #[allow(dead_code)]
    pub fn press_inspect_button(&self) {
        self.click(RUN_INSPECTION, "Inspect code against selected rules");
    }

    /// Whether **Inspect code against selected rules** is there and switched on.
    #[allow(dead_code)]
    pub fn inspect_is_on(&self) -> bool {
        self.js_bool(&format!(
            "!!document.querySelector({})",
            js_str(&format!("{RUN_INSPECTION}:not([disabled])"))
        ))
    }

    /// Wait for **Inspect code against selected rules** to be there and switched on (`on`), or
    /// there and switched off. `what` names the wait in its failure.
    #[allow(dead_code)]
    pub fn wait_for_inspect(&self, what: &str, on: bool) {
        let state = if on { ":not([disabled])" } else { "[disabled]" };
        self.wait_for(
            what,
            &format!(
                "!!document.querySelector({})",
                js_str(&format!("{RUN_INSPECTION}{state}"))
            ),
        );
    }

    /// Focus **Inspect code against selected rules** and press Enter.
    #[allow(dead_code)]
    pub fn press_inspect_with_the_keyboard(&self) {
        self.focus_and_enter(RUN_INSPECTION);
    }

    /// Focus the pre-flight's **Start inspection** and press Enter.
    #[allow(dead_code)]
    pub fn press_start_with_the_keyboard(&self) {
        self.focus_and_enter(PREFLIGHT_START);
    }

    fn focus_and_enter(&self, selector: &str) {
        self.js(&format!(
            "document.querySelector({}).focus()",
            js_str(selector)
        ));
        self.key("Enter");
    }

    /// Whether the pre-flight's **Start inspection** is there and switched on.
    #[allow(dead_code)]
    pub fn start_is_on(&self) -> bool {
        self.js_bool(&start_is_on_js())
    }

    /// Wait for the pre-flight's **Start inspection** to be switched on.
    #[allow(dead_code)]
    pub fn wait_for_start_on(&self) {
        self.wait_for("the pre-flight's Start to be on", &start_is_on_js());
    }

    /// Press **Start inspection** and wait for nothing: for a test that looks at the run while it
    /// goes, or at a Start that is switched off. [`Self::start_and_finish`] waits for the end.
    #[allow(dead_code)]
    pub fn press_start(&self) {
        self.click(PREFLIGHT_START, "Start inspection");
    }

    /// Wait for the run to end with **Review** offered on its results; when it never is, the
    /// failure ends with `report` ([`Self::wait_for_reporting`]).
    #[allow(dead_code)]
    pub fn wait_for_review_reporting(&self, report: impl FnOnce(&Self) -> String) {
        self.wait_for_reporting(
            "the run to end and Review to show",
            "T.count('#review-open') > 0",
            report,
        );
    }

    /// Wait for the results' **Queue** tab and press it.
    #[allow(dead_code)]
    pub fn open_queue_tab(&self) {
        self.wait_for(
            "the results' Queue tab",
            "T.all('.kind-tab').some(e => e.textContent.includes('Queue'))",
        );
        self.click(".kind-tab", "Queue");
    }

    /// The same by keyboard.
    #[allow(dead_code)]
    pub fn open_queue_tab_by_keyboard(&self) {
        self.js("document.querySelector('.kind-tab[data-kind=\"Queue\"]').focus()");
        self.key("Enter");
    }

    // ── What the page says ──

    /// Evaluate JS and return its value.
    /// From here on the page moves, as on a machine whose system does not ask for less motion.
    #[allow(dead_code)]
    pub fn with_motion(&self) {
        self.tab
            .call_method(Emulation::SetEmulatedMedia {
                media: None,
                features: Some(vec![Emulation::MediaFeature {
                    name: "prefers-reduced-motion".to_string(),
                    value: "no-preference".to_string(),
                }]),
            })
            .unwrap_or_else(|e| {
                panic!(
                    "{}",
                    self.with_chrome(format!("turning motion on failed: {e}"))
                )
            });
    }

    /// Write a picture of the window as `<name>.png` into the folder `CAMERATA_CLICK_PICTURES`
    /// names. Without it nothing is taken: the pictures are for people, no test compares them.
    #[allow(dead_code)]
    pub fn picture(&self, name: &str) {
        use headless_chrome::protocol::cdp::Page::CaptureScreenshotFormatOption::Png;
        let Some(folder) = std::env::var_os("CAMERATA_CLICK_PICTURES") else {
            return;
        };
        let taken = self.tab.capture_screenshot(Png, None, None, true);
        let taken = taken.unwrap_or_else(|e| panic!("{}", self.with_chrome(e.to_string())));
        let file = Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(&file, taken).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
    }

    /// Size the window the page is drawn in, in CSS pixels (a short or a narrow window).
    pub fn set_window(&self, width: u32, height: u32) {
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
            .unwrap_or_else(|e| {
                panic!(
                    "{}",
                    self.with_chrome(format!("sizing the window to {width}x{height} failed: {e}"))
                )
            });
        self.wait_for(
            &format!("the window to be {width}x{height}"),
            &format!("window.innerWidth === {width} && window.innerHeight === {height}"),
        );
    }

    /// What `expr` comes to in the page. An error it throws there is not reported and reads as
    /// `Null`: a script that has to have done something says so itself, and the test checks that
    /// ([`Self::pick_order`]).
    pub fn js(&self, expr: &str) -> Value {
        self.js_within(expr, ANSWER_LIMIT)
    }

    /// [`Self::js`], failing when the page has not answered within `limit`.
    pub fn js_within(&self, expr: &str, limit: Duration) -> Value {
        let (answer, answered) = std::sync::mpsc::channel();
        let (tab, asked) = (self.tab.clone(), expr.to_string());
        std::thread::spawn(move || {
            let _ = answer.send(tab.evaluate(&asked, true));
        });
        let obj = answered
            .recv_timeout(limit)
            .unwrap_or_else(|_| {
                let answers = self._context.chrome.alive();
                let limit = limit.as_secs();
                let failure = format!(
                    "the page never answered within {limit}s (Chrome itself: {answers:?}):\n{expr}"
                );
                panic!("{}", self.with_chrome(failure))
            })
            .unwrap_or_else(|e| panic!("{}", self.with_chrome(format!("JS failed: {e}\n{expr}"))));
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
        self.wait_page(what, expr, PATIENCE, report);
    }

    /// [`Self::wait_for`] with its own deadline.
    #[allow(dead_code)]
    pub fn wait_for_within(&self, what: &str, expr: &str, limit: Duration) {
        self.wait_page(what, expr, limit, |_| String::new());
    }

    /// The one page wait behind the three above: the failure says how long it waited, for what,
    /// what the page said, what the liveview build logged and what `report` adds.
    fn wait_page(
        &self,
        what: &str,
        expr: &str,
        limit: Duration,
        report: impl FnOnce(&Self) -> String,
    ) {
        if let Err(timed_out) = wait_on(what, limit, POLL, || self.js_bool(expr)) {
            panic!(
                "{timed_out} ({expr}). The page said:\n{}\n--- liveview log ---\n{}{}",
                self.page_text().chars().take(2500).collect::<String>(),
                read_log(self._logs.path(), "liveview.err"),
                report(self)
            );
        }
    }

    /// Wait until `what` is true of the stack itself (the server's files, the request log): for
    /// a condition no page expression can see. Fails with `what` and `context()`'s answer.
    #[allow(dead_code)]
    pub fn wait_on_state(
        &self,
        what: &str,
        done: impl FnMut() -> bool,
        context: impl Fn() -> String,
    ) {
        if let Err(timed_out) = wait_on(what, PATIENCE, POLL, done) {
            panic!("{timed_out}: {}", context());
        }
    }

    /// Wait until the page has drawn `frames` more animation frames: a quiet stretch measured in
    /// the page's own frames, not in wall time. It counts the page's frames only and does not look
    /// at the proxy or the network; a caller that needs nothing in flight checks that itself. A
    /// loaded machine draws fewer frames a second, so the stretch grows with the load (#775) and a
    /// late request still has the same number of frames to show itself in.
    pub fn wait_frames(&self, frames: u32) {
        let from = self.js("T.frames()").as_u64().unwrap_or(0);
        self.wait_for(
            &format!("the page to draw {frames} more frames"),
            &format!("T.frames() >= {}", from + u64::from(frames)),
        );
    }

    /// Wait until the page expression `expr` reads `want`: the read for a value the test already
    /// knows, in place of one look and an assertion. A look straight after an open, a press or a
    /// restart can come before the page has drawn, and reads nothing. When the value never comes,
    /// the failure names `what`, the last thing read and the value wanted. An expression that
    /// fails because its element is not there yet reads nothing (`null`), so it is waited on too.
    #[allow(dead_code)]
    pub fn wait_reads(&self, what: &str, expr: &str, want: impl Into<Value>) {
        self.wait_reads_within(what, expr, want, PATIENCE);
    }

    /// [`Self::wait_reads`] with its own deadline.
    #[allow(dead_code)]
    pub fn wait_reads_within(
        &self,
        what: &str,
        expr: &str,
        want: impl Into<Value>,
        limit: Duration,
    ) {
        let want = want.into();
        let mut last = Value::Null;
        let waited = wait_on(what, limit, POLL, || {
            last = self.js(expr);
            last == want
        });
        if let Err(timed_out) = waited {
            panic!(
                "{timed_out}: it last read {last}, not {want} ({expr}). The page said:\n{}\n\
                 --- liveview log ---\n{}",
                self.page_text().chars().take(2500).collect::<String>(),
                read_log(self._logs.path(), "liveview.err")
            );
        }
    }

    /// The list of strings the page expression `expr` returns. An array comes back from the page
    /// as a handle, not a value: ask for its JSON.
    fn js_string_list(&self, expr: &str) -> Vec<String> {
        serde_json::from_str(&self.js_string(&format!("JSON.stringify({expr})")))
            .unwrap_or_else(|e| panic!("the page's {expr} is not a JSON list of strings: {e}"))
    }

    /// Every toast the page has shown since it loaded, oldest first, whether or not it is still
    /// on screen (one entry for each toast, so two with the same words are two entries). Read what
    /// a toast said from here, never from the screen (#775).
    #[allow(dead_code)]
    pub fn toasts(&self) -> Vec<String> {
        self.js_string_list("T.toasts()")
    }

    /// The error toasts the page has shown since it loaded, oldest first, whether or not they are
    /// still on screen (one entry for each toast). A refusal while a save is awaited is one of
    /// these (#1230); the boot warning and info toasts are not.
    #[allow(dead_code)]
    pub fn error_toasts(&self) -> Vec<String> {
        self.js_string_list("T.errorToasts()")
    }

    /// Wait until a toast reading `text` has been shown since the page loaded, even if it has
    /// left since. The page records every toast the moment it appears (`T.toasts`), so a loaded
    /// machine that looks late still finds it; waiting on what is on screen now does not (#775).
    #[allow(dead_code)]
    pub fn wait_toast(&self, text: &str) {
        self.wait_for(
            &format!("a toast reading {text:?} to have been shown"),
            &format!("T.sawToast({})", js_str(text)),
        );
    }

    /// Wait until `count` toasts reading `text` have been shown since the page loaded. A toast
    /// that shows the same words as an earlier one is another toast: waiting for the second one
    /// does not pass on the first.
    #[allow(dead_code)]
    pub fn wait_toast_count(&self, text: &str, count: usize) {
        self.wait_for(
            &format!("{count} toasts reading {text:?} to have been shown"),
            &format!("T.toastCount({}) >= {count}", js_str(text)),
        );
    }

    /// The id of this test's browser context in the run's Chrome (disposed of when the stack
    /// drops).
    #[allow(dead_code)]
    pub fn browser_context(&self) -> &str {
        &self._context.id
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
            // Let the page answer the focus (if the mark gave one) before the press: it draws
            // two frames, and the press itself then waits for the page to hold still.
            self.wait_frames(2);
            // `retry` is judged on the browser's own error text, never on our prefix.
            let (failure, retry) = match self.tab.find_element("[data-t-click]") {
                Err(e) => {
                    let text = e.to_string();
                    // "No element found": the node re-drawn after the mark lost it. Nothing was
                    // pressed yet, so it is marked again like any other re-drawn target.
                    let retry = text.contains("detached")
                        || text.contains("No node")
                        || text.contains("No element found");
                    let gone = format!("the marked element is gone: {text}");
                    (if retry { gone } else { self.with_chrome(gone) }, retry)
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
        let mut verdict = String::new();
        // A press that was never recorded is an answer too ("none"), so the wait ends either way.
        let _ = wait_on("the page to record the press", PRESS_LANDS, POLL, || {
            verdict = self.js_string("T.verdict()");
            verdict != "none"
        });
        verdict
    }

    /// Press one key (a name from the US keyboard layout: `ArrowDown`, `Enter`, `a`, `Escape`).
    pub fn key(&self, key: &str) {
        self.tab.press_key(key).unwrap_or_else(|e| {
            panic!(
                "{}",
                self.with_chrome(format!("pressing {key} failed: {e}"))
            )
        });
    }

    /// A real mouse press at the page point (`x`, `y`), with no scroll-into-view wait and no
    /// target check. After a real Esc key press headless Chrome stops producing frames, so the
    /// wait inside [`Self::click`] (which resolves on a frame) never returns; a bare press still
    /// lands. The caller says what is under the point (`elementFromPoint`) and what the press did.
    pub fn press_at(&self, x: f64, y: f64) {
        self.tab
            .click_point(headless_chrome::browser::tab::point::Point { x, y })
            .unwrap_or_else(|e| {
                panic!(
                    "{}",
                    self.with_chrome(format!("pressing at ({x}, {y}) failed: {e}"))
                )
            });
    }

    /// Press a key with Control held.
    pub fn ctrl_key(&self, key: &str) {
        self.tab
            .press_key_with_modifiers(key, Some(&[ModifierKey::Ctrl]))
            .unwrap_or_else(|e| {
                panic!(
                    "{}",
                    self.with_chrome(format!("pressing Ctrl+{key} failed: {e}"))
                )
            });
    }

    /// Focus the first element matching `selector` (that contains `text`) and type `value`
    /// into it, replacing what was there.
    pub fn type_into(&self, selector: &str, text: &str, value: &str) {
        self.wait_for(
            &format!("{selector} {text:?} to type into"),
            &format!("T.focus({}, {})", js_str(selector), js_str(text)),
        );
        self.tab.send_character(value).unwrap_or_else(|e| {
            panic!(
                "{}",
                self.with_chrome(format!("typing into {selector} failed: {e}"))
            )
        });
    }

    // ── What the shell says ──

    /// The progress strip's numbers, as the person sees them, and the Held count.
    pub fn strip(&self) -> Strip {
        Strip::parse(&self.text(".review-strip"))
    }

    /// Wait for the strip to read `expected`, then say so: the end of every test.
    pub fn assert_shell_counts(&self, expected: &Strip) {
        let mut seen = self.strip();
        let waited = wait_on(
            "the strip to read the expected counts",
            PATIENCE,
            POLL,
            || {
                seen = self.strip();
                &seen == expected
            },
        );
        if let Err(timed_out) = waited {
            panic!(
                "{timed_out}: the strip reads {seen:?}, expected {expected:?}\nstrip text: {:?}",
                self.text(".review-strip")
            );
        }
        // And the server agrees with the screen: the strip is the server's counts, not a copy
        // of a stale read. Over the one table it counts the table's rows, so what the server has
        // under the other buttons (a convention) comes off.
        let mut truth = Strip::of_server(&get_json(&format!("{}/review", self.api)));
        if self.js_bool("T.count('.kind-switch') > 0") {
            for state in self.states_under_other_buttons() {
                truth.total -= 1;
                *truth.bucket(&state) -= 1;
            }
        }
        assert_eq!(
            &truth, expected,
            "the server's counts disagree with the strip"
        );
    }

    /// The decision ("" for none) of every row the server has that is not under **Queue**.
    fn states_under_other_buttons(&self) -> Vec<String> {
        let tree = get_json(&format!("{}/review/tree", self.api));
        let nodes = tree["nodes"].as_array().expect("the tree");
        let areas = nodes.iter().filter_map(|n| n["id"].as_str());
        let mut out = Vec::new();
        for area in areas.filter(|id| id.starts_with("cat:")) {
            let mut after = String::new();
            let mut next = Some(String::new());
            while next.is_some() {
                let page = get_json(&format!(
                    "{}/review/sites?node={area}&limit=500{after}",
                    self.api
                ));
                next = page["next_cursor"].as_str().map(str::to_string);
                if let Some(cursor) = &next {
                    let hex: String = cursor.bytes().map(|b| format!("%{b:02X}")).collect();
                    after = format!("&cursor={hex}");
                }
                let rows: Vec<SiteRow> =
                    serde_json::from_value(page["rows"].clone()).expect("the area's rows");
                out.extend(
                    rows.iter()
                        .filter(|r| r.thrown_out_reason.is_none())
                        .filter(|r| surface_of_row(r) != KindSurface::Queue)
                        .map(|r| match r.decision.as_ref().map(|d| &d.state) {
                            None | Some(DecisionState::EngineRestored) => "",
                            Some(DecisionState::Confirmed) => "confirmed",
                            Some(DecisionState::Ignored) => "ignored",
                            Some(DecisionState::FalsePositive) => "false_positive",
                            Some(DecisionState::TechDebtNow | DecisionState::TechDebtLater) => {
                                "tech_debt_later"
                            }
                            Some(DecisionState::MergedInto(_)) => "merged",
                        })
                        .map(str::to_string),
                );
            }
        }
        out
    }

    /// Take the server away from the app, or bring it back. The test's own reads still reach it.
    #[allow(dead_code)]
    pub fn server_away(&self, away: bool) {
        self._proxy.away.store(away, Ordering::SeqCst);
    }

    /// Cut off every write to a path that ends with `ending` before it reaches the server, or let
    /// them through again (`None`). Reads and other writes are answered meanwhile.
    pub fn cut_writes(&self, ending: Option<&str>) {
        *self
            ._proxy
            .cut
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = ending.map(str::to_string);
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

    /// Wait until the server's own file `name` satisfies `ready`: a write the screen has already
    /// shown reaches the store in requests of its own.
    #[allow(dead_code)]
    pub fn wait_for_store(&self, what: &str, name: &str, ready: impl Fn(&Value) -> bool) {
        self.wait_on_state(
            what,
            || self.try_store(name).is_some_and(|held| ready(&held)),
            || format!("the {name} store holds {:?}", self.try_store(name)),
        );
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
        let mut found = None;
        let waited = wait_on(
            &format!("{what} (a {call} call after the first {after})"),
            PATIENCE,
            Duration::from_millis(100),
            || {
                found = self
                    .platform_calls()
                    .into_iter()
                    .skip(after)
                    .find(|c| c["call"] == call);
                found.is_some()
            },
        );
        match (waited, found) {
            (Ok(_), Some(found)) => found,
            (waited, _) => panic!(
                "{}. The calls: {:?}. The page said:\n{}\n--- liveview log ---\n{}",
                waited
                    .err()
                    .map_or_else(|| "no call found".to_string(), |e| e.to_string()),
                self.platform_calls(),
                self.page_text().chars().take(2500).collect::<String>(),
                read_log(self._logs.path(), "liveview.err")
            ),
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
    let server_port = own_port();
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

/// [`wait_on`] for the processes a stack starts: `what` names the one it waits for.
fn wait_until(
    what: &str,
    limit: Duration,
    done: impl FnMut() -> bool,
) -> Result<(), wait::TimedOut> {
    wait_on(what, limit, Duration::from_millis(50), done).map(|_| ())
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
                // The strip's buttons follow its last number.
                ["Merged", n, ..] => s.merged = num(n),
                ["Held", n, ..] => s.held = num(n),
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
const HELPERS_JS: &str = r#"
// Every toast the page showed, and a count of its animation frames, both kept from the first
// load of this page: the waits on them (`wait_toast`, `wait_frames`) read what happened, not what
// is on screen at the moment they look (#775).
if (!window.__recording) {
  window.__recording = true;
  window.__toastsSeen = [];
  window.__errorToastsSeen = [];
  // Each toast element is recorded once for each text it shows, so a second toast with the same
  // words is a second entry: a wait for the second one does not pass on the first.
  const recorded = new WeakMap();
  window.__frames = 0;
  (function frame() { window.__frames += 1; requestAnimationFrame(frame); })();
  new MutationObserver(() => {
    for (const m of document.querySelectorAll('.toast-msg')) {
      const text = (m.textContent || '').trim();
      if (text && recorded.get(m) !== text) {
        recorded.set(m, text);
        window.__toastsSeen.push(text);
        if (m.closest('.toast.error')) window.__errorToastsSeen.push(text);
      }
    }
  }).observe(document.documentElement, { childList: true, subtree: true, characterData: true });
}
window.T = {
  frames: () => window.__frames,
  toasts: () => [...window.__toastsSeen],
  errorToasts: () => [...window.__errorToastsSeen],
  sawToast: (text) => window.__toastsSeen.some((t) => t.includes(text)),
  toastCount: (text) => window.__toastsSeen.filter((t) => t.includes(text)).length,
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
  // Scroll to `e` as a person does. The app keeps an opened review at its table until the person
  // does something: a scroll by script alone is taken back, under the press that follows it.
  bring: (e) => {
    e.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
    e.scrollIntoView({ block: 'center' });
  },
  mark: (sel, text) => {
    window.T.unmark();
    const e = window.T.find(sel, text);
    if (!e) return false;
    window.T.bring(e);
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
    window.T.bring(e);
    window.T.arm(e);
    return true;
  },
  // Mark `inner` inside the first `row` whose text contains `text`.
  markIn: (row, text, inner) => {
    window.T.unmark();
    const r = window.T.find(row, text);
    const e = r && r.querySelector(inner);
    if (!e) return false;
    window.T.bring(e);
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

/// The requests a test reads are the ones the app sent, wherever the network cuts them: a letter of
/// several bytes can come in two reads.
#[test]
fn the_proxy_logs_a_body_as_it_was_sent_also_when_a_letter_is_cut_in_two() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let log = Log::default();
    let proxy = Proxy::start(server.local_addr().unwrap().port(), log.clone(), None);
    let mut app = TcpStream::connect(("127.0.0.1", proxy.port)).unwrap();
    let (mut arrived, _) = server.accept().unwrap();

    let body = json!({ "system": "one \u{2014} two", "model": "the last field" }).to_string();
    let head = format!(
        "POST /api/chat HTTP/1.1\r\ncontent-length: {}\r\n\r\n",
        body.len()
    );
    let request = [head.as_bytes(), body.as_bytes()].concat();
    let cut = head.len() + body.find('\u{2014}').unwrap() + 1;
    // The second part goes once the first is through, so the proxy reads them apart.
    for part in [&request[..cut], &request[cut..]] {
        app.write_all(part).unwrap();
        arrived.read_exact(&mut vec![0; part.len()]).unwrap();
    }

    let logged = log.lock().unwrap_or_else(PoisonError::into_inner);
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].body, body);
}
