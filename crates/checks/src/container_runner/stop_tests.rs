//! The drop guards of `stop.rs` against the real process seam: a removal started in `Drop` is a
//! real child process, and it outlives the process that started it.

#[cfg(unix)]
use super::super::command::cli_env;
#[cfg(unix)]
use super::super::process::{LiveTail, SystemContainerCli};
#[cfg(unix)]
use super::*;
#[cfg(unix)]
use std::path::Path;
#[cfg(unix)]
use std::time::Duration;

/// Where the helper process learns what to do. Set only by the test that starts it.
#[cfg(unix)]
const HELPER_DIR: &str = "CAMERATA_STOP_TEST_HELPER_DIR";
#[cfg(unix)]
const HELPER_TOOL: &str = "CAMERATA_STOP_TEST_HELPER_TOOL";

/// A stand-in for the container command: `rm -f NAME` takes two seconds, then leaves a marker
/// with its own arguments.
#[cfg(unix)]
fn slow_engine(dir: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let tool = dir.join("slow-engine");
    std::fs::write(
        &tool,
        format!(
            "#!/bin/sh\nsleep 2\necho \"$@\" > {}\n",
            dir.join("removed").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    tool.to_string_lossy().into_owned()
}

/// The part of this test binary's own process that a drop must survive: it arms a guard over the
/// real seam, drops it, and exits AT ONCE (no thread, task or runtime gets a moment to run). Run
/// by the test below, as a separate process; on its own (no variable set) it does nothing.
#[cfg(unix)]
#[test]
fn a_process_that_drops_an_armed_guard_and_exits() {
    let (Ok(dir), Ok(tool)) = (std::env::var(HELPER_DIR), std::env::var(HELPER_TOOL)) else {
        return;
    };
    let _ = dir;
    let inv = CliInvocation {
        program: tool,
        args: vec![],
        env: cli_env(std::env::vars_os()),
        output_cap: 100,
        live: LiveTail::new(100),
    };
    let guard = RemoveOnDrop::new(
        Arc::new(SystemContainerCli),
        inv,
        "camerata-check-helper".to_string(),
        Removals::default(),
    );
    drop(guard);
    // No wait, no sleep: a thread started by the drop would die right here.
    std::process::exit(0);
}

#[cfg(unix)]
#[test]
fn a_removal_started_in_drop_outlives_a_process_that_exits_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let tool = slow_engine(dir.path());
    let test_name = format!(
        "{}::a_process_that_drops_an_armed_guard_and_exits",
        module_path!().split_once("::").unwrap().1
    );
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([test_name.as_str(), "--exact", "--nocapture"])
        .env(HELPER_DIR, dir.path())
        .env(HELPER_TOOL, &tool)
        .status()
        .unwrap();
    assert!(status.success(), "the helper process must exit 0: {status}");
    let marker = dir.path().join("removed");
    // The process that armed the guard is gone, and the removal it started has not ended yet
    // (it takes two seconds): the child is running on its own.
    assert!(
        !marker.exists(),
        "the removal must still be running when its parent has exited"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while !marker.exists() {
        assert!(
            std::time::Instant::now() < deadline,
            "the removal started in Drop must finish after its parent exited"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // The marker is written as the script's last step; give the write a moment to land.
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        std::fs::read_to_string(&marker).unwrap().trim(),
        "rm -f camerata-check-helper"
    );
}

#[cfg(unix)]
#[test]
fn a_disarmed_guard_starts_no_removal() {
    let dir = tempfile::tempdir().unwrap();
    let tool = slow_engine(dir.path());
    let removals = Removals::default();
    let inv = CliInvocation {
        program: tool,
        args: vec![],
        env: cli_env(std::env::vars_os()),
        output_cap: 100,
        live: LiveTail::new(100),
    };
    let mut guard = RemoveOnDrop::new(
        Arc::new(SystemContainerCli),
        inv,
        "camerata-check-none".to_string(),
        removals.clone(),
    );
    guard.disarm();
    drop(guard);
    assert!(removals.take().is_empty());
}

#[cfg(unix)]
#[test]
fn a_removal_that_cannot_start_reports_why_and_never_panics() {
    let inv = CliInvocation {
        program: "/no/such/container/tool".to_string(),
        args: vec![],
        env: Vec::new(),
        output_cap: 100,
        live: LiveTail::new(100),
    };
    let pending = SystemContainerCli.start_remove(&inv, "c1");
    let why = pending.wait().unwrap_err();
    assert!(why.contains("could not be started"), "{why}");
}
