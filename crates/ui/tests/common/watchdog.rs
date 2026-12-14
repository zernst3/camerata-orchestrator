//! Nothing a browser test starts outlives it (#775): the click-through stacks and the visual gate's
//! screenshot Chromes both use this. A process is killed on drop, which runs on a panic too; the
//! watchdog kills it when the test process itself is killed before any drop can run (a stopped
//! gate, a runner's timeout, Ctrl-C, `kill -9`).

use std::path::Path;
use std::process::{Child, Command, Stdio};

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
    use std::os::unix::process::CommandExt;
    let pids: Vec<String> = pids.iter().map(u32::to_string).collect();
    let script = format!(
        "while kill -0 {parent} 2>/dev/null; do sleep 1; done; kill -9 {pids} 2>/dev/null; \
         pkill -9 -f -- \"(--user-data-dir=|--data-dir )$1(/| |$)\"; \
         for _ in 1 2 3 4 5 6 7 8 9 10; do rm -rf -- \"$1\"; [ -e \"$1\" ] || break; sleep 1; done",
        pids = pids.join(" ")
    );
    let child = Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg(name)
        .arg(profile)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .expect("the watchdog starts");
    Killed(child)
}
