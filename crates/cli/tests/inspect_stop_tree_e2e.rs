#![allow(clippy::unwrap_used)]
//! The command line's exits on a signal stop every child's process tree (#867). Children lead
//! process groups of their own, so the terminal's signal no longer reaches them, and both exits
//! end the process with `std::process::exit`, which runs no destructors, so no child's owner is
//! dropped. Without [`camerata_process_tree::stop_every_tree`] first, what a check or a tool
//! started would run on after the command line is gone, and keep billing. Two exits: the stop
//! listener's (an inspection) and the default stop of every other command
//! (`camerata::tree_stop`).
//!
//! The child is this test binary, run again with environment variables naming the stop it sets up
//! and holding the shell line that plants the grandchild. It starts that line through the process
//! tree, holds the owner (never dropped) and blocks as a stuck pipeline would.
#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use camerata_process_tree::TreeCommand;
use camerata_test_env::planted::PlantedGrandchild;

const CHILD: &str = "CAMERATA_STOP_TREE_CHILD";
const STOP: &str = "CAMERATA_STOP_TREE_STOP";

/// The child's half: set the listener up, start the planted line through the process tree, say
/// so, then block the thread.
#[test]
fn stop_tree_child() {
    let Ok(script) = std::env::var(CHILD) else {
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        // The command line's default stop is installed first, as `main` does.
        camerata::tree_stop::install();
        let stop = (std::env::var(STOP).as_deref() == Ok("listener"))
            .then(camerata::inspect_cmd::operator_stop::spawn_stop_listener);
        let tree = tokio::process::Command::new("sh")
            .arg("-c")
            .arg(&script)
            .spawn_tree()
            .unwrap();
        println!("READY");
        use std::io::Write;
        std::io::stdout().flush().unwrap();
        // The pipeline's thread never yields again; the owner is never dropped.
        std::thread::sleep(Duration::from_secs(60));
        drop((stop, tree));
    });
    std::process::exit(0);
}

fn child(stop: &str, script: &str) -> Child {
    let mut c = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "stop_tree_child",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(CHILD, script)
        .env(STOP, stop)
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

/// Plant a grandchild under a child that set up `stop`, send `signal`, and expect `code` and the
/// grandchild gone.
fn exit_on(stop: &str, signal: &str, code: i32) {
    let mut planted = PlantedGrandchild::new(stop);
    let mut c = child(stop, &planted.script());
    let pid = planted.wait_up();
    let ok = Command::new("kill")
        .args([signal, &c.id().to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok, "kill {signal}");
    let status = exit_within(&mut c, Duration::from_secs(15));
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(code),
        "{signal} ended the process with {code}: {status:?}"
    );
    assert!(
        planted.gone(),
        "grandchild {pid} still runs after the command line's exit on {signal} ({stop})"
    );
}

#[test]
fn the_stop_listeners_exit_leaves_no_grandchild_running() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    exit_on("listener", "-TERM", 143);
}

#[test]
fn the_default_stop_on_ctrl_c_leaves_no_grandchild_running() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    exit_on("default", "-INT", 130);
}

#[test]
fn the_default_stop_on_sigterm_leaves_no_grandchild_running() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    exit_on("default", "-TERM", 143);
}
