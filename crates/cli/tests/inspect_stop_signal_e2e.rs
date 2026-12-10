#![allow(clippy::unwrap_used)]
//! Real SIGINTs and SIGTERMs to a real process (#583): the stop listener is running from the
//! moment it is set up, on a thread of its own, so the first Ctrl+C (or SIGTERM) starts the stop,
//! a second Ctrl+C exits at once with 130, and the process is gone within 10 seconds of the first
//! signal (130 for Ctrl+C, 143 for SIGTERM) even while the pipeline's own thread is blocked.
//!
//! The child is this test binary, run again with an environment variable naming the role it plays.
//! "At once" holds because the child hands no run to the listener: with a run attached, a second
//! Ctrl+C first cancels its live batches within the window (#697, `operator_stop/listener.rs`).

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CHILD: &str = "CAMERATA_STOP_SIGNAL_CHILD";

/// The child's half: set the listener up, say so, then block the thread as a stuck pipeline would
/// (`blocked`), or wait for the first signal and exit 3 (`once`).
#[test]
fn stop_signal_child() {
    let Ok(role) = std::env::var(CHILD) else {
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let stop = camerata::inspect_cmd::operator_stop::spawn_stop_listener();
        println!("READY");
        use std::io::Write;
        std::io::stdout().flush().unwrap();
        if role == "blocked" {
            // The pipeline's thread never yields again.
            std::thread::sleep(Duration::from_secs(60));
            drop(stop);
        } else {
            tokio::select! {
                _ = stop => std::process::exit(3),
                () = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
        }
    });
    // Reaching here means no signal was handled.
    std::process::exit(0);
}

fn child(role: &str) -> Child {
    let mut c = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stop_signal_child",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(CHILD, role)
        .env("CAMERATA_OFFLINE", "1")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let out = c.stdout.take().unwrap();
    let mut lines = BufReader::new(out).lines();
    loop {
        let line = lines.next().expect("the child said READY").unwrap();
        if line.contains("READY") {
            break;
        }
    }
    c
}

fn sigint(c: &Child) {
    signal(c, "-INT");
}

fn signal(c: &Child, which: &str) {
    let ok = Command::new("kill")
        .args([which, &c.id().to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok, "kill {which}");
}

/// The child's exit status, waiting at most `limit`.
fn exit_within(c: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if let Some(status) = c.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = c.kill();
    let _ = c.wait();
    None
}

#[cfg(unix)]
#[test]
fn a_second_ctrl_c_exits_at_once_with_the_stop_code_while_the_pipeline_is_blocked() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let mut c = child("blocked");
    sigint(&c);
    std::thread::sleep(Duration::from_millis(300));
    sigint(&c);
    let status = exit_within(&mut c, Duration::from_secs(10))
        .expect("the second Ctrl+C exited the process within seconds");
    assert_eq!(
        status.code(),
        Some(130),
        "a second Ctrl+C exits at once with 130: {status:?}"
    );
}

#[cfg(unix)]
#[test]
fn the_first_ctrl_c_starts_the_stop_and_never_kills_the_process_outright() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let mut c = child("once");
    sigint(&c);
    let status = exit_within(&mut c, Duration::from_secs(10)).expect("the stop came through");
    assert_eq!(
        status.code(),
        Some(3),
        "the stop future resolved: {status:?}"
    );
}

/// The stop's window (owner's binding answer, 2026-11-30): after the first Ctrl+C the process is
/// gone within 10 seconds with 130, even when the pipeline's own thread never yields again.
#[cfg(unix)]
#[test]
fn one_ctrl_c_exits_130_within_ten_seconds_even_while_the_pipeline_is_blocked() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let mut c = child("blocked");
    let sent = Instant::now();
    sigint(&c);
    let status = exit_within(&mut c, Duration::from_secs(15));
    let took = sent.elapsed();
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(130),
        "one Ctrl+C ended the process with 130: {status:?} after {took:?}"
    );
    assert!(
        took <= Duration::from_millis(10_500),
        "the stop took {took:?}, past its 10 second window"
    );
}

/// SIGTERM is the same stop, and exits 143, the shell's code for a process ended by SIGTERM.
#[cfg(unix)]
#[test]
fn one_sigterm_exits_143_within_ten_seconds_even_while_the_pipeline_is_blocked() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let mut c = child("blocked");
    let sent = Instant::now();
    signal(&c, "-TERM");
    let status = exit_within(&mut c, Duration::from_secs(15));
    let took = sent.elapsed();
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(143),
        "one SIGTERM ended the process with 143: {status:?} after {took:?}"
    );
    assert!(
        took <= Duration::from_millis(10_500),
        "the stop took {took:?}, past its 10 second window"
    );
}

/// #851: closing the terminal sends SIGHUP, and SIGHUP is the same stop as SIGTERM: the first one
/// starts the stop and never kills the process outright. Before #851 it ended the process at
/// once, with no stop, so the live batches kept running and billing unrecorded.
#[cfg(unix)]
#[test]
fn the_first_sighup_starts_the_stop_and_never_kills_the_process_outright() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let mut c = child("once");
    signal(&c, "-HUP");
    let status = exit_within(&mut c, Duration::from_secs(10)).expect("the stop came through");
    assert_eq!(
        status.code(),
        Some(3),
        "the stop future resolved: {status:?}"
    );
}

/// #851: one SIGHUP while the pipeline's thread is blocked ends the process within the stop's
/// window with 129, the shell's code for a process SIGHUP ends.
#[cfg(unix)]
#[test]
fn one_sighup_exits_129_within_ten_seconds_even_while_the_pipeline_is_blocked() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let mut c = child("blocked");
    let sent = Instant::now();
    signal(&c, "-HUP");
    let status = exit_within(&mut c, Duration::from_secs(15));
    let took = sent.elapsed();
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(129),
        "one SIGHUP ended the process with 129: {status:?} after {took:?}"
    );
    assert!(
        took <= Duration::from_millis(10_500),
        "the stop took {took:?}, past its 10 second window"
    );
}
