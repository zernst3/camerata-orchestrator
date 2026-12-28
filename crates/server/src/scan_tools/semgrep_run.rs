//! One pass of Semgrep over a folder, within a limit of time.
//!
//! Semgrep's own limits do not always hold: on one machine 60,000 calls in one chain (660 KB) kept it
//! busy for more than 25 minutes, and nothing would have ended it. So the whole run has a limit. When
//! it is over, Semgrep and all it started are ended, and a second run leaves out the files over
//! [`SMALL`]. The record then names them ([`super::semgrep_reach`]), and the rest is checked. A
//! second run that is not done either is a tool that did not finish.
//!
//! The second run leaves files out by size because Semgrep does not say on which file it is, and
//! because the time for one file grows faster than its size: a chain of 110 KB takes a minute, one of
//! 220 KB five. No file under [`SMALL`] that was tried took a minute, also not a chain or a sum that
//! fills it, and the one check that ran out of time on it is named.

use std::path::Path;
use std::time::Duration;

use camerata_agent::HeartbeatFn;

use super::invoke::{run_capture_stdout_env, semgrep_args};
use super::semgrep_reach::RecordFile;
use crate::onboard::files::MAX_FILE_BYTES;

/// The largest file that the second run reads, in bytes.
pub(super) const SMALL: u64 = 64 * 1024;

/// What a run may take however little code there is. The slowest single file that comes to its end
/// known so far, a minified bundle of 842 KB, takes a bit more than a minute.
const AT_LEAST: Duration = Duration::from_secs(10 * 60);
/// What it may take on top for each megabyte of code. Of 16,000 Python files (185 MB) it took
/// 2.5 seconds for each. The slowest honest code measured are JavaScript libraries: 83 MB of all
/// sizes took 16 seconds on four cores, and 8.6 MB of files over 64 KB took 25 on four, 33 on two and
/// 75 on one. A run that is ended too early loses checks and one that is ended late only time. So this
/// is twice what such files need on more than one core. On a single one they reach the limit from
/// about 40 MB on. Then they are named, and the rest is checked.
const FOR_A_MEGABYTE: Duration = Duration::from_secs(60);

/// How long one run over `code` bytes may take.
pub(super) fn time_for(code: u64) -> Duration {
    AT_LEAST + FOR_A_MEGABYTE.mul_f64(code as f64 / 1e6)
}

/// A run that came to its end.
pub(super) struct Finished {
    pub stdout: String,
    pub stderr: String,
    /// The size of the largest file it was given to read.
    pub read_up_to: u64,
}

/// Run `program` on `dir` with the rules in `rules_dir` and what it writes in the places of `record`,
/// for at most `limit`, and once more without the large files when that was too short.
pub(super) async fn run_within(
    limit: Duration,
    dir: &Path,
    program: &str,
    rules_dir: &str,
    record: &RecordFile,
    envs: &[(&str, &Path)],
    on_progress: Option<&HeartbeatFn>,
) -> anyhow::Result<Finished> {
    // Python looks at this one first, on every system.
    let mut envs = envs.to_vec();
    envs.push(("TMPDIR", &record.temp));
    for read_up_to in [MAX_FILE_BYTES as u64, SMALL] {
        let args = semgrep_args(rules_dir, &record.path, read_up_to);
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let run = run_capture_stdout_env(dir, program, &args, &envs, on_progress);
        // Over the limit the run is dropped, which ends the process and all it started.
        if let Ok(done) = tokio::time::timeout(limit, run).await {
            let (stdout, _ok, stderr) = done?;
            return Ok(Finished {
                stdout,
                stderr,
                read_up_to,
            });
        }
    }
    anyhow::bail!(
        "semgrep was not done after {} seconds and was ended, with all files and again without \
         those over {} KB. Try again when the computer has less to do. If it happens again, put \
         folders with generated code on the list \"Excluded by agreement\" in the inspection settings",
        limit.as_secs(),
        SMALL / 1024
    )
}

#[cfg(test)]
#[path = "semgrep_run_tests.rs"]
mod tests;
