//! A Chrome this harness started, and the DevTools client on it: used by the click-throughs and by
//! the visual gate's screenshots.
//!
//! Chrome is started here and the client is only connected to it, for two reasons. The client's
//! threads need SIGCHLD blocked and Chrome must not inherit that ([`connect`]). And a Chrome that
//! ends can say how it ended: its exit status or signal, and its last words ([`ChromeProcess::state`]).

use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use headless_chrome::Browser;
use nix::sys::signal::{SigSet, SigmaskHow, Signal};

/// How long after its connection closed a Chrome may take to be seen to have ended (21 ms was the
/// longest of 40 that were killed).
const ENDS_WITHIN: Duration = Duration::from_secs(2);

/// A Chrome process, killed and reaped on drop, and the file its error output goes to.
pub struct ChromeProcess {
    child: Mutex<Child>,
    log: PathBuf,
}

impl ChromeProcess {
    /// Start `command` (Chrome, asked for a DevTools port of its own choice) with its error output
    /// in `log`.
    pub fn start(command: &mut Command, log: &Path) -> Result<Self, String> {
        let err =
            File::create(log).map_err(|e| format!("could not write {}: {e}", log.display()))?;
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(err)
            .spawn()
            .map_err(|e| format!("Chrome did not start: {e}"))?;
        Ok(Self {
            child: Mutex::new(child),
            log: log.to_path_buf(),
        })
    }

    fn child(&self) -> std::sync::MutexGuard<'_, Child> {
        self.child.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn id(&self) -> u32 {
        self.child().id()
    }

    /// Kill Chrome and wait for its end. A Chrome that has ended already is not an error.
    pub fn stop(&self) {
        let mut child = self.child();
        let _ = child.kill();
        let _ = child.wait();
    }

    /// Whether Chrome runs, or how it ended (its exit status or the signal), with its last words.
    ///
    /// Asked when something went wrong with it. The connection of a Chrome that dies closes a few
    /// milliseconds before its process can be collected, so "still running" is only believed once
    /// it has stayed the answer for [`ENDS_WITHIN`].
    pub fn state(&self) -> String {
        let start = Instant::now();
        let mut asked = self.child().try_wait();
        while matches!(asked, Ok(None)) && start.elapsed() < ENDS_WITHIN {
            std::thread::sleep(Duration::from_millis(5));
            asked = self.child().try_wait();
        }
        let how = match asked {
            Ok(None) => "it is still running".to_string(),
            Ok(Some(status)) => format!("it has ended: {status}"),
            Err(e) => format!("how it is could not be asked: {e}"),
        };
        format!("{how}{}", self.last_words())
    }

    /// Wait at most `patience` for Chrome to say where its DevTools are.
    pub fn wait_for_devtools(&self, patience: Duration) -> Result<String, String> {
        let start = Instant::now();
        loop {
            let text = std::fs::read(&self.log).unwrap_or_default();
            // Whole lines only: the address is no address while it is being written.
            let text = String::from_utf8_lossy(&text);
            let whole = text.rfind('\n').map_or("", |end| &text[..end]);
            if let Some(url) = whole
                .lines()
                .find_map(|l| l.split("DevTools listening on ").nth(1))
            {
                return Ok(url.trim().to_string());
            }
            let ended = matches!(self.child().try_wait(), Ok(Some(_)));
            if ended || start.elapsed() > patience {
                return Err(format!(
                    "Chrome did not open its DevTools within {:?} (limit {patience:?}): {}",
                    start.elapsed(),
                    self.state()
                ));
            }
            // The launch writes the line once; there is nothing else to wait on but the file.
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// The end of what Chrome wrote to its error output, or nothing.
    pub fn last_words(&self) -> String {
        let text = std::fs::read(&self.log).unwrap_or_default();
        let text = String::from_utf8_lossy(&text);
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        if lines.is_empty() {
            return String::new();
        }
        let tail = &lines[lines.len().saturating_sub(4)..];
        format!(" (Chrome's last words: {})", tail.join(" | "))
    }
}

impl Drop for ChromeProcess {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Connect a DevTools client to the Chrome at `url`, with SIGCHLD blocked in the client's threads
/// (they inherit it from this one, which gets its own signals back at once).
///
/// The client reads its connection with a time limit and takes every error but "nothing yet" for
/// the end of it (`headless_chrome` 1.0.22, `web_socket_connection.rs`): it closes the connection,
/// and the page is gone although Chrome is well. On Linux a read with a time limit is also cut
/// short (EINTR) when the kernel picks its thread for a signal, a signal nobody handles included:
/// a process that ends sends SIGCHLD to its parent, and while the parent's thread and the main
/// thread both have their signals blocked (each does while it starts a process or a thread) the
/// kernel picks another thread of the program. The app server of a whole-app click-through runs
/// `git` in this very program. A thread that blocks SIGCHLD is never picked.
///
/// One thing is left: a program that is paused and goes on (Ctrl-Z and `fg`, SIGSTOP and SIGCONT)
/// gets EINTR whatever is blocked, and the connection is closed. Only the client can mend that.
///
/// The Chrome must have been started before, outside of this: a process inherits blocked signals.
pub fn connect(url: &str, idle: Duration) -> Result<Browser, String> {
    let mut child_ends = SigSet::empty();
    child_ends.add(Signal::SIGCHLD);
    let before = child_ends
        .thread_swap_mask(SigmaskHow::SIG_BLOCK)
        .map_err(|e| format!("SIGCHLD could not be blocked: {e}"))?;
    let browser = Browser::connect_with_timeout(url.to_string(), idle);
    before
        .thread_set_mask()
        .map_err(|e| format!("this thread's signals could not be restored: {e}"))?;
    browser.map_err(|e| format!("could not connect to Chrome's DevTools: {e}"))
}
