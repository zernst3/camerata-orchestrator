#![allow(clippy::unwrap_used)]
//! #985: a Camerata binary a test started refuses this machine's real app data folder, as it
//! refuses the real state folders (#632). The app data folder (`CAMERATA_DATA_DIR`, else the
//! platform's per-user data folder) holds the app's stores: projects, settings, schedule
//! history. On macOS its default is the same folder as the default state folder, so a binary
//! given `CAMERATA_STATE_DIR` but not `CAMERATA_DATA_DIR` could still read and write the real one.
//!
//! The command is `camerata schedule history <project>`, which reads
//! `<data dir>/camerata/schedule-history/<project>.jsonl` and nothing else. Each test runs it on a
//! made-up home outside a made-up temp folder, as a real home is outside the real temp folder,
//! with a history file in that home's app data folder: a binary that read the real folder would
//! print its rows.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

const PROJECT: &str = "acme-shop";

/// The variable that moves the app data folder, the mark the shared spawn helper sets, and the
/// refusal exit code, spelled out here so a rename on one side alone fails
/// [`the_names_and_the_exit_code_are_the_ones_the_resolver_uses`].
const DATA: &str = "CAMERATA_DATA_DIR";
const TEST_SPAWN: &str = "CAMERATA_TEST_SPAWN";
const REFUSED_EXIT: i32 = 86;

/// The opening of the one line a binary prints when it refuses the real app data folder.
const REFUSAL: &str = "Refused: a test started this Camerata binary without CAMERATA_DATA_DIR";

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("schedule_history")
        .join(format!("{PROJECT}.jsonl"))
}

/// The platform's app data folder for a home at `home` with no `XDG_DATA_HOME`, as
/// `dirs::data_dir` resolves it.
fn platform_data_dir(home: &Path) -> PathBuf {
    if cfg!(target_os = "macos") {
        home.join("Library").join("Application Support")
    } else {
        home.join(".local").join("share")
    }
}

/// Every file and folder under `dir`, sorted, so a test can tell nothing was added.
fn listing(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(next) = todo.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                todo.push(path.clone());
            }
            out.push(path);
        }
    }
    out.sort();
    out
}

/// A home with a schedule history in its real app data folder and its temp folder beside it.
struct FakeHome {
    root: tempfile::TempDir,
    home: PathBuf,
    tmp: PathBuf,
    /// `<platform data dir>/camerata`, the folder the binary must not touch.
    real: PathBuf,
}

impl FakeHome {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let (home, tmp) = (root.path().join("home"), root.path().join("tmp"));
        fs::create_dir_all(&tmp).unwrap();
        let real = platform_data_dir(&home).join("camerata");
        let history = real.join("schedule-history");
        fs::create_dir_all(&history).unwrap();
        fs::copy(fixture(), history.join(format!("{PROJECT}.jsonl"))).unwrap();
        Self {
            root,
            home,
            tmp,
            real,
        }
    }

    /// The binary refused at once: the refusal exit code, one line that names the variable to
    /// set and the real folder, no history printed, and nothing added to the real folder.
    fn refused(&self, what: &str, output: &Output, before: &[PathBuf]) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(
            output.status.code(),
            Some(REFUSED_EXIT),
            "{what}: the binary did not refuse the real app data folder:\n{stdout}\n{stderr}"
        );
        assert!(
            stderr.contains(REFUSAL) && stderr.contains(&*self.real.to_string_lossy()),
            "{what}: the refusal names the variable and the real folder:\n{stderr}"
        );
        assert!(
            !stdout.contains("Schedule history for"),
            "{what}: the command read the real app data folder:\n{stdout}"
        );
        assert_eq!(
            listing(&self.real),
            before,
            "{what}: the real app data folder changed"
        );
    }
}

/// The red test of #985: through the shared spawn helper, with a state folder but no data
/// folder, the binary refuses the real app data folder.
#[test]
fn a_binary_started_through_the_offline_helper_without_a_data_folder_refuses() {
    let fx = FakeHome::new();
    let before = listing(&fx.real);
    // deliberately unsets the data folder
    let mut cmd = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    cmd.args(["schedule", "history", PROJECT])
        .current_dir(fx.root.path())
        .env("CAMERATA_STATE_DIR", fx.root.path().join("state"))
        .env_remove("CAMERATA_DATA_DIR")
        .env_remove("XDG_DATA_HOME")
        // No harness variable: only the helper's mark says a test started it.
        .env_remove("NEXTEST_RUN_ID")
        .env_remove("CARGO_TARGET_TMPDIR")
        .env("HOME", &fx.home)
        .env("TMPDIR", &fx.tmp);
    let output = cmd.output().unwrap();
    fx.refused("started through the offline helper", &output, &before);
}

/// The other trigger: a binary that inherits nextest's run id (or cargo's temp folder variable
/// from a runner that passes it on) refuses too, without the helper's mark.
#[test]
fn a_binary_started_by_the_test_harness_without_a_data_folder_refuses() {
    let fx = FakeHome::new();
    let before = listing(&fx.real);
    for harness_var in ["NEXTEST_RUN_ID", "CARGO_TARGET_TMPDIR"] {
        let other = if harness_var == "NEXTEST_RUN_ID" {
            "CARGO_TARGET_TMPDIR"
        } else {
            "NEXTEST_RUN_ID"
        };
        // deliberately unsets the data folder
        let output = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
            .args(["schedule", "history", PROJECT])
            .current_dir(fx.root.path())
            .env("CAMERATA_STATE_DIR", fx.root.path().join("state"))
            .env_remove("CAMERATA_DATA_DIR")
            .env_remove("XDG_DATA_HOME")
            .env_remove(TEST_SPAWN)
            .env_remove(other)
            .env(harness_var, "1")
            .env("HOME", &fx.home)
            .env("TMPDIR", &fx.tmp)
            .output()
            .unwrap();
        fx.refused(&format!("with {harness_var} set"), &output, &before);
    }
}

/// The guard never gets in the way of a test that does it right: with a data folder of its own
/// the same command runs and reads only that folder.
#[test]
fn a_binary_started_by_a_test_with_a_data_folder_runs_on_it() {
    let fx = FakeHome::new();
    let before = listing(&fx.real);
    let data = fx.root.path().join("data");
    let history = data.join("camerata").join("schedule-history");
    fs::create_dir_all(&history).unwrap();
    fs::copy(fixture(), history.join(format!("{PROJECT}.jsonl"))).unwrap();
    let output = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["schedule", "history", PROJECT])
        .current_dir(fx.root.path())
        .env("CAMERATA_STATE_DIR", fx.root.path().join("state"))
        .env("CAMERATA_DATA_DIR", &data)
        .env("NEXTEST_RUN_ID", "1")
        .env("HOME", &fx.home)
        .env("TMPDIR", &fx.tmp)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(!stderr.contains(REFUSAL), "{stderr}");
    assert!(
        stdout.starts_with("Schedule history for acme-shop, newest first:"),
        "{stdout}"
    );
    assert_eq!(
        listing(&fx.real),
        before,
        "the real app data folder changed"
    );
}

/// A home whose app data folder is inside the temp folder (a sandbox's home) is not a real
/// folder: the binary runs on it, as the state folder guard lets it.
#[test]
fn a_home_inside_the_temp_folder_is_not_refused() {
    let fx = FakeHome::new();
    // deliberately unsets the data folder
    let output = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"))
        .args(["schedule", "history", PROJECT])
        .current_dir(fx.root.path())
        .env("CAMERATA_STATE_DIR", fx.root.path().join("state"))
        .env_remove("CAMERATA_DATA_DIR")
        .env_remove("XDG_DATA_HOME")
        .env("HOME", &fx.home)
        // The home is under this temp folder.
        .env("TMPDIR", fx.root.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stdout}\n{stderr}");
    assert!(!stderr.contains(REFUSAL), "{stderr}");
}

#[test]
fn the_names_and_the_exit_code_are_the_ones_the_resolver_uses() {
    assert_eq!(DATA, camerata_api_types::data_dir::DATA_DIR_ENV);
    assert_eq!(TEST_SPAWN, camerata_api_types::state_dir::TEST_SPAWN_ENV);
    assert_eq!(
        REFUSED_EXIT,
        camerata_api_types::state_dir::TEST_SPAWN_REFUSAL_EXIT
    );
}
