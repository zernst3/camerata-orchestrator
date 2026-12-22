#![allow(clippy::unwrap_used)]
//! A command that does the work of a switched-off part itself says so, exits 1 and does nothing.

use camerata_api_types::features::{Feature, SWITCHED_OFF_SENTENCE};

/// Every command of governed development that asks no server, and `schedule`.
const COMMANDS: [&[&str]; 9] = [
    &["live-demo"],
    &["build-demo"],
    &["po-demo"],
    &["worktracker-demo"],
    &["maintenance-demo"],
    &["deploy-demo"],
    &["worktracker-live"],
    &["projects-live"],
    &["schedule", "show", "acme"],
];

fn run(args: &[&str], on: Option<Feature>) -> std::process::Output {
    let folder = tempfile::tempdir().unwrap();
    let mut command = camerata_test_env::offline_command(env!("CARGO_BIN_EXE_camerata"));
    command
        .args(args)
        .current_dir(folder.path())
        .env("CAMERATA_STATE_DIR", folder.path().join("state"))
        .env("CAMERATA_DATA_DIR", folder.path().join("data"));
    for feature in Feature::ALL {
        command.env_remove(feature.env_var());
    }
    if let Some(feature) = on {
        command.env(feature.env_var(), "true");
    }
    command.output().unwrap()
}

#[test]
fn a_command_of_a_switched_off_part_says_so_and_does_nothing() {
    for args in COMMANDS {
        let output = run(args, None);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{args:?}: {stderr}");
        assert_eq!(stderr.trim(), SWITCHED_OFF_SENTENCE, "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?} did some work");
    }
}

#[test]
fn a_demo_runs_when_its_part_is_on_and_a_self_check_runs_always() {
    for (args, on) in [
        (["worktracker-demo"], Some(Feature::GovernedDevelopment)),
        (["acceptance"], None),
    ] {
        let output = run(&args, on);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?}: {stderr}");
        assert!(!stderr.contains(SWITCHED_OFF_SENTENCE), "{args:?}");
    }
}
