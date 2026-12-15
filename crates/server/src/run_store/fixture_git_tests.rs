//! The git fixture the run store tests build (#1208). `a_repository_link_moved_to_another_folder_is_refused`
//! failed at random in CI with `NotFound` at the `fs::copy` of its folder copy: the copy walks a
//! folder that holds a `.git`, and a file under `.git` that git itself makes and removes (a lock,
//! a temporary object, the file of a background `gc` or maintenance run) can vanish between the
//! `read_dir` and the `copy`. The cure is a fixture whose git never starts background work, and a
//! copy whose failure names the path it failed on:
//!
//! - every top-level `git` call the fixture makes carries `gc.auto=0`, `maintenance.auto=false`
//!   and `core.fsmonitor=false` (git's own trace says what each call was started with);
//! - no process of the fixture is left running when the fixture returns (Linux);
//! - a copy that fails says which path, and from which folder to which.
//!
//! Each test makes its repository with the system git; where none is installed it says so and
//! returns (it is never marked ignored).

use std::panic::{catch_unwind, AssertUnwindSafe};

use super::tree_moves_tests::copy_folder;
use super::tree_state_tests::{add_submodule, git_fixture, skipped_without_git};

/// The settings every git call of the fixture must start with.
const SETTINGS: [&str; 3] = [
    "gc.auto=0",
    "maintenance.auto=false",
    "core.fsmonitor=false",
];

/// The argument lists of the `git` processes the fixture itself started, from git's own trace.
/// A process git started in turn has a session id with a `/` in it and is left out (it inherits
/// the settings of its parent through the environment).
fn top_level_starts(trace: &str) -> Vec<Vec<String>> {
    trace
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|event| event["event"] == "start")
        .filter(|event| !event["sid"].as_str().unwrap_or_default().contains('/'))
        .map(|event| {
            event["argv"]
                .as_array()
                .map(|argv| {
                    argv.iter()
                        .filter_map(|a| a.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect()
}

/// Red first for #1208: the fixture's git calls carried none of the settings, so a commit could
/// start an auto `gc` or a maintenance run that outlived the call and rewrote `.git` while the
/// test copied it.
#[test]
#[serial_test::serial(process_env)]
fn every_git_call_of_the_fixture_turns_background_work_off() {
    if skipped_without_git("every_git_call_of_the_fixture_turns_background_work_off") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let trace = tmp.path().join("trace2.json");
    let _trace = camerata_test_env::EnvGuard::set("GIT_TRACE2_EVENT", &trace);
    git_fixture(&tmp.path().join("acme-api"));
    add_submodule(&tmp.path().join("acme-lib"), &tmp.path().join("acme-api"));

    let starts = top_level_starts(&std::fs::read_to_string(&trace).unwrap_or_default());
    assert!(
        starts.len() >= 8,
        "the trace names the fixture's git calls: {starts:?}"
    );
    let bare: Vec<String> = starts
        .iter()
        .filter(|argv| !SETTINGS.iter().all(|s| argv.iter().any(|a| a == s)))
        .map(|argv| argv.join(" "))
        .collect();
    assert!(
        bare.is_empty(),
        "git calls of the fixture started without {SETTINGS:?}:\n{}",
        bare.join("\n")
    );
}

/// No process is left running in the fixture's folders when the fixture returns: a git that
/// detached (an auto `gc`) would still be writing under `.git`.
#[cfg(target_os = "linux")]
#[test]
#[serial_test::serial(process_env)]
fn no_git_process_is_left_running_when_the_fixture_returns() {
    if skipped_without_git("no_git_process_is_left_running_when_the_fixture_returns") {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    git_fixture(&root.join("acme-api"));
    add_submodule(&root.join("acme-lib"), &root.join("acme-api"));

    let mut left = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let Ok(cwd) = std::fs::read_link(entry.path().join("cwd")) else {
            continue;
        };
        if cwd.starts_with(&root) {
            let command = std::fs::read(entry.path().join("cmdline")).unwrap_or_default();
            left.push(String::from_utf8_lossy(&command).replace('\0', " "));
        }
    }
    assert!(left.is_empty(), "processes left in the fixture: {left:?}");
}

/// Red first for #1208: the copy's failure said `Os { code: 2, kind: NotFound }` and nothing
/// else, so the file that vanished could not be named. A copy that fails now says which path.
#[cfg(unix)]
#[test]
fn a_copy_that_fails_names_the_path_it_failed_on() {
    let tmp = tempfile::TempDir::new().unwrap();
    let missing = tmp.path().join("acme-api-gone");
    let to = tmp.path().join("acme-api-copy");
    let panic = catch_unwind(AssertUnwindSafe(|| copy_folder(&missing, &to)))
        .expect_err("a folder that is not there cannot be copied");
    let message = panic
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default();
    assert!(
        message.contains(&missing.display().to_string()),
        "the failure names the path it failed on: {message}"
    );
}
