#![allow(clippy::unwrap_used)]
//! #1134: a Camerata binary a test started never uses a real state folder or a real app data
//! folder, even when `CAMERATA_STATE_DIR` or `CAMERATA_DATA_DIR` names it. The default location is
//! refused or redirected for a test (#632); the overrides skipped that, so a test could still use
//! a real folder by pointing an override at it. The overrides are compared as places: `..`, a
//! relative path and a link reach the same folder.
//!
//! No real folder of this machine is read or written. The "real" folder is a stand-in: a made-up
//! home in a temporary directory, with the child's temp dir (`TMPDIR`) in a sibling folder, so the
//! home is outside the temp dir for the child as a real home is for a real test run.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use camerata_api_types::state_dir::{default_dir_for, Platform, TEST_SPAWN_REFUSAL_EXIT};

struct Fixture {
    root: tempfile::TempDir,
    home: PathBuf,
    tmp: PathBuf,
    /// What the child resolves for its real app data folder and its real state folder (one folder
    /// on a default install).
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

    /// The folder the real folders sit in (`<home>/.local/share` on Linux). It exists, as the
    /// folder above a real folder does.
    fn real_base(&self) -> PathBuf {
        let base = self.real.parent().unwrap().to_path_buf();
        fs::create_dir_all(&base).unwrap();
        base
    }

    /// `camerata diagnose bundle` for a run that does not exist (it reads the state folder), started
    /// the way a test starts a binary (through the shared helper, so it is marked), with the state
    /// folder override at `state_base` and the data folder override at `data_base`.
    fn started_by_a_test(&self, state_base: &Path, data_base: &Path) -> Command {
        let mut cmd = self.started_with(state_base, data_base);
        cmd.args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
            .arg(self.root.path().join("out"));
        cmd
    }

    /// The same start with no arguments yet.
    fn started_with(&self, state_base: &Path, data_base: &Path) -> Command {
        let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
        cmd.current_dir(self.root.path())
            .env("CAMERATA_STATE_DIR", state_base)
            .env("CAMERATA_DATA_DIR", data_base)
            // `schedule` serves a part that is off by default, and it is one of the probes here.
            .env("CAMERATA_FEATURE_SCHEDULED_INSPECTIONS", "true")
            .env("HOME", &self.home)
            .env("TMPDIR", &self.tmp)
            .env_remove("XDG_DATA_HOME")
            .env_remove("XDG_CACHE_HOME");
        cmd
    }

    fn data_in_the_temp_dir(&self) -> PathBuf {
        self.root.path().join("data")
    }

    /// The binary refused at once, with its exit code and a sentence that names the variable and
    /// the real folder, and nothing ran past the refusal (the command's own answer, `answer`,
    /// is not in its output).
    fn refused(&self, what: &str, var: &str, output: &Output) {
        self.refused_before(what, var, "no-such-run", output);
    }

    fn refused_before(&self, what: &str, var: &str, answer: &str, output: &Output) {
        let stderr = String::from_utf8_lossy(output.stderr.as_slice());
        assert_eq!(
            output.status.code(),
            Some(TEST_SPAWN_REFUSAL_EXIT),
            "{what}: the binary used a real folder:\n{stderr}"
        );
        assert!(
            stderr.contains(&format!("Refused: {var} puts the"))
                && stderr.contains(&*self.real.to_string_lossy()),
            "{what}: the refusal names the variable and the real folder:\n{stderr}"
        );
        assert!(
            !stderr.contains(answer) && !String::from_utf8_lossy(&output.stdout).contains(answer),
            "{what}: the command ran past the refusal:\n{stderr}"
        );
        assert!(
            !self.real.exists(),
            "{what}: the real folder was created: {}",
            self.real.display()
        );
    }
}

#[test]
fn a_binary_a_test_started_refuses_a_state_override_inside_a_real_folder() {
    let fx = Fixture::new();
    let output = fx
        .started_by_a_test(&fx.real_base(), &fx.data_in_the_temp_dir())
        .output()
        .unwrap();
    fx.refused("a state override", "CAMERATA_STATE_DIR", &output);
}

/// The same folder spelled with `..` is refused.
#[test]
fn a_binary_a_test_started_refuses_a_state_override_that_reaches_a_real_folder_by_dot_dot() {
    let fx = Fixture::new();
    let through = fx
        .tmp
        .join("..")
        .join("home")
        .join(fx.real_base().strip_prefix(&fx.home).unwrap());
    let output = fx
        .started_by_a_test(&through, &fx.data_in_the_temp_dir())
        .output()
        .unwrap();
    fx.refused("a state override through ..", "CAMERATA_STATE_DIR", &output);
}

/// A relative override is the folder under the working folder: `.` run from the folder above the
/// real folder is the real folder's parent.
#[test]
fn a_binary_a_test_started_refuses_a_relative_state_override_that_is_a_real_folder() {
    let fx = Fixture::new();
    let output = fx
        .started_by_a_test(Path::new("."), &fx.data_in_the_temp_dir())
        .current_dir(fx.real_base())
        .output()
        .unwrap();
    fx.refused("a relative override", "CAMERATA_STATE_DIR", &output);
}

/// The same folder through a link is refused.
#[cfg(unix)]
#[test]
fn a_binary_a_test_started_refuses_a_state_override_that_reaches_a_real_folder_through_a_link() {
    let fx = Fixture::new();
    let link = fx.root.path().join("link");
    std::os::unix::fs::symlink(fx.real_base(), &link).unwrap();
    let output = fx
        .started_by_a_test(&link, &fx.data_in_the_temp_dir())
        .output()
        .unwrap();
    fx.refused(
        "a state override through a link",
        "CAMERATA_STATE_DIR",
        &output,
    );
}

/// The app data folder's override is guarded the same way (`schedule history` reads that folder).
#[test]
fn a_binary_a_test_started_refuses_a_data_override_inside_a_real_folder() {
    let fx = Fixture::new();
    let output = fx
        .started_with(&fx.tmp.join("state"), &fx.real_base())
        .args(["schedule", "history", "acme-shop"])
        .output()
        .unwrap();
    fx.refused_before("a data override", "CAMERATA_DATA_DIR", "acme-shop", &output);
}

/// The guard never gets in the way of a test that does it right.
#[test]
fn a_binary_a_test_started_runs_on_overrides_in_the_temp_dir() {
    let fx = Fixture::new();
    let output = fx
        .started_by_a_test(&fx.tmp.join("state"), &fx.data_in_the_temp_dir())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(output.stderr.as_slice());
    assert_ne!(
        output.status.code(),
        Some(TEST_SPAWN_REFUSAL_EXIT),
        "{stderr}"
    );
    assert!(
        stderr.contains("no-such-run") && !stderr.contains("Refused:"),
        "the command ran on its own folders and refused only the unknown run:\n{stderr}"
    );
    assert!(!fx.real.exists(), "{}", fx.real.display());
}

/// An operator's own override is never refused (#1134 review): with none of the marks a test
/// leaves on a binary it starts, an override INSIDE the real folder runs. This is the case a
/// binary that is not a test is in, so a guard that did not ask whether the process is a test
/// would exit 86 here and every operator who sets the variable would be locked out.
#[test]
fn a_binary_no_test_started_runs_on_an_override_inside_a_real_folder() {
    let fx = Fixture::new();
    let output = no_marks(&fx)
        .args(["diagnose", "bundle", "--run", "no-such-run", "--out"])
        .arg(fx.root.path().join("out"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(output.stderr.as_slice());
    assert_ne!(
        output.status.code(),
        Some(TEST_SPAWN_REFUSAL_EXIT),
        "an operator's override was refused:\n{stderr}"
    );
    assert!(
        stderr.contains("no-such-run") && !stderr.contains("Refused:"),
        "the command ran on the override and refused only the unknown run:\n{stderr}"
    );
    // The app data folder's override too: `schedule history` reads that folder.
    let output = no_marks(&fx)
        .args(["schedule", "history", "acme-shop"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("acme-shop"), "{stdout}");
}

/// A binary with none of the marks of a test, on overrides inside the real folders. It starts
/// through the shared helper (offline, no keychain: #587), then the helper's mark is taken off.
fn no_marks(fx: &Fixture) -> Command {
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.current_dir(fx.root.path())
        .env("CAMERATA_STATE_DIR", fx.real_base())
        .env("CAMERATA_DATA_DIR", fx.real_base())
        .env("CAMERATA_FEATURE_SCHEDULED_INSPECTIONS", "true")
        .env("HOME", &fx.home)
        .env("TMPDIR", &fx.tmp)
        .env_remove("XDG_DATA_HOME")
        .env_remove("XDG_CACHE_HOME")
        // The three marks of a test: nextest's run id, cargo's temp folder and the helper's mark.
        .env_remove("NEXTEST_RUN_ID")
        .env_remove("CARGO_TARGET_TMPDIR")
        .env_remove("CAMERATA_TEST_SPAWN");
    cmd
}
