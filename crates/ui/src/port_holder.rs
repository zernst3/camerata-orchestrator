//! Which program listens on the server's address, and how the app stops a Camerata server there that
//! does nothing any more.
//!
//! Only a listener on the very address counts. A program that is connected to it, such as a browser,
//! the command line or the app itself, holds nothing. What is stopped is a server by its program
//! file, never by a word in its command line.

use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::server_process::{SERVER_BIN_NAME, SERVER_STOP_WAIT};

/// A process that listens on the port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listener {
    pub pid: u32,
    /// Its program file, when the system tells.
    program: Option<PathBuf>,
    /// On our very address, not on every address of the machine. A server can start beside the
    /// latter on some systems.
    pub on_our_address: bool,
}

/// What a process has done so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Work {
    cpu: Duration,
    has_children: bool,
}

/// The output of a system tool; `None` when it could not run or found nothing. The caller names the
/// program as a literal, so that the guard over model calls sees which programs this file starts.
fn ask(tool: &mut Command) -> Option<String> {
    let out = tool.output().ok()?;
    (out.status.success() && !out.stdout.is_empty())
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every process that listens on the port of `addr`. Empty when nobody does and when the system
/// does not tell (there is no `lsof`).
pub fn listeners(addr: &str) -> Vec<Listener> {
    let port = addr.rsplit(':').next().unwrap_or_default();
    let tcp = format!("-iTCP:{port}");
    let text =
        ask(Command::new("lsof").args(["-nP", &tcp, "-sTCP:LISTEN", "-Fpn"])).unwrap_or_default();
    let ours = addr
        .replace("0.0.0.0:", "*:")
        .replace("localhost:", "127.0.0.1:");
    let mut found: Vec<Listener> = Vec::new();
    for line in text.lines() {
        if let Some(pid) = line.strip_prefix('p').and_then(|pid| pid.parse().ok()) {
            found.push(Listener {
                pid,
                program: program_of(pid),
                on_our_address: false,
            });
        } else if let (Some(name), Some(last)) = (line.strip_prefix('n'), found.last_mut()) {
            last.on_our_address |= name == ours;
        }
    }
    found
}

/// The file a process runs: the first text file `lsof` lists for it.
fn program_of(pid: u32) -> Option<PathBuf> {
    let text = ask(Command::new("lsof").args(["-a", "-p", &pid.to_string(), "-d", "txt", "-Fn"]))?;
    text.lines()
        .find_map(|l| l.strip_prefix('n'))
        .map(PathBuf::from)
}

impl Listener {
    fn file_name(&self) -> Option<String> {
        let name = self.program.as_ref()?.file_name()?;
        Some(name.to_string_lossy().into_owned())
    }

    /// Whether the program itself is a Camerata server.
    pub fn is_server(&self) -> bool {
        self.file_name().as_deref() == Some(SERVER_BIN_NAME)
    }

    /// Whether the system tells its program. It does not for a process that is ending.
    pub fn has_a_name(&self) -> bool {
        self.program.is_some()
    }

    /// As the system tells it while the process ends.
    #[cfg(test)]
    pub fn ending(self) -> Self {
        Self {
            program: None,
            ..self
        }
    }

    /// What the screen calls it.
    pub fn name(&self) -> String {
        match self.file_name() {
            Some(name) => format!("{name} (process {})", self.pid),
            None => format!("Process {}", self.pid),
        }
    }

    /// What it has done so far; `None` when the system does not tell.
    pub fn work(&self) -> Option<Work> {
        let pid = self.pid.to_string();
        Some(Work {
            cpu: cpu_time(ask(Command::new("ps").args(["-o", "time=", "-p", &pid]))?.trim())?,
            has_children: ask(Command::new("pgrep").args(["-P", &pid])).is_some(),
        })
    }

    /// Stop it: SIGTERM, so that it ends its running model calls itself, and SIGKILL when it still
    /// listens after a wait. Nothing but a Camerata server on our address, and never this app or a
    /// process above it.
    pub fn stop(&self, addr: &str) {
        let still_there = || listeners(addr).contains(self);
        if !self.is_server() || !self.on_our_address || is_this_app_or_above(self.pid) {
            return;
        }
        for (signal, wait) in [
            ("-TERM", SERVER_STOP_WAIT),
            ("-KILL", Duration::from_secs(2)),
        ] {
            if !still_there() {
                return;
            }
            eprintln!("[camerata-ui] kill {signal} {}", self.name());
            let _ = Command::new("kill")
                .args([signal, &self.pid.to_string()])
                .output();
            let deadline = Instant::now() + wait;
            while still_there() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

impl Work {
    /// Whether nothing went on between `before` and `self`, which lie `apart`: no child process,
    /// such as a model call, and next to no processor time.
    pub fn is_idle_since(&self, before: &Self, apart: Duration) -> bool {
        !self.has_children
            && !before.has_children
            && self.cpu.saturating_sub(before.cpu) <= apart / 100
    }
}

/// `[[days-]hours:]minutes:seconds`, as `ps` writes the processor time.
fn cpu_time(text: &str) -> Option<Duration> {
    let (days, clock) = text.split_once('-').unwrap_or(("0", text));
    let mut seconds = 0.0;
    for part in clock.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>().ok()?;
    }
    Duration::try_from_secs_f64(days.parse::<f64>().ok()? * 86_400.0 + seconds).ok()
}

/// Whether `pid` is this process or one that started it, near or far. Yes when the system does not
/// tell.
fn is_this_app_or_above(pid: u32) -> bool {
    let mut at = std::process::id();
    while at > 1 {
        if at == pid {
            return true;
        }
        let above = ask(Command::new("ps").args(["-o", "ppid=", "-p", &at.to_string()]));
        match above.and_then(|text| text.trim().parse().ok()) {
            Some(parent) => at = parent,
            None => return true,
        }
    }
    pid <= 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_processor_time_is_read_as_both_systems_write_it() {
        let read = |text| cpu_time(text).map(|t| t.as_millis());
        assert_eq!(read("0:00.03"), Some(30));
        assert_eq!(read("12:34.50"), Some(754_500));
        assert_eq!(read("01:02:03"), Some(3_723_000));
        assert_eq!(read("2-00:00:01"), Some(172_801_000));
        assert_eq!(read(""), None);
    }

    #[test]
    fn a_child_process_or_processor_time_is_work() {
        let work = |ms, has_children| Work {
            cpu: Duration::from_millis(ms),
            has_children,
        };
        let minute = Duration::from_secs(60);
        assert!(work(1_100, false).is_idle_since(&work(1_000, false), minute));
        assert!(!work(1_000, true).is_idle_since(&work(1_000, false), minute));
        assert!(!work(1_000, false).is_idle_since(&work(1_000, true), minute));
        assert!(!work(3_000, false).is_idle_since(&work(1_000, false), minute));
    }

    /// Only the file name of the program decides.
    #[test]
    fn a_server_is_known_by_its_program() {
        let run = |program: Option<&str>| Listener {
            pid: 42,
            program: program.map(PathBuf::from),
            on_our_address: true,
        };
        let server = format!("/apps/{SERVER_BIN_NAME}");
        assert!(run(Some(&server)).is_server());
        assert!(!run(Some("/work/camerata-server/node")).is_server());
        assert!(!run(Some("/apps/camerata-server-proxy")).is_server());
        assert!(!run(None).is_server());
        assert_eq!(
            run(Some("/work/camerata-server/node")).name(),
            "node (process 42)"
        );
    }

    #[cfg(unix)]
    #[test]
    fn this_process_and_the_one_above_it_are_never_stopped() {
        assert!(is_this_app_or_above(std::process::id()));
        assert!(is_this_app_or_above(std::os::unix::process::parent_id()));
        let mut child = Command::new("sleep").arg("30").spawn().unwrap();
        assert!(!is_this_app_or_above(child.id()));
        child.kill().unwrap();
        child.wait().unwrap();
    }
}
