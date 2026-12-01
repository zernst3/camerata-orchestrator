#![allow(clippy::unwrap_used)]
//! A test never moves, reads or writes the real per-user state folders of the machine it runs
//! on (issue 342). A spawned binary (`target/debug/camerata`, not `target/debug/deps/...`) is not
//! a cargo test binary, so the test-binary guard in `state_dir` does not see it. Two guards:
//! 1. Mechanical: every test file in the workspace that spawns a built binary sets
//!    `CAMERATA_STATE_DIR` for it (a temp folder).
//! 2. Behavioural: a binary started by the test harness (it inherits `NEXTEST_RUN_ID` or
//!    `CARGO_TARGET_TMPDIR`) with no override never runs the move when either default folder is
//!    outside the temp folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const STATE: &str = "CAMERATA_STATE_DIR";

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every `tests/*.rs` under `crates/`.
fn workspace_test_sources() -> Vec<PathBuf> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut files = Vec::new();
    for entry in fs::read_dir(&crates).unwrap() {
        let tests = entry.unwrap().path().join("tests");
        if tests.is_dir() {
            rust_files(&tests, &mut files);
        }
    }
    files.sort();
    files
}

#[test]
fn every_test_that_spawns_a_built_binary_sets_a_state_folder() {
    let mut spawning = 0;
    let mut offenders = Vec::new();
    for path in workspace_test_sources() {
        let text = fs::read_to_string(&path).unwrap();
        if !text.contains("env!(\"CARGO_BIN_EXE_") {
            continue;
        }
        spawning += 1;
        // By its literal name or by the constant that holds it.
        if !(text.contains(STATE) || text.contains("STATE_DIR_ENV")) {
            offenders.push(path.display().to_string());
        }
    }
    assert!(
        spawning >= 3,
        "the scan saw {spawning} spawning test file(s)"
    );
    assert!(
        offenders.is_empty(),
        "these tests spawn a built binary without `{STATE}`, so it would resolve (and move) the \
         real state folders of the machine running the tests:\n{}",
        offenders.join("\n")
    );
}

/// The old and new default folders for a home at `home`, as the resolver computes them.
fn defaults(home: &Path) -> (PathBuf, PathBuf) {
    let old = camerata_api_types::state_dir::cache_dir_for(
        camerata_api_types::state_dir::Platform::current(),
        None,
        Some(home.as_os_str()),
        None,
    );
    let new = camerata_api_types::state_dir::default_dir_for(
        camerata_api_types::state_dir::Platform::current(),
        None,
        Some(home.as_os_str()),
        None,
    );
    (old, new)
}

#[test]
fn a_binary_started_by_the_test_harness_never_moves_a_home_folder_outside_temp() {
    let root = tempfile::tempdir().unwrap();
    // The child's temp folder is a sibling of its home, so the home is "outside temp" for it,
    // as a real home is for a real test run.
    let (home, tmp) = (root.path().join("home"), root.path().join("tmp"));
    fs::create_dir_all(&tmp).unwrap();
    let (old, new) = defaults(&home);
    let run = old.join("runs/r-1/run.json");
    fs::create_dir_all(run.parent().unwrap()).unwrap();
    fs::write(&run, r#"{"run_id":"r-1"}"#).unwrap();
    for harness_var in ["NEXTEST_RUN_ID", "CARGO_TARGET_TMPDIR"] {
        let other = if harness_var == "NEXTEST_RUN_ID" {
            "CARGO_TARGET_TMPDIR"
        } else {
            "NEXTEST_RUN_ID"
        };
        // `diagnose bundle` resolves the runs folder first, then refuses the unknown run.
        let output = Command::new(env!("CARGO_BIN_EXE_camerata"))
            .current_dir(root.path())
            .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
            .arg(root.path().join("out"))
            .env("CAMERATA_NO_KEYCHAIN", "1")
            .env_remove(STATE)
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME")
            .env_remove(other)
            .env("HOME", &home)
            .env("TMPDIR", &tmp)
            .env(harness_var, "1")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            run.is_file(),
            "with {harness_var} set the run left the old folder:\n{stderr}"
        );
        assert!(
            !new.join("runs").exists(),
            "with {harness_var} set a run arrived in the new folder:\n{stderr}"
        );
        assert!(
            !stderr.contains("Moved saved runs"),
            "with {harness_var} set: {stderr}"
        );
    }
}
