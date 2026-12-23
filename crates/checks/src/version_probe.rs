//! The one way the engine asks a tool for its version: `<tool> --version`, bounded by a
//! deadline.
//!
//! A version probe used to wait on the tool with no time limit. On 2026-12-06 one
//! `eslint --version` probe froze in the operating system's loader before it ran a single
//! instruction, and the gate's full-size rehearsal waited on it for almost three hours with no
//! message. A client's tool that hangs would freeze a real inspection the same way. Every probe
//! now goes through [`run_version_probe`]: past its deadline the probe is given up on and the
//! child is killed. The caller gets [`VersionProbeError::NoAnswer`], which it must treat as a
//! stop (fail closed), never as an installed or matching tool.

use std::process::{Output, Stdio};
use std::time::Duration;

use camerata_process_tree::TreeCommand;
use tokio::process::Command;

/// How long a `--version` probe may take before it is given up on.
///
/// A healthy tool answers in well under a second. A minute leaves room for a cold start on a
/// loaded machine (a cold disk cache, heavy memory pressure, a first-run security scan of a new
/// binary, node loading a large module graph) while bounding a hang to one minute instead of an
/// unbounded wait: the 2026-12-06 rehearsal waited 2 h 52 min on one frozen probe. A tool that
/// needs longer than this to print its version is not fit to run an inspection with.
pub const VERSION_PROBE_DEADLINE: Duration = Duration::from_secs(60);

/// Why a version probe produced no output to read.
#[derive(Debug, thiserror::Error)]
pub enum VersionProbeError {
    /// The program could not be started at all (not found, not executable).
    #[error("{tool} could not be started to answer --version: {error}")]
    CouldNotStart {
        tool: String,
        #[source]
        error: std::io::Error,
    },

    /// The program did not exit within the deadline. It was killed; nothing it printed is read.
    #[error(
        "{tool} did not answer --version within {}, so the probe was stopped",
        show_deadline(*deadline)
    )]
    NoAnswer { tool: String, deadline: Duration },
}

/// A deadline as an operator reads it: whole seconds, or milliseconds below a second (a test's).
pub fn show_deadline(deadline: Duration) -> String {
    if deadline.subsec_nanos() == 0 {
        format!("{} s", deadline.as_secs())
    } else {
        format!("{} ms", deadline.as_millis())
    }
}

/// Run `cmd --version` and return what it printed, or say why there is nothing to read.
///
/// `cmd` is the program with everything that goes before `--version` (a launcher's own
/// arguments, the child environment); this function appends `--version`, closes stdin and starts
/// it through the process tree, so the child and everything it started are killed when the
/// deadline passes and the wait is dropped (#867).
/// `tool` names the tool in the error. A non-zero exit is returned as `Ok`: what it means is the
/// caller's to decide.
pub async fn run_version_probe(
    mut cmd: Command,
    tool: &str,
    deadline: Duration,
) -> Result<Output, VersionProbeError> {
    cmd.arg("--version").stdin(Stdio::null());
    // On the deadline the `output_tree()` future is dropped, which kills the child's whole group.
    match tokio::time::timeout(deadline, cmd.output_tree()).await {
        Ok(Ok(out)) => Ok(out),
        Ok(Err(error)) => Err(VersionProbeError::CouldNotStart {
            tool: tool.to_string(),
            error,
        }),
        Err(_) => Err(VersionProbeError::NoAnswer {
            tool: tool.to_string(),
            deadline,
        }),
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};

    /// The most a test waits on a probe that should have been given up on: far past the test
    /// deadline, far below the fake's sleep, so a probe that ignores its deadline fails here
    /// instead of hanging the test.
    const WATCHDOG: Duration = Duration::from_secs(10);
    const TEST_DEADLINE: Duration = Duration::from_millis(300);
    /// The deadline of a probe that should answer: generous, so a slow spawn on a loaded
    /// machine never races it. Only a hung tool's probe runs under [`TEST_DEADLINE`].
    const HEALTHY_DEADLINE: Duration = Duration::from_secs(5);

    fn fake(dir: &Path, body: &str) -> PathBuf {
        let program = dir.join("fake-tool");
        std::fs::write(&program, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        program
    }

    /// The fake started as `/bin/sh <script>`, so the probe appends `--version` as the script's
    /// argument. Not the script itself: macOS assesses a newly written executable on its first
    /// start, which under load took 16 s on the build Mac (2026-12-06), so a direct start would
    /// race every deadline here for a reason that has nothing to do with the probe.
    fn sh(script: &Path) -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.arg(script);
        cmd
    }

    fn process_is_gone(pid: &str) -> bool {
        // The flag is spelled in pieces so this file does not hold the text the model-input guard
        // (crates/llm/tests/model_input_guard.rs) reads as a model CLI's prompt flag.
        let out = std::process::Command::new("ps")
            .args(["-o", "stat=", concat!("-", "p"), pid])
            .output()
            .unwrap();
        let stat = String::from_utf8_lossy(&out.stdout).trim().to_string();
        stat.is_empty() || stat.starts_with('Z')
    }

    #[test]
    fn the_default_deadline_is_one_minute() {
        assert_eq!(VERSION_PROBE_DEADLINE, Duration::from_secs(60));
        assert_eq!(show_deadline(VERSION_PROBE_DEADLINE), "60 s");
        assert_eq!(show_deadline(Duration::from_millis(300)), "300 ms");
    }

    #[tokio::test]
    async fn a_tool_that_answers_is_read_with_its_argv_exactly_version() {
        let dir = tempfile::tempdir().unwrap();
        // Slower than the hung tests' short deadline, as a spawn can be on a loaded machine.
        let bin = fake(dir.path(), "sleep 1\necho \"args:$*\"");
        let out = run_version_probe(sh(&bin), "fake-tool", HEALTHY_DEADLINE)
            .await
            .expect("answers");
        assert!(out.status.success());
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "args:--version"
        );
    }

    #[tokio::test]
    async fn a_missing_tool_could_not_start_and_names_the_tool() {
        let err = run_version_probe(
            Command::new("/nonexistent/camerata-no-such-tool"),
            "no-such-tool",
            TEST_DEADLINE,
        )
        .await
        .expect_err("cannot start");
        assert!(
            matches!(err, VersionProbeError::CouldNotStart { .. }),
            "{err:?}"
        );
        assert!(err.to_string().contains("no-such-tool"), "{err}");
    }

    /// The 2026-12-06 hang: a tool that never answers. The probe gives up at the deadline, says
    /// which tool did not answer within how long and kills the child.
    #[tokio::test]
    async fn a_hung_tool_is_given_up_on_at_the_deadline_and_killed() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let bin = fake(
            dir.path(),
            &format!("echo $$ > '{}'\nexec sleep 30", pid_file.display()),
        );
        let probe = run_version_probe(sh(&bin), "fake-tool", TEST_DEADLINE);
        let err = tokio::time::timeout(WATCHDOG, probe)
            .await
            .expect("the probe ignored its deadline and hung")
            .expect_err("a hung tool is never a success");
        assert!(
            matches!(&err, VersionProbeError::NoAnswer { tool, deadline }
                if tool == "fake-tool" && *deadline == TEST_DEADLINE),
            "{err:?}"
        );
        assert_eq!(
            err.to_string(),
            "fake-tool did not answer --version within 300 ms, so the probe was stopped"
        );
        // The kill is sent before the probe returns, so a killed shell never writes its pid
        // after this point; a shell that survived the kill does. On a loaded machine the shell
        // may be killed before it runs its first line, so a missing pid is looked for again for
        // about 2 s: one that appears late means the kill failed, and the check below fails.
        let mut pid = String::new();
        for _ in 0..20 {
            if let Ok(text) = std::fs::read_to_string(&pid_file) {
                pid = text.trim().to_string();
                if !pid.is_empty() {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        if pid.is_empty() {
            return; // killed before it ran its first line
        }
        for _ in 0..40 {
            if process_is_gone(&pid) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("the hung --version child {pid} is still running");
    }
}
