//! #1134: a test that would write a run into the real state folder fails, however the folder was
//! reached. The default location is redirected for a test (#632); this is the last line for the
//! one route that skips it, the `CAMERATA_STATE_DIR` override pointing INTO a real folder. The
//! app data folder's override, `CAMERATA_DATA_DIR`, follows the same rule, and so does an override
//! that reaches the folder through `..` or a link.
//!
//! No real folder of this machine is read or written. The "real folder" is a stand-in: a made-up
//! home inside a temporary directory, with the process's temp dir (`TMPDIR`) pointed at a sibling
//! folder, so the made-up home counts as outside the temp dir exactly as a real home does. Nothing
//! is created in it unless the guard under test fails to stop the write, and then only inside the
//! test's own temporary directory.
//!
//! Every test here runs in a process of its own ([`own_process`]): the other tests of this program
//! make their temporary folders under `TMPDIR` too, and lost them when it moved to the stand-in,
//! which is deleted when its test ends.

use std::panic::AssertUnwindSafe;
use std::path::PathBuf;

use camerata_api_types::data_dir::{camerata_dir, data_dir, DATA_DIR_ENV};
use camerata_api_types::state_dir::{default_dir_for, Platform};
use camerata_test_env::{own_process, EnvGuard};

use super::*;

/// A made-up home that stands in for the machine's real one, and the folders around it.
struct StandIn {
    root: tempfile::TempDir,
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
        root,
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
    if own_process(the_runs_folder_inside_a_real_state_folder_fails_the_test) {
        return;
    }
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
    if own_process(a_test_cannot_start_a_run_in_a_real_state_folder) {
        return;
    }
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
    if own_process(the_cache_and_search_folders_inside_a_real_state_folder_fail_the_test) {
        return;
    }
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
    if own_process(a_test_with_a_state_folder_in_the_temp_dir_starts_a_run) {
        return;
    }
    let fx = stand_in(false);
    let repo = tempfile::tempdir().unwrap();
    let store = create_a_run(&repo).expect("a run in a temp state folder");
    assert!(
        fx.elsewhere.join("runs").join(store.run_id()).is_dir(),
        "the run is in the test's own state folder"
    );
    assert!(!fx.real.exists(), "{}", fx.real.display());
}

/// A made-up home like [`stand_in`], with the app data folder's override set to `data_base` (a
/// closure of the stand-in's own folders) and the state folder's override in the made-up temp dir.
fn data_stand_in(data_base: impl FnOnce(&std::path::Path, &std::path::Path) -> PathBuf) -> StandIn {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("real-home");
    let temp = root.path().join("test-temp");
    std::fs::create_dir_all(&temp).unwrap();
    let real = default_dir_for(Platform::current(), None, Some(home.as_os_str()), None);
    let data = data_base(root.path(), real.parent().unwrap());
    let env = vec![
        EnvGuard::set("HOME", &home),
        EnvGuard::remove("XDG_DATA_HOME"),
        EnvGuard::remove("XDG_CACHE_HOME"),
        EnvGuard::set("TMPDIR", &temp),
        EnvGuard::set(crate::scan_cache::state_dir::STATE_DIR_ENV, &temp),
        EnvGuard::set(DATA_DIR_ENV, &data),
    ];
    StandIn {
        elsewhere: data.join("camerata"),
        root,
        real,
        _env: env,
    }
}

/// `CAMERATA_DATA_DIR` pointing into the real app data folder fails the test at the first question
/// about where the stores live.
#[test]
#[serial_test::serial(process_env)]
fn the_app_data_folder_override_inside_the_real_folder_fails_the_test() {
    if own_process(the_app_data_folder_override_inside_the_real_folder_fails_the_test) {
        return;
    }
    let fx = data_stand_in(|_, real_base| real_base.to_path_buf());
    for (what, ask) in [
        ("camerata_dir()", (|| drop(camerata_dir())) as fn()),
        ("data_dir()", (|| drop(data_dir())) as fn()),
    ] {
        let caught = std::panic::catch_unwind(ask)
            .expect_err(&format!("{what} resolved the real app data folder"));
        let text = panic_text(caught);
        assert!(
            text.contains("Refused") && text.contains(DATA_DIR_ENV),
            "{what}: {text}"
        );
        assert!(text.contains(&*fx.real.to_string_lossy()), "{what}: {text}");
    }
    assert!(!fx.real.exists(), "{}", fx.real.display());
}

/// A data folder override in the temp dir is the right way to do it and is not in the way.
#[test]
#[serial_test::serial(process_env)]
fn the_app_data_folder_override_in_the_temp_dir_is_used() {
    if own_process(the_app_data_folder_override_in_the_temp_dir_is_used) {
        return;
    }
    let fx = data_stand_in(|root, _| root.join("test-temp/data"));
    assert_eq!(camerata_dir(), Some(fx.elsewhere.clone()));
    assert!(!fx.real.exists());
}

/// `<temp>/../<real base>` for a stand-in: out of the made-up temp dir and into the made-up home.
fn through_dot_dot(root: &std::path::Path, real_base: &std::path::Path) -> PathBuf {
    root.join("test-temp/..")
        .join(real_base.strip_prefix(root).unwrap())
}

/// A link to the made-up real folder's parent, made in the stand-in's own temp folder.
#[cfg(unix)]
fn through_a_link(root: &std::path::Path, real_base: &std::path::Path) -> PathBuf {
    std::fs::create_dir_all(real_base).unwrap();
    let link = root.join("link");
    std::os::unix::fs::symlink(real_base, &link).unwrap();
    link
}

/// The same place through `..` is the same place: the app data folder's override.
#[test]
#[serial_test::serial(process_env)]
fn a_data_override_that_reaches_the_real_folder_through_dot_dot_fails_the_test() {
    if own_process(a_data_override_that_reaches_the_real_folder_through_dot_dot_fails_the_test) {
        return;
    }
    let fx = data_stand_in(through_dot_dot);
    assert!(std::panic::catch_unwind(camerata_dir).is_err());
    assert!(!fx.real.exists(), "{}", fx.real.display());
}

/// The same place through `..`: the state folder's override.
#[test]
#[serial_test::serial(process_env)]
fn a_state_override_that_reaches_the_real_folder_through_dot_dot_fails_the_test() {
    if own_process(a_state_override_that_reaches_the_real_folder_through_dot_dot_fails_the_test) {
        return;
    }
    let fx = stand_in(true);
    let base = through_dot_dot(fx.root.path(), fx.real.parent().unwrap());
    let _at = EnvGuard::set(crate::scan_cache::state_dir::STATE_DIR_ENV, &base);
    assert!(std::panic::catch_unwind(runs_dir).is_err());
    assert!(!fx.real.exists(), "{}", fx.real.display());
}

/// The same place through a link: the app data folder's override.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_data_override_that_reaches_the_real_folder_through_a_link_fails_the_test() {
    if own_process(a_data_override_that_reaches_the_real_folder_through_a_link_fails_the_test) {
        return;
    }
    let fx = data_stand_in(through_a_link);
    assert!(std::panic::catch_unwind(camerata_dir).is_err());
    assert!(!fx.real.exists(), "{}", fx.real.display());
}

/// The same place through a link: the state folder's override.
#[cfg(unix)]
#[test]
#[serial_test::serial(process_env)]
fn a_state_override_that_reaches_the_real_folder_through_a_link_fails_the_test() {
    if own_process(a_state_override_that_reaches_the_real_folder_through_a_link_fails_the_test) {
        return;
    }
    let fx = stand_in(true);
    let link = through_a_link(fx.root.path(), fx.real.parent().unwrap());
    let _at = EnvGuard::set(crate::scan_cache::state_dir::STATE_DIR_ENV, &link);
    assert!(std::panic::catch_unwind(runs_dir).is_err());
    assert!(!fx.real.exists(), "{}", fx.real.display());
}
