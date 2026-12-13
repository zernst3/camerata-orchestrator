#![allow(clippy::unwrap_used)]
//! #1134: a Camerata binary a test started never uses a real state folder, even when
//! `CAMERATA_STATE_DIR` names it. The default location is refused or redirected for a test (#632);
//! the override skipped that, so a test could still write a run into the real folder by pointing
//! the override at it.
//!
//! No real folder of this machine is read or written. The "real" folder is a stand-in: a made-up
//! home in a temporary directory, with the child's temp dir (`TMPDIR`) in a sibling folder, so the
//! home is outside the temp dir for the child as a real home is for a real test run.

use std::fs;
use std::path::PathBuf;

use camerata_api_types::state_dir::{default_dir_for, Platform, TEST_SPAWN_REFUSAL_EXIT};

struct Fixture {
    root: tempfile::TempDir,
    home: PathBuf,
    tmp: PathBuf,
    /// What the child resolves for its real app data folder.
    real: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (home, tmp) = (root.path().join("home"), root.path().join("tmp"));
        fs::create_dir_all(&tmp).unwrap();
        let real = default_dir_for(Platform::current(), None, Some(home.as_os_str()), None);
        Self {
            root,
            home,
            tmp,
            real,
        }
    }

    /// `camerata diagnose bundle` for a run that does not exist, started the way a test starts a
    /// binary, with the state folder override at `state_base`.
    fn run_with_state_base(&self, state_base: &std::path::Path) -> std::process::Output {
        camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
            .current_dir(self.root.path())
            .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
            .arg(self.root.path().join("out"))
            .env("CAMERATA_STATE_DIR", state_base)
            .env("CAMERATA_DATA_DIR", self.root.path().join("data"))
            .env("HOME", &self.home)
            .env("TMPDIR", &self.tmp)
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME")
            .output()
            .unwrap()
    }
}

#[test]
fn a_binary_a_test_started_refuses_a_state_override_inside_a_real_folder() {
    let fx = Fixture::new();
    let output = fx.run_with_state_base(fx.real.parent().unwrap());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(TEST_SPAWN_REFUSAL_EXIT),
        "the binary used a state folder inside the real one:\n{stderr}"
    );
    assert!(
        stderr.contains("Refused: CAMERATA_STATE_DIR puts the state folder at")
            && stderr.contains(&*fx.real.to_string_lossy()),
        "the refusal names the variable and the real folder:\n{stderr}"
    );
    assert!(
        !stderr.contains("no-such-run"),
        "the command ran past the refusal:\n{stderr}"
    );
    assert!(
        !fx.real.exists(),
        "the real folder was created: {}",
        fx.real.display()
    );
}

/// The guard never gets in the way of a test that does it right.
#[test]
fn a_binary_a_test_started_runs_on_a_state_override_in_the_temp_dir() {
    let fx = Fixture::new();
    let state = fx.tmp.join("state");
    let output = fx.run_with_state_base(&state);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_ne!(
        output.status.code(),
        Some(TEST_SPAWN_REFUSAL_EXIT),
        "{stderr}"
    );
    assert!(
        stderr.contains("no-such-run") && !stderr.contains("Refused:"),
        "the command ran on its own state folder and refused only the unknown run:\n{stderr}"
    );
    assert!(!fx.real.exists(), "{}", fx.real.display());
}
