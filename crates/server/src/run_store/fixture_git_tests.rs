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
//! - on the git of the machine (CI's is much newer than a laptop's: since git 2.47 a commit's
//!   automatic maintenance runs detached), no `maintenance` process starts with `--detach` and no
//!   file under `.git` appears or vanishes after the fixture returns (round 2);
//! - a copy that fails says which path, and from which folder to which.
//!
//! Each test makes its repository with the system git; where none is installed it says so and
//! returns (it is never marked ignored).

use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;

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

/// Every path under `dir`, relative to it (folders and files).
fn names_under(dir: &Path) -> BTreeSet<String> {
    fn walk(dir: &Path, root: &Path, into: &mut BTreeSet<String>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            into.insert(path.strip_prefix(root).unwrap().display().to_string());
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                walk(&path, root, into);
            }
        }
    }
    let mut names = BTreeSet::new();
    walk(dir, dir, &mut names);
    names
}

/// Round 2 for #1208, on the git of the machine (the failing CI runs used a git newer than 2.47,
/// where a commit's automatic maintenance runs detached: it takes `.git/objects/maintenance.lock`
/// and removes it a moment after the commit returned, while the test copies the folder).
///
/// Two observations, both made after the fixture returned:
/// - git's trace names every process the fixture's git started, at any depth: none is a
///   `maintenance` run with `--detach`;
/// - the names under `.git` seen over the next 400 ms are the names seen at once: nothing appears
///   or vanishes.
#[test]
#[serial_test::serial(process_env)]
fn the_fixture_starts_no_detached_maintenance_and_nothing_changes_under_dot_git() {
    let test = "the_fixture_starts_no_detached_maintenance_and_nothing_changes_under_dot_git";
    if skipped_without_git(test) {
        return;
    }
    let (_home, _guards) = crate::test_git::isolated_git_config();
    let tmp = tempfile::TempDir::new().unwrap();
    let trace = tmp.path().join("trace2.json");
    let _trace = camerata_test_env::EnvGuard::set("GIT_TRACE2_EVENT", &trace);
    let dir = tmp.path().join("acme-api");
    git_fixture(&dir);
    add_submodule(&tmp.path().join("acme-lib"), &dir);

    let version = std::process::Command::new("git")
        .arg("--version")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_default();

    // The names under `.git` at once, then over the next 400 ms.
    let first = names_under(&dir.join(".git"));
    let mut seen = first.clone();
    for _ in 0..80 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        seen.extend(names_under(&dir.join(".git")));
    }
    let last = names_under(&dir.join(".git"));
    let changed: Vec<&String> = seen
        .symmetric_difference(&first)
        .chain(last.symmetric_difference(&first))
        .collect();

    let trace = std::fs::read_to_string(&trace).unwrap_or_default();
    let detached: Vec<String> = trace
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|event| matches!(event["event"].as_str(), Some("start" | "child_start")))
        .filter_map(|event| {
            let argv: Vec<&str> = event["argv"]
                .as_array()?
                .iter()
                .filter_map(|a| a.as_str())
                .collect();
            (argv.contains(&"maintenance") && argv.contains(&"--detach")).then(|| argv.join(" "))
        })
        .collect();

    assert!(
        detached.is_empty(),
        "{version}: the fixture's git started a detached maintenance run:\n{}",
        detached.join("\n")
    );
    assert!(
        changed.is_empty(),
        "{version}: files under .git appeared or vanished after the fixture returned: {changed:?}"
    );
}
