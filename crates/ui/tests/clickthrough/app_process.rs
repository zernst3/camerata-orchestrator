//! The whole-app server as a process of its own (#1188), so a test can kill it for real.
//!
//! `app_server.rs` serves the router in the test's process, which cannot be killed without ending
//! the test. A crash test needs the opposite: a server that dies the way a crashed app does,
//! SIGKILL, with no destructor run, so the lock on a run, its open segment and the scan mirror
//! are left as a real crash leaves them. The recorded judgments (the rehearsal's finder and
//! batch API) are test support that only exists in a test build, never in the server binary, so
//! the server of this lane is the test binary itself, started again with one environment variable:
//! the entry test ([`ENTRY`], defined by the binary that uses this lane) sees it, serves the same
//! [`AppServer`] and waits to be killed. A small control server beside it lets the test hold the
//! finder's pieces after some have run, and read what the finder was asked.
//!
//! Everything else is as in `app_server.rs`: the server has the zero-token environment, the dead
//! API address, the fake tools and no keychain, and it reads and writes the same data and state
//! folders when it is started again.

#![allow(dead_code)]

use std::io::Write;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum07::extract::{Path as UrlPath, State};
use axum07::routing::{get, post};
use axum07::{Json, Router};
use serde_json::{json, Value};

use super::watchdog::Killed;
use super::{get_json, post_json};
use crate::app_server::{AppServer, GateHold};

/// The name of the test that is the server process's `main`. The binary that uses this lane
/// defines a `#[test]` of this name that calls [`serve_if_asked`].
pub const ENTRY: &str = "serve_the_app_as_a_process";

/// Set, to the folder holding `seed` and `state`, only in the server process.
const ASKED: &str = "CAMERATA_CLICKTHROUGH_SERVER_FOLDER";
/// Set to the file the server process writes its two ports to once it listens.
const READY: &str = "CAMERATA_CLICKTHROUGH_SERVER_READY";

// ── The server process ────────────────────────────────────────────────────────────────────

/// What the control server acts on.
struct Control {
    server: Arc<AppServer>,
    /// The held gate, while the test holds the finder's pieces.
    hold: Mutex<Option<GateHold>>,
}

fn held(control: &Control) -> std::sync::MutexGuard<'_, Option<GateHold>> {
    control
        .hold
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// In the server process, serve and never return; anywhere else, return false.
pub fn serve_if_asked() -> bool {
    let Some(folder) = std::env::var_os(ASKED) else {
        return false;
    };
    let folder = PathBuf::from(folder);
    let server = Arc::new(AppServer::start(
        &folder.join("seed"),
        &folder.join("state"),
    ));
    let control = Arc::new(Control {
        server: server.clone(),
        hold: Mutex::new(None),
    });
    let listener = TcpListener::bind("127.0.0.1:0").expect("the control server binds");
    listener.set_nonblocking(true).expect("a non-blocking one");
    let control_port = listener.local_addr().expect("an address").port();
    let router = Router::new()
        .route("/hold-after/:n", post(hold_after))
        .route("/open", post(open))
        .route("/opened", post(opened))
        .route("/fail-propose/:status", post(fail_propose))
        .route("/quit", post(quit))
        .route("/stats", get(stats))
        .with_state(control);
    server.spawn(async move {
        let listener = tokio::net::TcpListener::from_std(listener).expect("a tokio listener");
        let _ = axum07::serve(listener, router).await;
    });
    // Ready: the file appears whole, with both ports.
    let ready = std::env::var_os(READY).expect("the server process is told where to say it is up");
    let ready = PathBuf::from(ready);
    let partial = ready.with_extension("partial");
    std::fs::write(&partial, format!("{} {control_port}", server.port)).expect("the ready file");
    std::fs::rename(&partial, &ready).expect("the ready file is put in place");
    // Served until killed. The watchdog of the harness kills it if the test process is gone.
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

async fn hold_after(State(c): State<Arc<Control>>, UrlPath(n): UrlPath<usize>) -> Json<Value> {
    *held(&c) = Some(c.server.finder_gate.hold_after(n));
    Json(json!({ "ok": true }))
}

async fn open(State(c): State<Arc<Control>>) -> Json<Value> {
    drop(held(&c).take());
    Json(json!({ "ok": true }))
}

async fn opened(State(c): State<Arc<Control>>) -> Json<Value> {
    c.server.opened();
    Json(json!({ "ok": true }))
}

async fn fail_propose(State(c): State<Arc<Control>>, UrlPath(status): UrlPath<u16>) -> Json<Value> {
    c.server.scan_faults.fail_next(status, "{}");
    Json(json!({ "ok": true }))
}

/// The app closed by the operator: the process ends at once with a success status, after the
/// answer is on its way.
async fn quit() -> Json<Value> {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_millis(100));
        std::process::exit(0);
    });
    Json(json!({ "ok": true }))
}

async fn stats(State(c): State<Arc<Control>>) -> Json<Value> {
    let (after_open, during_seed) = c.server.provider_connections();
    let recorded = c.server.finder.turns.load(Ordering::SeqCst)
        + c.server
            .batches
            .accepted
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len();
    Json(json!({
        "piece_runs": c.server.piece_runs(),
        "recorded_answers": recorded,
        "model_calls_after_open": after_open,
        "model_calls_during_seed": during_seed,
    }))
}

// ── The test's side ───────────────────────────────────────────────────────────────────────

/// A whole-app server running as a process of its own, and the test's hand on it.
pub struct ProcessServer {
    child: Killed,
    /// The app's port (what the liveview build reads through the proxy).
    pub port: u16,
    control: String,
}

impl ProcessServer {
    /// Start the server process over `folder` (`seed` and `state` inside it), and wait until it
    /// listens. `logs` gets its output (`server.log`).
    pub fn start(folder: &Path, logs: &Path, test_binary_name: &str) -> Self {
        let ready = logs.join("server-ready");
        let _ = std::fs::remove_file(&ready);
        let log = std::fs::File::create(logs.join("server.log")).expect("a log file");
        let exe = std::env::current_exe().expect("this test binary's own path");
        // The test binary started again: no test downloads (#587), whatever it runs.
        let mut command = camerata_test_env::offline_command(&exe);
        let child = command
            .args([
                "--exact",
                test_binary_name,
                "--nocapture",
                "--test-threads",
                "1",
            ])
            .env(ASKED, folder)
            .env(READY, &ready)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log.try_clone().expect("a log handle")))
            .stderr(Stdio::from(log))
            .spawn()
            .expect("the server process starts");
        let child = Killed(child);
        let started = std::time::Instant::now();
        let ports = loop {
            if let Ok(text) = std::fs::read_to_string(&ready) {
                break text;
            }
            assert!(
                started.elapsed() < Duration::from_secs(120),
                "the server process did not come up:\n{}",
                std::fs::read_to_string(logs.join("server.log")).unwrap_or_default()
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        let mut ports = ports.split_whitespace().map(|p| p.parse::<u16>());
        let port = ports.next().and_then(Result::ok).expect("the app's port");
        let control = ports.next().and_then(Result::ok).expect("the control port");
        Self {
            child,
            port,
            control: format!("http://127.0.0.1:{control}"),
        }
    }

    /// The server process's id.
    pub fn pid(&self) -> u32 {
        self.child.0.id()
    }

    fn call(&self, route: &str) {
        let (status, body) = post_json(&format!("{}{route}", self.control), &json!({}));
        assert_eq!(status, 200, "{route}: {body}");
    }

    /// Let `n` finder pieces start and hold the rest, until [`Self::open_gate`].
    pub fn hold_after(&self, n: usize) {
        self.call(&format!("/hold-after/{n}"));
    }

    /// Let every held piece go.
    pub fn open_gate(&self) {
        self.call("/open");
    }

    /// Note that the stack has opened (what the seed asked of a provider is the seed's).
    pub fn opened(&self) {
        self.call("/opened");
    }

    /// The next Propose rules is answered `status` instead, once.
    pub fn fail_next_propose(&self, status: u16) {
        self.call(&format!("/fail-propose/{status}"));
    }

    fn stats(&self) -> Value {
        get_json(&format!("{}/stats", self.control))
    }

    /// How many finder pieces this process has been asked to run.
    pub fn piece_runs(&self) -> usize {
        self.stats()["piece_runs"]
            .as_u64()
            .expect("a count of pieces") as usize
    }

    /// How many answers the recorded judgments gave (the meter must show exactly that many).
    pub fn recorded_answers(&self) -> usize {
        self.stats()["recorded_answers"]
            .as_u64()
            .expect("a count of answers") as usize
    }

    /// What model providers were asked after the stack opened, and during the seed.
    pub fn model_calls(&self) -> (Vec<String>, Vec<String>) {
        let stats = self.stats();
        let list = |key: &str| -> Vec<String> {
            stats[key]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        (
            list("model_calls_after_open"),
            list("model_calls_during_seed"),
        )
    }

    /// Close the app the way an operator does: the process ends with a success status of its own.
    /// What a run left on disk is what it wrote before, with nothing killed in the middle.
    pub fn quit(mut self) {
        let _ = post_json(&format!("{}/quit", self.control), &json!({}));
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = self.child.0.try_wait().expect("the process is polled") {
                break status;
            }
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "the server process did not end when the app was closed"
            );
            std::thread::sleep(Duration::from_millis(50));
        };
        assert!(status.success(), "the app closed cleanly: {status:?}");
    }

    /// SIGKILL the process and wait for it: no destructor runs, so what a crash leaves on disk is
    /// what stays. Fails the test if the process ended any other way.
    pub fn sigkill(mut self) {
        use std::os::unix::process::ExitStatusExt;
        self.child.0.kill().expect("SIGKILL is sent");
        let status = self.child.0.wait().expect("the process is reaped");
        assert_eq!(
            status.signal(),
            Some(9),
            "the server process ended by SIGKILL, not any other way: {status:?}"
        );
        let _ = std::io::stdout().flush();
    }
}
