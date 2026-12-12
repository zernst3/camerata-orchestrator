//! SIGHUP's two edges (#851, PR 918 rounds 2 and 3).
//!
//! - A run started with SIGHUP ignored (`nohup`, a shell's `trap '' HUP`) keeps it ignored: the
//!   listener does not take SIGHUP over ([`ignored_at_start`]), so closing the terminal does not
//!   stop a run its operator meant to outlive it.
//! - Once the terminal is gone, a write to it fails with EIO and `eprintln!` / `println!` panic,
//!   which could end the process mid-cancel with 101 instead of 129. The command line prints
//!   through `crate::errln!` and its kin, which drop a failed write (#944); on the first SIGHUP
//!   each standard stream that was a terminal is also pointed at `/dev/null`
//!   ([`TerminalStreams::quiet`]), so a print made elsewhere goes nowhere too. A stream
//!   redirected to a file or a pipe is left alone.
//!
//! SIGHUP's setting is read by `camerata_sighup_probe` with one read-only `sigaction` call (the
//! workspace's one unsafe exception, in a crate of its own). When it cannot be read SIGHUP is
//! taken over, as before round 2.

/// Whether SIGHUP was set to ignored when this process started. `false` when that cannot be read.
pub(super) fn ignored_at_start() -> bool {
    ignored(camerata_sighup_probe::sighup_ignored())
}

/// Whether a read of SIGHUP's setting says ignored. A read that failed (`None`) is not: SIGHUP is
/// then taken over, so a closed terminal still stops the run cleanly.
fn ignored(read: Option<bool>) -> bool {
    read == Some(true)
}

/// The line printed when SIGHUP's handler could not be installed (#944): Ctrl+C and SIGTERM
/// still stop the run cleanly, a closed terminal ends it with no stop note.
#[cfg(unix)]
pub(super) fn off_line(e: &std::io::Error) -> String {
    format!(
        "camerata inspect: hang-up handling is off (SIGHUP could not be set up: {e}). Closing \
         this terminal ends the run with no stop note; keep it open or start the run under \
         nohup. Ctrl+C and SIGTERM still stop it cleanly."
    )
}

/// Which standard streams were terminals when the listener started. Read then and not at the
/// hang-up: once a terminal is hung up the kernel answers `isatty` on it with an error, so a check
/// at that point would miss the very stream that needs pointing elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct TerminalStreams {
    pub(super) stdin: bool,
    pub(super) stdout: bool,
    pub(super) stderr: bool,
}

impl TerminalStreams {
    /// The standard streams that are terminals now.
    pub(super) fn now() -> Self {
        use std::io::IsTerminal;
        Self {
            stdin: std::io::stdin().is_terminal(),
            stdout: std::io::stdout().is_terminal(),
            stderr: std::io::stderr().is_terminal(),
        }
    }

    /// Point each of these streams at `/dev/null`, so a print after the terminal closed goes
    /// nowhere instead of panicking. Best effort: a stream that cannot be pointed there stays.
    #[cfg(unix)]
    pub(super) fn quiet(self) {
        if self == Self::default() {
            return;
        }
        let Ok(null) = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/null")
        else {
            return;
        };
        if self.stdin {
            let _ = rustix::stdio::dup2_stdin(&null);
        }
        if self.stdout {
            let _ = rustix::stdio::dup2_stdout(&null);
        }
        if self.stderr {
            let _ = rustix::stdio::dup2_stderr(&null);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_read_that_says_ignored_leaves_sighup_alone() {
        assert!(ignored(Some(true)));
        assert!(!ignored(Some(false)));
        // A read that failed: SIGHUP is taken over, as before.
        assert!(!ignored(None));
    }
}
