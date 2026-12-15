//! Nothing a browser test starts outlives it (#775): the click-through stacks and the visual gate's
//! screenshot Chromes both use this. A process is killed on drop, which runs on a panic too; the
//! watchdog kills it when the test process itself is killed before any drop can run (a stopped
//! gate, a runner's timeout, Ctrl-C, `kill -9`).

use std::path::Path;
use std::process::{Child, Command, Stdio};

/// Send `kill -9` to the process `pid` with the shell's own `kill` (a minimal container has no
/// `kill` program, only the shell's). A process that is not there is not an error.
pub(crate) fn kill_9(pid: u32) {
    // not a Camerata binary: the shell.
    let _ = Command::new("/bin/sh")
        .args(["-c", "kill -9 \"$1\" 2>/dev/null", "kill-9"])
        .arg(pid.to_string())
        .status();
}

/// A process killed (and reaped) on drop.
pub(crate) struct Killed(pub(crate) Child);

impl Drop for Killed {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A shell that outlives this process only to kill what it started: it waits while this process
/// is alive, then kills `pids` and every process started with `profile` (Chrome's helpers carry
/// its profile folder on their command line; the seed command carries it as its data folder), then
/// removes the profile folder, again until it is gone, since a process that was writing into it
/// when the owner died can make a file in it after one removal. It runs in its own
/// process group, so a Ctrl-C or a test runner's kill of this process's group does not take it
/// down first. In the normal case the owner's drop stops every process itself and then drops this
/// shell, which has done nothing. `name` is the shell's name in a process listing.
///
/// The processes are matched on `--user-data-dir=<profile>` or `--data-dir <profile>` followed by
/// the end of the argument or a `/` (Chrome is started with a folder inside `profile`, or
/// `profile` itself), so a folder whose name only begins with `profile`'s (run 123 and run 1234)
/// is never touched.
pub(crate) fn watchdog(name: &str, pids: &[u32], profile: &Path) -> Killed {
    watchdog_for(std::process::id(), name, pids, profile)
}

/// [`watchdog`] for the process `parent` (a test of the watchdog stands another process in for
/// the test process).
pub(crate) fn watchdog_for(parent: u32, name: &str, pids: &[u32], profile: &Path) -> Killed {
    spawn_watchdog(parent, name, pids, profile, None)
}

/// The shell script of a watchdog: wait for `parent`, kill `pids`, kill what uses the folder `$1`
/// (with `pkill`, or by reading `/proc` where `pkill` is not installed, as in a minimal
/// container), then remove `$1` until it is gone.
fn watchdog_script(parent: u32, pids: &[u32]) -> String {
    let pids: Vec<String> = pids.iter().map(u32::to_string).collect();
    // What uses the folder: `--user-data-dir=<folder>` or `--data-dir <folder>`, then the end or
    // a `/` or a space. The shell's own command line holds the folder only after its name, never
    // after one of these flags, so it does not match itself.
    format!(
        "while kill -0 {parent} 2>/dev/null; do sleep 1; done; kill -9 {pids} 2>/dev/null; \
         if command -v pkill >/dev/null 2>&1; then \
         pkill -9 -f -- \"(--user-data-dir=|--data-dir )$1(/| |$)\"; \
         else for d in /proc/[0-9]*; do p=${{d#/proc/}}; [ \"$p\" = \"$$\" ] && continue; \
         if tr '\\0' ' ' < \"$d/cmdline\" 2>/dev/null | \
         grep -Eq -- \"(--user-data-dir=|--data-dir )$1(/| |$)\"; then kill -9 \"$p\" 2>/dev/null; fi; \
         done; fi; \
         for _ in 1 2 3 4 5 6 7 8 9 10; do rm -rf -- \"$1\"; [ -e \"$1\" ] || break; sleep 1; done",
        pids = pids.join(" ")
    )
}

/// [`watchdog_for`], with the `PATH` the shell runs with when given (a test of the shell without
/// `pkill` gives one without it).
pub(crate) fn spawn_watchdog(
    parent: u32,
    name: &str,
    pids: &[u32],
    profile: &Path,
    path: Option<&std::ffi::OsStr>,
) -> Killed {
    use std::os::unix::process::CommandExt;
    let script = watchdog_script(parent, pids);
    let mut command = Command::new("/bin/sh");
    command
        .arg("-c")
        .arg(script)
        .arg(name)
        .arg(profile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    if let Some(path) = path {
        command.env("PATH", path);
    }
    let child = command.spawn().expect("the watchdog starts");
    Killed(child)
}
