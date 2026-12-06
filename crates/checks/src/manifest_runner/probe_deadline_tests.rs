//! #801: a pinned tool whose `--version` probe hangs fails the check closed at the deadline.
//! The fake tool sleeps far past a short test deadline; no test waits the real one.

use super::*;
use crate::manifest::ManifestCheck;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const TEST_DEADLINE: Duration = Duration::from_millis(300);
/// Far past [`TEST_DEADLINE`], far below the fake's sleep: a probe that ignores its deadline
/// fails here instead of hanging the test.
const WATCHDOG: Duration = Duration::from_secs(10);

/// A tool that never answers `--version`.
fn hung_tool(dir: &Path) -> PathBuf {
    let program = dir.join("hung-tool");
    std::fs::write(&program, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

#[tokio::test]
async fn a_hung_version_probe_is_no_answer_naming_the_tool_never_a_match() {
    let dir = tempfile::tempdir().unwrap();
    let tool = hung_tool(dir.path());
    let tool = tool.to_str().unwrap();
    let started = Instant::now();
    let outcome = tokio::time::timeout(
        WATCHDOG,
        check_tool_version_within(tool, "1.0.0", TEST_DEADLINE),
    )
    .await
    .expect("the probe ignored its deadline and hung");
    assert!(started.elapsed() < WATCHDOG);
    let VersionCheckOutcome::NoAnswer { reason } = outcome else {
        panic!("a hung probe must be NoAnswer, got {outcome:?}");
    };
    assert_eq!(
        reason,
        format!("{tool} did not answer --version within 300 ms, so the probe was stopped")
    );
}

/// Through the runner: the check is a violation, its command is never run, and the
/// diagnostics say which tool did not answer within how long.
#[tokio::test]
async fn the_runner_fails_the_check_closed_and_does_not_run_its_command() {
    let dir = tempfile::tempdir().unwrap();
    let tool = hung_tool(dir.path());
    let ran = dir.path().join("ran");
    let manifest = CheckManifest {
        checks: vec![ManifestCheck {
            id: "PINNED-TOOL-1".to_string(),
            name: "Pinned tool".to_string(),
            command: format!("touch '{}'", ran.display()),
            severity: "high".to_string(),
            in_loop: true,
            tool: Some(tool.to_string_lossy().into_owned()),
            version: Some("1.0.0".to_string()),
            install: None,
        }],
        ..Default::default()
    };
    let runner =
        ManifestCheckRunner::with_manifest(manifest).with_version_probe_deadline(TEST_DEADLINE);
    let role = Role {
        name: "Test".to_string(),
        rule_subset: vec![],
        allowed_paths: vec![],
    };
    let outcome = tokio::time::timeout(WATCHDOG, runner.check(&role, dir.path()))
        .await
        .expect("the runner ignored the probe deadline and hung")
        .unwrap();
    assert_eq!(outcome.violated, vec![RuleId("PINNED-TOOL-1".to_string())]);
    assert!(!ran.exists(), "the check command must not run");
    assert!(
        outcome
            .diagnostics
            .contains("did not answer --version within 300 ms"),
        "{}",
        outcome.diagnostics
    );
    assert!(
        outcome.diagnostics.contains("hung-tool"),
        "{}",
        outcome.diagnostics
    );
}
