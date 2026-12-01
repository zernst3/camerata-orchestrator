//! The dev loop's Python check (`camerata_checks::PythonCheckRunner`) runs the ruff Camerata
//! provisions, through the provider the server's router registers
//! ([`super::register_ruff_for_layer2_checks`], #587).

use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use camerata_core::{CheckRunner, Role};

use super::fixtures::{seed_fakes_under_the_real_pins, FakeTools};
use super::{pins, Artifact, Platform};

fn script(path: &Path, body: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

#[tokio::test]
#[serial_test::serial(process_env)]
async fn the_dev_loops_python_check_runs_the_pinned_ruff_from_the_tooling_folder() {
    let root = tempfile::tempdir().unwrap();
    let tooling = root.path().join("tooling");
    seed_fakes_under_the_real_pins(&tooling).await;
    let _dir =
        camerata_test_env::EnvGuard::set(crate::tool_provisioning::TOOLING_DIR_ENV, &tooling);
    let _offline = camerata_test_env::EnvGuard::set(super::OFFLINE_ENV, "1");

    // A Python worktree whose venv is already there, with a `pip`, a `pytest` and a `ruff` of its
    // own; the venv's ruff records that it ran.
    let worktree = root.path().join("acme-py");
    std::fs::create_dir_all(&worktree).unwrap();
    std::fs::write(worktree.join("requirements.txt"), "pytest\n").unwrap();
    let bin = worktree.join(".camerata-venv").join("bin");
    let venv_log = root.path().join("venv-ruff.log");
    script(&bin.join("pip"), "#!/bin/sh\nexit 0\n");
    script(&bin.join("pytest"), "#!/bin/sh\nexit 0\n");
    script(
        &bin.join("ruff"),
        &format!("#!/bin/sh\necho ran >> '{}'\nexit 0\n", venv_log.display()),
    );

    // Building the server's router registers the provider, as the app does at start.
    let _app = crate::router(crate::AppState::new(std::sync::Arc::new(
        crate::InMemoryStoryStore::new(),
    )));
    let role = Role {
        name: "dev".into(),
        rule_subset: Vec::new(),
        allowed_paths: Vec::new(),
    };
    camerata_checks::PythonCheckRunner::new()
        .check(&role, &worktree)
        .await
        .expect("the Python check runs");

    let pinned = super::fetch::entry_point(
        &tooling,
        pins::pins(Artifact::Ruff),
        Platform::current().unwrap_or(Platform::LinuxX64),
    )
    .unwrap();
    assert!(
        !FakeTools::runs_of(&pinned).is_empty(),
        "the pinned ruff in the tooling folder ran"
    );
    assert!(!venv_log.exists(), "the venv's ruff never ran");
}
