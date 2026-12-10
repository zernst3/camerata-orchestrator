//! The real [`Launchd`] and [`RunDueProbe`] (#794), and the ones a state built for tests holds.
//!
//! [`Launchctl`] runs `/bin/launchctl` in the owner's GUI domain (`gui/<uid>`), the same calls the
//! repository's own launchd install scripts make (`scripts/install-cargo-disk-guard.sh`).
//! [`HelpProbe`] runs `<program> schedule run-due --help`. Each child gets no input and a hard
//! time limit, so a hung call cannot hold the install lock and the request for ever. No test
//! runs either: tests pass stand-ins (`scheduler_entry_tests.rs`).

use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::{Launchd, RunDueProbe};

/// How long one `launchctl` call may take.
const LAUNCHCTL_TIME_LIMIT: Duration = Duration::from_secs(20);
/// How long a `launchctl bootout` may take: it waits for a running check to stop, and launchd
/// gives a job 20 seconds to exit before it kills it.
const BOOTOUT_TIME_LIMIT: Duration = Duration::from_secs(60);
/// How long `camerata schedule run-due --help` may take.
const PROBE_TIME_LIMIT: Duration = Duration::from_secs(10);
/// `launchctl print` exits with this when the job is not loaded ("Could not find service").
const NOT_FOUND_EXIT: i32 = 113;

/// What a finished child came to.
struct Finished {
    code: Option<i32>,
    stderr: String,
}

/// Runs `program args` with no input, waiting at most `limit`; a child still running then is
/// killed and the call fails.
fn run(program: &Path, args: &[&str], limit: Duration) -> Result<Finished, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {}: {e}", program.display()))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stderr = String::new();
                if let Some(mut pipe) = child.stderr.take() {
                    use std::io::Read as _;
                    let _ = pipe.read_to_string(&mut stderr);
                }
                return Ok(Finished {
                    code: status.code(),
                    stderr,
                });
            }
            Ok(None) if started.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{} did not finish within {} seconds",
                    program.display(),
                    limit.as_secs()
                ));
            }
            Err(e) => return Err(format!("cannot wait for {}: {e}", program.display())),
        }
    }
}

/// The first line the child wrote to its error output, or what its exit said.
fn reason(what: &str, done: &Finished) -> String {
    done.stderr
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| match done.code {
            Some(code) => format!("{what} exited with status {code}"),
            None => format!("{what} was stopped by a signal"),
        })
}

/// `launchctl` in the owner's GUI domain.
pub(super) struct Launchctl;

impl Launchctl {
    const PROGRAM: &'static str = "/bin/launchctl";

    /// `gui/<uid>`: the owner's login session, where a per-user entry runs as the owner.
    fn domain() -> Result<String, String> {
        let out = Command::new("/usr/bin/id")
            .arg("-u")
            .stdin(Stdio::null())
            .output()
            .map_err(|e| format!("cannot read your user id: {e}"))?;
        let uid = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || uid.is_empty() || !uid.bytes().all(|b| b.is_ascii_digit()) {
            return Err("cannot read your user id".to_string());
        }
        Ok(format!("gui/{uid}"))
    }

    fn call(args: &[&str]) -> Result<Finished, String> {
        run(Path::new(Self::PROGRAM), args, LAUNCHCTL_TIME_LIMIT)
    }
}

impl Launchd for Launchctl {
    fn is_loaded(&self, label: &str) -> Result<bool, String> {
        let target = format!("{}/{label}", Self::domain()?);
        let done = Self::call(&["print", &target])?;
        match done.code {
            Some(0) => Ok(true),
            Some(NOT_FOUND_EXIT) => Ok(false),
            _ if done.stderr.contains("Could not find service") => Ok(false),
            _ => Err(reason("launchctl print", &done)),
        }
    }

    fn bootstrap(&self, plist: &Path) -> Result<(), String> {
        let domain = Self::domain()?;
        let plist = plist
            .to_str()
            .ok_or_else(|| "the entry path is not UTF-8 text".to_string())?;
        let done = Self::call(&["bootstrap", &domain, plist])?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(reason("launchctl bootstrap", &done)),
        }
    }

    fn bootout(&self, label: &str) -> Result<(), String> {
        let target = format!("{}/{label}", Self::domain()?);
        let done = run(
            Path::new(Self::PROGRAM),
            &["bootout", &target],
            BOOTOUT_TIME_LIMIT,
        )?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(reason("launchctl bootout", &done)),
        }
    }
}

/// Asks the program for the help of `schedule run-due`: a program without the command (before
/// #499) exits with an error, and the install is refused.
pub(super) struct HelpProbe;

impl RunDueProbe for HelpProbe {
    fn runs_due(&self, program: &Path) -> Result<(), String> {
        let done = run(
            program,
            &["schedule", "run-due", "--help"],
            PROBE_TIME_LIMIT,
        )?;
        match done.code {
            Some(0) => Ok(()),
            _ => Err(format!(
                "{} has no schedule run-due command yet, so the entry would run nothing",
                program.display()
            )),
        }
    }
}

/// What a state built for tests holds: it is never asked, because that host answers as off the
/// Mac, and it refuses if it is.
pub(super) struct NoLaunchd;

const NO_LAUNCHD: &str = "this server has no scheduler host";

impl Launchd for NoLaunchd {
    fn is_loaded(&self, _label: &str) -> Result<bool, String> {
        Err(NO_LAUNCHD.to_string())
    }
    fn bootstrap(&self, _plist: &Path) -> Result<(), String> {
        Err(NO_LAUNCHD.to_string())
    }
    fn bootout(&self, _label: &str) -> Result<(), String> {
        Err(NO_LAUNCHD.to_string())
    }
}

/// See [`NoLaunchd`].
pub(super) struct NoProbe;

impl RunDueProbe for NoProbe {
    fn runs_due(&self, _program: &Path) -> Result<(), String> {
        Err(NO_LAUNCHD.to_string())
    }
}
