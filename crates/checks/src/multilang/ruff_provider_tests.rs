//! The Python layer-2 check runs Camerata's provisioned ruff by its absolute path, never the
//! `ruff` the repository's dependencies put into the venv nor one on `PATH` (#587).

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use camerata_core::{CheckRunner, Role};

use super::super::PythonCheckRunner;
use super::{RuffFuture, RuffProvider, NO_RUFF_PROVIDER, TEST_RUFF_PROVIDER};

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A worktree with a manifest and a venv whose `ruff` and `pytest` record that they ran, a fake
/// `pip`, and a provisioned ruff elsewhere that records the same. Returns (worktree, the log,
/// the provisioned ruff, the runner, the temp dirs).
fn world() -> (
    PathBuf,
    PathBuf,
    PathBuf,
    PythonCheckRunner,
    tempfile::TempDir,
) {
    let root = tempfile::tempdir().unwrap();
    let worktree = root.path().join("acme-py");
    fs::create_dir_all(&worktree).unwrap();
    fs::write(worktree.join("requirements.txt"), "pytest\n").unwrap();
    let log = root.path().join("ran.log");
    let bin = worktree.join(".camerata-venv").join("bin");
    let record = |who: &str| format!("#!/bin/sh\necho \"{who}\" >> '{}'\nexit 0\n", log.display());
    script(&bin.join("ruff"), &record("the venv's ruff"));
    script(&bin.join("pytest"), &record("the venv's pytest"));
    let pip = root.path().join("fake-pip");
    script(&pip, "#!/bin/sh\nexit 0\n");
    let provisioned = root.path().join("tooling/pinned/ruff-0.17.5/ruff");
    script(&provisioned, &record("the provisioned ruff"));
    let runner = PythonCheckRunner {
        on_progress: None,
        python_bin_override: None,
        pip_bin_override: Some(pip.to_string_lossy().into_owned()),
    };
    (worktree, log, provisioned, runner, root)
}

fn dev() -> Role {
    Role {
        name: "dev".into(),
        rule_subset: Vec::new(),
        allowed_paths: Vec::new(),
    }
}

fn provider_of(path: PathBuf) -> RuffProvider {
    Arc::new(move || -> RuffFuture {
        let path = path.clone();
        Box::pin(async move { Ok(path) })
    })
}

#[tokio::test]
async fn the_python_check_runs_the_provisioned_ruff_never_the_venv_one() {
    let (worktree, log, provisioned, runner, _root) = world();
    let outcome = TEST_RUFF_PROVIDER
        .scope(provider_of(provisioned), runner.check(&dev(), &worktree))
        .await
        .expect("the check runs");
    assert!(outcome.violated.is_empty(), "{outcome:?}");
    let ran = fs::read_to_string(&log).unwrap();
    assert!(ran.contains("the provisioned ruff"), "{ran}");
    assert!(!ran.contains("the venv's ruff"), "{ran}");
    assert!(ran.contains("the venv's pytest"), "{ran}");
}

#[tokio::test]
async fn a_ruff_that_cannot_be_provisioned_fails_the_check_closed() {
    let (worktree, log, _provisioned, runner, _root) = world();
    let failing: RuffProvider =
        Arc::new(|| -> RuffFuture { Box::pin(async { Err("the download failed".to_string()) }) });
    let err = TEST_RUFF_PROVIDER
        .scope(failing, runner.check(&dev(), &worktree))
        .await
        .expect_err("fails closed");
    let text = format!("{err:#}");
    assert!(text.contains("could not be provisioned"), "{text}");
    assert!(text.contains("the download failed"), "{text}");
    assert!(text.contains("not reporting clean"), "{text}");
    let ran = fs::read_to_string(&log).unwrap_or_default();
    assert!(!ran.contains("ruff"), "no ruff ran: {ran}");
}

#[tokio::test]
async fn with_no_provider_the_python_check_fails_closed() {
    let (worktree, log, _provisioned, runner, _root) = world();
    let err = runner
        .check(&dev(), &worktree)
        .await
        .expect_err("fails closed");
    assert!(format!("{err:#}").contains(NO_RUFF_PROVIDER), "{err:#}");
    let ran = fs::read_to_string(&log).unwrap_or_default();
    assert!(!ran.contains("ruff"), "no ruff ran: {ran}");
}

#[tokio::test]
async fn a_relative_ruff_path_is_refused() {
    let (worktree, _log, _provisioned, runner, _root) = world();
    let err = TEST_RUFF_PROVIDER
        .scope(
            provider_of(PathBuf::from("ruff")),
            runner.check(&dev(), &worktree),
        )
        .await
        .expect_err("refused");
    assert!(
        format!("{err:#}").contains("not an absolute path"),
        "{err:#}"
    );
}
