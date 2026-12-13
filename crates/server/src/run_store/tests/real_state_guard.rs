//! #1134: a test that would write a run into the real state folder fails, however the folder was
//! reached. The default location is redirected for a test (#632); this is the last line for the
//! one route that skips it, the `CAMERATA_STATE_DIR` override pointing INTO a real folder.
//!
//! No real folder of this machine is read or written. The "real folder" is a stand-in: a made-up
//! home inside a temporary directory, with this process's temp dir (`TMPDIR`) pointed at a sibling
//! folder, so the made-up home counts as outside the temp dir exactly as a real home does. Nothing
//! is created in it unless the guard under test fails to stop the write, and then only inside the
//! test's own temporary directory.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;

use camerata_api_types::state_dir::{default_dir_for, Platform};
use camerata_test_env::EnvGuard;

use super::*;

/// A made-up home that stands in for the machine's real one, and the folders around it.
struct StandIn {
    _root: tempfile::TempDir,
    /// What the resolver takes for the real app data folder (`<home>/.../camerata`).
    real: PathBuf,
    /// A folder inside the made-up temp dir, where a correct test keeps its state.
    elsewhere: PathBuf,
    _env: Vec<EnvGuard>,
}

/// With `CAMERATA_STATE_DIR` set to the stand-in real folder (`inside`) or to a folder in the
/// made-up temp dir (`!inside`).
fn stand_in(inside: bool) -> StandIn {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("real-home");
    let temp = root.path().join("test-temp");
    std::fs::create_dir_all(&temp).unwrap();
    let real = default_dir_for(Platform::current(), None, Some(home.as_os_str()), None);
    let elsewhere = temp.join("state");
    let base = if inside {
        real.parent().unwrap().to_path_buf()
    } else {
        elsewhere.clone()
    };
    let env = vec![
        EnvGuard::set("HOME", &home),
        EnvGuard::remove("XDG_DATA_HOME"),
        EnvGuard::remove("XDG_CACHE_HOME"),
        EnvGuard::set("TMPDIR", &temp),
        EnvGuard::set(crate::scan_cache::state_dir::STATE_DIR_ENV, &base),
    ];
    StandIn {
        _root: root,
        real,
        elsewhere: elsewhere.join("camerata"),
        _env: env,
    }
}

/// What a panic carried, as text.
fn panic_text(caught: Box<dyn std::any::Any + Send>) -> String {
    caught
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| caught.downcast_ref::<&str>().map(ToString::to_string))
        .unwrap_or_default()
}

fn create_a_run(repo: &tempfile::TempDir) -> Result<Arc<RunStore>, RunStoreError> {
    RunStore::create(NewRun {
        pin: crate::run_store::engine_pin::EnginePin::for_run(None, &Default::default()),
        rules: None,
        project_key: "proj-1".to_string(),
        repos: vec![("acme/api".to_string(), repo.path().to_path_buf())],
        models: models(),
        ai_scan_key: key(),
        args: serde_json::json!({"client": "x"}),
        estimate_usd: Some(10.0),
        include_alternatives: true,
        origin: RunOrigin::Cli,
        restarted_from: None,
        project_id: None,
    })
}

/// The run store never resolves a folder inside the real one for a test: it fails the test at the
/// first question about where runs live.
#[test]
#[serial_test::serial(process_env)]
fn the_runs_folder_inside_a_real_state_folder_fails_the_test() {
    let fx = stand_in(true);
    let caught = std::panic::catch_unwind(runs_dir)
        .expect_err("a test asked for a runs folder inside the real state folder and got one");
    let text = panic_text(caught);
    assert!(text.contains("Refused"), "{text}");
    assert!(
        text.contains(&*fx.real.to_string_lossy()),
        "the refusal names the real folder: {text}"
    );
}

/// A test that tries to START a run in the real folder fails before the run's folder exists.
#[test]
#[serial_test::serial(process_env)]
fn a_test_cannot_start_a_run_in_a_real_state_folder() {
    let fx = stand_in(true);
    let repo = tempfile::tempdir().unwrap();
    let caught = std::panic::catch_unwind(AssertUnwindSafe(|| create_a_run(&repo)));
    assert!(
        caught.is_err(),
        "the run was created in the stand-in real folder {}",
        fx.real.display()
    );
    assert!(
        !fx.real.exists(),
        "nothing was created in the real folder before the refusal: {}",
        fx.real.display()
    );
}

/// The disposable files and source deletion's search follow the same rule.
#[test]
#[serial_test::serial(process_env)]
fn the_cache_and_search_folders_inside_a_real_state_folder_fail_the_test() {
    let _fx = stand_in(true);
    let cache = std::panic::catch_unwind(camerata_api_types::state_dir::cache_dir);
    assert!(cache.is_err(), "cache_dir() resolved the real folder");
    let search = std::panic::catch_unwind(camerata_api_types::state_dir::search_dirs);
    assert!(search.is_err(), "search_dirs() resolved the real folder");
}

/// The guard never gets in the way of a test that does it right: a state folder in the temp dir
/// takes a run.
#[test]
#[serial_test::serial(process_env)]
fn a_test_with_a_state_folder_in_the_temp_dir_starts_a_run() {
    let fx = stand_in(false);
    let repo = tempfile::tempdir().unwrap();
    let store = create_a_run(&repo).expect("a run in a temp state folder");
    assert!(
        fx.elsewhere.join("runs").join(store.run_id()).is_dir(),
        "the run is in the test's own state folder"
    );
    assert!(!fx.real.exists(), "{}", fx.real.display());
}
