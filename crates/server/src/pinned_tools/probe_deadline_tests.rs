//! #801: the first-start `--version` probes of freshly installed tools (the downloaded artifacts'
//! [`super::first_start`] and semgrep's) are bounded. A fake tool sleeps far past a short test
//! deadline; the probe stops with [`ProvisionError::NoAnswer`] naming the tool, and no test waits
//! the real [`super::FIRST_START_LIMIT`].

use super::*;
use std::os::unix::fs::PermissionsExt;
use std::time::{Duration, Instant};

const TEST_DEADLINE: Duration = Duration::from_millis(300);
/// Far past [`TEST_DEADLINE`], far below the fake's sleep: a probe that ignores its deadline
/// fails here instead of hanging the test.
const WATCHDOG: Duration = Duration::from_secs(10);

fn hung_tool(dir: &Path) -> PathBuf {
    let program = dir.join("hung-tool");
    std::fs::write(&program, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    program
}

fn assert_no_answer(err: &ProvisionError, tool: &str) {
    assert!(
        matches!(err, ProvisionError::NoAnswer { tool: t, within } if *t == tool && within == "300 ms"),
        "{err:?}"
    );
    assert!(
        err.to_string()
            .starts_with(&format!("{tool} did not answer --version within 300 ms")),
        "{err}"
    );
}

#[tokio::test]
async fn a_hung_first_start_is_a_stop_naming_the_tool() {
    let dir = tempfile::tempdir().unwrap();
    let bin = hung_tool(dir.path());
    let started = Instant::now();
    let err = tokio::time::timeout(
        WATCHDOG,
        first_start_within(
            &bin,
            std::ffi::OsStr::new("/usr/bin:/bin"),
            "osv-scanner",
            TEST_DEADLINE,
        ),
    )
    .await
    .expect("the first start ignored its deadline and hung")
    .expect_err("a hung first start is never a success");
    assert!(started.elapsed() < WATCHDOG);
    assert_no_answer(&err, "osv-scanner");
}

#[tokio::test]
async fn a_hung_semgrep_first_start_is_a_stop_naming_semgrep() {
    let tools = fixtures::FakeTools::new();
    let dir = tempfile::tempdir().unwrap();
    let bin = hung_tool(dir.path());
    let started = Instant::now();
    let err = tokio::time::timeout(
        WATCHDOG,
        semgrep::semgrep_answers_version(&tools.env, &bin, TEST_DEADLINE),
    )
    .await
    .expect("the semgrep probe ignored its deadline and hung")
    .expect_err("a hung semgrep is never installed");
    assert!(started.elapsed() < WATCHDOG);
    assert_no_answer(&err, "semgrep");
}
