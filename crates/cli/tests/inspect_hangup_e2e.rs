#![allow(clippy::unwrap_used)]
//! SIGHUP to a real process (#851, PR 918 rounds 2 and 3).
//!
//! - A run started with SIGHUP ignored (`nohup` or a shell's `trap '' HUP`) keeps it ignored: the
//!   stop listener does not take SIGHUP over, so closing the terminal and a SIGHUP do not stop the
//!   run, and a SIGTERM still does.
//! - A closed terminal does not end the stop early. Once the terminal is gone a write to it fails
//!   with EIO and `eprintln!` panics on that. On the first SIGHUP each standard stream that was a
//!   terminal is pointed at `/dev/null`, so a run that keeps printing still cancels its live
//!   batches, writes its stop note and exits 129.
//! - The command line prints through `camerata::errln!` (#944), which drops a failed write, so a
//!   print into the closed terminal before any SIGHUP is heard (or with SIGHUP ignored) never
//!   panics either. The child prints through it, as the run's progress lines do.
//!
//! The child is this test binary, run again with an environment variable naming its role.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use camerata::inspect_cmd::operator_stop::{run_stoppable, spawn_stop_listener, STOP_EXIT_WINDOW};
use camerata::inspect_cmd::{InspectError, InspectOutcome};
use camerata_server::ai_audit::BatchApi;
use camerata_server::llm::{
    BatchItem, BatchResultRow, BatchStatus, CacheTtl, LlmPort, LlmRequest, LlmResponse,
};
use camerata_server::operator_stop::RunControl;

const CHILD: &str = "CAMERATA_HANGUP_CHILD";
const DIR: &str = "CAMERATA_HANGUP_DIR";
/// The live batches the `printing` child's run holds.
const LIVE: [&str; 2] = ["msgbatch_live_0", "msgbatch_live_1"];

/// A stand-in provider whose batches stay live until canceled; every cancel answers.
struct Provider;

#[async_trait::async_trait]
impl LlmPort for Provider {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("the stand-in provider sends nothing")
    }
    async fn complete_streaming(
        &self,
        _req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        anyhow::bail!("the stand-in provider sends nothing")
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[async_trait::async_trait]
impl BatchApi for Provider {
    fn has_api_key(&self) -> bool {
        true
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, _req: &LlmRequest, _model: &str) -> Option<u64> {
        None
    }
    async fn submit(&self, _items: Vec<BatchItem>) -> anyhow::Result<String> {
        anyhow::bail!("the stand-in provider takes no new batch")
    }
    async fn poll(&self, _batch_id: &str) -> anyhow::Result<BatchStatus> {
        anyhow::bail!("not polled here")
    }
    async fn fetch(&self, _batch_id: &str, _ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        anyhow::bail!("not fetched here")
    }
    async fn cancel_batch(&self, _batch_id: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

/// The child's half (its role is `printing`): a run holding two live batches whose pipeline thread
/// never yields again and prints a progress line to stderr every 20 ms once the parent has closed
/// the terminal or sent its signal (the marker file says so), as a run printing its progress
/// would. Without the marker it prints nothing more.
#[test]
fn hangup_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let stop = spawn_stop_listener();
        let dir = PathBuf::from(std::env::var(DIR).unwrap());
        camerata::errln!("the terminal works");
        let _ = run_stoppable(stop, |control: Arc<RunControl>| async move {
            control.set_ledger_file(dir.join("run.ledger.json"));
            for id in LIVE {
                control.note_batch_submitted(id, Arc::new(Provider));
            }
            say_ready();
            let closed = dir.join("terminal-closed");
            // The pipeline's thread never yields again; only the forced exit ends the run.
            while !dir.join("never").exists() {
                if closed.exists() {
                    camerata::errln!("camerata inspect: still working");
                    // Past a print into the closed terminal: the parent's event to go on.
                    let _ = std::fs::write(dir.join("printed-after-close"), b"");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            std::future::pending::<Result<InspectOutcome, InspectError>>().await
        })
        .await;
    });
    // Reaching here means no signal was handled.
    std::process::exit(0);
}

fn say_ready() {
    println!("READY");
    std::io::stdout().flush().unwrap();
}

/// How the child is started.
#[derive(Clone, Copy, Debug)]
enum Launch {
    /// Directly, SIGHUP at its default.
    Direct,
    /// Through `sh -c "trap '' HUP; exec ..."`: the shell sets SIGHUP to ignored and `exec` keeps
    /// that.
    Trap,
    /// Under `nohup`, which sets SIGHUP to ignored and points a terminal stderr at stdout.
    Nohup,
}

/// This test binary run again as the `printing` child, started as `launch`, with `stderr`.
/// Returns once the child said READY.
fn child(launch: Launch, dir: &Path, stderr: Stdio) -> Child {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact",
        "hangup_child",
        "--nocapture",
        "--test-threads",
        "1",
    ];
    let mut cmd = match launch {
        Launch::Direct => {
            let mut direct = camerata_test_env::offline_command(&exe);
            direct.args(args);
            direct
        }
        Launch::Trap => {
            let mut sh = Command::new("sh");
            sh.args(["-c", "trap '' HUP; exec \"$0\" \"$@\""])
                .arg(&exe)
                .args(args);
            sh
        }
        Launch::Nohup => {
            let mut nohup = Command::new("nohup");
            nohup.arg(&exe).args(args);
            nohup
        }
    };
    let mut c = cmd
        .env(CHILD, "printing")
        .env(DIR, dir)
        .env("CAMERATA_OFFLINE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(stderr)
        .spawn()
        .unwrap();
    drop(cmd);
    let out = c.stdout.take().unwrap();
    let mut lines = BufReader::new(out).lines();
    loop {
        let line = lines.next().expect("the child said READY").unwrap();
        if line.contains("READY") {
            break;
        }
    }
    // Keep reading what the child prints (under `nohup` its stderr comes here too), so a full
    // pipe never blocks it.
    std::thread::spawn(move || lines.for_each(drop));
    c
}

fn signal(c: &Child, which: &str) {
    let ok = Command::new("kill")
        .args([which, &c.id().to_string()])
        .status()
        .unwrap()
        .success();
    assert!(ok, "kill {which}");
}

/// The child's exit status, waiting at most `limit`; `None` (and the child left running) if it
/// had not exited by then.
fn exit_within(c: &mut Child, limit: Duration) -> Option<std::process::ExitStatus> {
    let end = Instant::now() + limit;
    while Instant::now() < end {
        if let Some(status) = c.try_wait().unwrap() {
            return Some(status);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

fn kill_child(c: &mut Child) {
    let _ = c.kill();
    let _ = c.wait();
}

/// A pseudo terminal pair: the master side and the slave side opened for the child's stderr.
fn terminal() -> (rustix::fd::OwnedFd, std::fs::File) {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use std::os::unix::fs::OpenOptionsExt;
    // Close-on-exec: a master the child inherited would keep the terminal open. rustix takes the
    // flag in `openpt` only where the kernel does (Linux, FreeBSD, NetBSD); elsewhere (macOS) it
    // is set right after the open. nextest runs each test in a process of its own, so no other
    // test spawns a child in between.
    #[cfg(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "netbsd"
    ))]
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
    #[cfg(not(any(
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd",
        target_os = "netbsd"
    )))]
    let master = {
        let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        rustix::io::fcntl_setfd(&master, rustix::io::FdFlags::CLOEXEC).unwrap();
        master
    };
    grantpt(&master).unwrap();
    unlockpt(&master).unwrap();
    let name = ptsname(&master, Vec::new()).unwrap();
    let slave = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .custom_flags(rustix::fs::OFlags::NOCTTY.bits() as i32)
        .open(name.to_str().unwrap())
        .unwrap();
    (master, slave)
}

/// Round 3: a run started with SIGHUP ignored keeps going when its terminal closes and a SIGHUP
/// comes; a SIGTERM still stops it, cancelling both live batches. `print_after_close` makes the
/// run print once the terminal is gone.
fn outlives_its_closed_terminal(launch: Launch, print_after_close: bool) {
    let dir = tempfile::tempdir().unwrap();
    let (master, slave) = terminal();
    let mut c = child(launch, dir.path(), Stdio::from(slave));
    // The terminal closes: with the master gone the kernel hangs the slave up.
    drop(master);
    signal(&c, "-HUP");
    if print_after_close {
        std::fs::write(dir.path().join("terminal-closed"), b"").unwrap();
    }
    // A stop the SIGHUP started ends the process within the stop's exit window, at the latest
    // through its forced exit (this run's pipeline never yields, so only that ends it). Waiting
    // out the whole window tells a run that kept going from one still stopping.
    let after_hup = exit_within(&mut c, STOP_EXIT_WINDOW + Duration::from_secs(2));
    let (json, _md) =
        camerata_server::failure_report::paths_next_to(&dir.path().join("run.ledger.json"));
    let stopped = after_hup.is_some() || json.exists();
    if stopped {
        kill_child(&mut c);
    }
    assert_ne!(
        after_hup.and_then(|s| s.code()),
        Some(101),
        "a print into the closed terminal panicked ({launch:?}, #944)"
    );
    assert!(
        !stopped,
        "a run started with SIGHUP ignored ({launch:?}) keeps going after its terminal closed: \
         exit {after_hup:?}, stop note written: {}",
        json.exists()
    );
    signal(&c, "-TERM");
    let status = exit_within(&mut c, Duration::from_secs(25));
    if status.is_none() {
        kill_child(&mut c);
    }
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(143),
        "the SIGTERM stopped the run: {status:?}"
    );
    let note = std::fs::read_to_string(&json)
        .unwrap_or_else(|e| panic!("the stop note was written at {}: {e}", json.display()));
    for id in LIVE {
        assert!(note.contains(id), "the stop note lists {id}: {note}");
    }
}

/// `nohup` sets SIGHUP to ignored and points the terminal stderr at stdout, so the run may print
/// after the terminal closed.
#[test]
fn a_run_started_under_nohup_outlives_its_closed_terminal() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    outlives_its_closed_terminal(Launch::Nohup, true);
}

/// A shell's `trap '' HUP` sets SIGHUP to ignored and leaves stderr on the terminal. With no
/// SIGHUP heard nothing points the dead terminal at `/dev/null`, so every print after the close
/// fails with EIO; the run prints on regardless (#944, from PR 918 round 3), keeps going, and on a
/// later SIGTERM cancels its live batches and writes its stop note, never exiting 101.
#[test]
fn a_run_started_under_trap_hup_outlives_its_closed_terminal() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    outlives_its_closed_terminal(Launch::Trap, true);
}

/// Must-fix 2: the run's stderr is a terminal that is then closed (its master side goes away, so
/// every write to it fails with EIO) and a SIGHUP comes while the run keeps printing. The run
/// still cancels both live batches, writes the stop note naming them and exits 129. Before the fix
/// the first progress line after the hang-up panicked and the process exited 101 with no note.
#[test]
fn a_closed_terminal_does_not_end_the_stop_before_the_cancels_and_the_note() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (master, slave) = terminal();
    let mut c = child(Launch::Direct, dir.path(), Stdio::from(slave));
    // The terminal closes: with the master gone the kernel hangs the slave up.
    drop(master);
    signal(&c, "-HUP");
    // Give the listener time to hear the SIGHUP before the run prints into the closed terminal.
    std::thread::sleep(Duration::from_secs(1));
    std::fs::write(dir.path().join("terminal-closed"), b"").unwrap();
    let status = exit_within(&mut c, Duration::from_secs(25));
    if status.is_none() {
        kill_child(&mut c);
    }
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(129),
        "the stop ended the run with SIGHUP's code: {status:?}"
    );
    let (json, _md) =
        camerata_server::failure_report::paths_next_to(&dir.path().join("run.ledger.json"));
    let note: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&json)
            .unwrap_or_else(|e| panic!("the stop note was written at {}: {e}", json.display())),
    )
    .unwrap();
    let text = note.to_string();
    for id in LIVE {
        assert!(text.contains(id), "the stop note lists {id}: {note}");
    }
    assert!(
        text.contains("SIGHUP"),
        "the stop note names SIGHUP: {note}"
    );
}

/// #944, review round 1: the issue's first case. The terminal closes and the run prints into it
/// before any SIGHUP is heard (here no SIGHUP comes until the run has printed: the slave is opened
/// `NOCTTY`, so the kernel sends none of its own), so nothing has moved the streams to
/// `/dev/null` yet and every write fails with EIO. The run goes on; the SIGHUP that follows still
/// cancels both live batches, writes the stop note naming them and SIGHUP, and exits 129. Before
/// the fix that first print panicked and the process exited 101 with no note.
#[test]
fn a_print_into_the_closed_terminal_before_the_sighup_is_heard_still_ends_129() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (master, slave) = terminal();
    let mut c = child(Launch::Direct, dir.path(), Stdio::from(slave));
    // The terminal closes: with the master gone the kernel hangs the slave up.
    drop(master);
    std::fs::write(dir.path().join("terminal-closed"), b"").unwrap();
    // Wait for the event, not a time: the child has printed into the closed terminal (it says so
    // with a file after the print), or it has died trying.
    let printed = dir.path().join("printed-after-close");
    let mut died = None;
    while !printed.exists() {
        if let Some(status) = c.try_wait().unwrap() {
            died = Some(status);
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        died, None,
        "a print into the closed terminal before any SIGHUP ended the run"
    );
    signal(&c, "-HUP");
    let status = exit_within(&mut c, Duration::from_secs(25));
    if status.is_none() {
        kill_child(&mut c);
    }
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(129),
        "the SIGHUP after the print ended the run with SIGHUP's code: {status:?}"
    );
    let (json, _md) =
        camerata_server::failure_report::paths_next_to(&dir.path().join("run.ledger.json"));
    let note = std::fs::read_to_string(&json)
        .unwrap_or_else(|e| panic!("the stop note was written at {}: {e}", json.display()));
    for id in LIVE {
        assert!(note.contains(id), "the stop note lists {id}: {note}");
    }
    assert!(
        note.contains("SIGHUP"),
        "the stop note names SIGHUP: {note}"
    );
}

/// Only a SIGHUP moves the terminal: after a SIGTERM the terminal is still there, so what the run
/// prints next still reaches it (found by cargo-mutants on `Signals::next`).
#[test]
fn a_sigterm_leaves_the_terminal_where_it_was() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (master, slave) = terminal();
    let mut c = child(Launch::Direct, dir.path(), Stdio::from(slave));
    // Read the terminal until the child is gone (the read then fails).
    let reader = std::thread::spawn(move || {
        use std::io::Read;
        let mut master = std::fs::File::from(master);
        let mut seen = Vec::new();
        let mut buf = [0u8; 4096];
        while let Ok(n) = master.read(&mut buf) {
            if n == 0 {
                break;
            }
            seen.extend_from_slice(&buf[..n]);
        }
        String::from_utf8_lossy(&seen).into_owned()
    });
    signal(&c, "-TERM");
    std::thread::sleep(Duration::from_secs(1));
    std::fs::write(dir.path().join("terminal-closed"), b"").unwrap();
    let status = exit_within(&mut c, Duration::from_secs(25));
    if status.is_none() {
        kill_child(&mut c);
    }
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(143),
        "the SIGTERM stop ended the run: {status:?}"
    );
    let seen = reader.join().unwrap();
    assert!(
        seen.contains("camerata inspect: still working"),
        "what the run printed after the SIGTERM reached the terminal: {seen:?}"
    );
}
