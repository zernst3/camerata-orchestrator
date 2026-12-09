//! SIGHUP's two edges (#851, PR 918 round 2).
//!
//! - A run started with SIGHUP ignored (`nohup`, a shell's `trap '' HUP`) keeps it ignored: the
//!   listener does not take SIGHUP over ([`ignored_at_start`]), so closing the terminal does not
//!   stop a run its operator meant to outlive it.
//! - Once the terminal is gone, a write to it fails with EIO and `eprintln!` / `println!` panic,
//!   which could end the process mid-cancel with 101 instead of 129. On the first SIGHUP each
//!   standard stream that was a terminal is pointed at `/dev/null` ([`TerminalStreams::quiet`]);
//!   a stream redirected to a file or a pipe is left alone.
//!
//! The workspace forbids unsafe code and no safe call reads a signal's disposition, so the
//! disposition is read from the kernel's own report: `/proc/self/status` on Linux, `ps` elsewhere.
//! When neither can be read SIGHUP is taken over, as before this change.

/// Whether SIGHUP was set to ignored when this process started. `false` when that cannot be read.
pub(super) fn ignored_at_start() -> bool {
    hangup_in(ignored_mask())
}

/// Whether SIGHUP is in a mask of ignored signals (`false` for no mask). SIGHUP is signal 1, the
/// lowest bit.
fn hangup_in(mask: Option<u64>) -> bool {
    mask.is_some_and(|mask| mask & 1 == 1)
}

/// The mask of the signals this process ignores, from the `SigIgn` line of `/proc/self/status`.
#[cfg(target_os = "linux")]
fn ignored_mask() -> Option<u64> {
    status_mask(&std::fs::read_to_string("/proc/self/status").ok()?)
}

/// The mask of the signals this process ignores, from `ps -o sigignore=` (BSD `ps` and procps
/// both print it in hex).
#[cfg(all(unix, not(target_os = "linux")))]
fn ignored_mask() -> Option<u64> {
    let out = std::process::Command::new("/bin/ps")
        .args(["-o", "sigignore=", "-p", &std::process::id().to_string()])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    ps_mask(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(unix))]
fn ignored_mask() -> Option<u64> {
    None
}

/// The `SigIgn:` mask of a `/proc/<pid>/status` text.
#[cfg(any(test, target_os = "linux"))]
fn status_mask(status: &str) -> Option<u64> {
    status
        .lines()
        .find_map(|line| line.strip_prefix("SigIgn:"))
        .and_then(|hex| u64::from_str_radix(hex.trim(), 16).ok())
}

/// The mask `ps -o sigignore=` printed, with or without a `0x`.
#[cfg(any(test, all(unix, not(target_os = "linux"))))]
fn ps_mask(out: &str) -> Option<u64> {
    let hex = out.trim();
    let hex = hex.strip_prefix("0x").unwrap_or(hex);
    u64::from_str_radix(hex, 16).ok()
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
    fn the_status_mask_is_read_from_its_sigign_line() {
        let status = "Name:\tcamerata\nSigBlk:\t0000000000000000\nSigIgn:\t0000000000001001\n\
                      SigCgt:\t0000000180000002\n";
        assert_eq!(status_mask(status), Some(0x1001));
        assert_eq!(status_mask("Name:\tcamerata\n"), None);
        assert_eq!(status_mask("SigIgn:\tnot hex\n"), None);
    }

    #[test]
    fn the_ps_mask_is_read_with_or_without_0x() {
        assert_eq!(ps_mask("       1\n"), Some(1));
        assert_eq!(ps_mask("0x1000\n"), Some(0x1000));
        assert_eq!(ps_mask("0000000000000001\n"), Some(1));
        assert_eq!(ps_mask("\n"), None);
    }

    #[test]
    fn sighup_is_the_lowest_bit_of_the_mask() {
        // SIGHUP and SIGPIPE ignored (bits 0 and 12): SIGHUP counts.
        assert!(hangup_in(status_mask("SigIgn:\t0000000000001001\n")));
        assert!(hangup_in(ps_mask("1")));
        // SIGPIPE alone (what the Rust runtime sets): SIGHUP does not.
        assert!(!hangup_in(status_mask("SigIgn:\t0000000000001000\n")));
        // A mask that cannot be read: SIGHUP is taken over, as before.
        assert!(!hangup_in(None));
    }
}
