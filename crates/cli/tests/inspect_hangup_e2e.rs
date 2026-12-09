#![allow(clippy::unwrap_used)]
//! SIGHUP to a real process (#851, PR 918 round 2).
//!
//! - A run started with SIGHUP ignored (`nohup` or a shell's `trap '' HUP`) keeps it ignored: the
//!   stop listener does not take SIGHUP over, so closing the terminal does not stop the run.
//! - A closed terminal does not end the stop early. Once the terminal is gone a write to it fails
//!   with EIO and `eprintln!` panics on that. On the first SIGHUP each standard stream that was a
//!   terminal is pointed at `/dev/null`, so a run that keeps printing still cancels its live
//!   batches, writes its stop note and exits 129.
//!
//! The child is this test binary, run again with an environment variable naming its role.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use camerata::inspect_cmd::operator_stop::{run_stoppable, spawn_stop_listener};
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

/// The child's half. `once`: set the listener up, say so, then exit 3 on the first stop (0 if
/// none came within a minute). `printing`: a run holding two live batches whose pipeline thread
/// never yields again and prints a progress line to stderr every 20 ms once the parent has
/// closed the terminal or sent its signal (the marker file says so), as a run printing its
/// progress would.
#[test]
fn hangup_child() {
    let Ok(role) = std::env::var(CHILD) else {
        return;
    };
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        let stop = spawn_stop_listener();
        if role == "once" {
            say_ready();
            tokio::select! {
                _ = stop => std::process::exit(3),
                () = tokio::time::sleep(Duration::from_secs(60)) => {}
            }
            return;
        }
        let dir = PathBuf::from(std::env::var(DIR).unwrap());
        eprintln!("the terminal works");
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
                    eprintln!("camerata inspect: still working");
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

/// This test binary run again as the child `role`, through `sh` when `ignore_hangup` (the shell's
/// `trap '' HUP` sets SIGHUP to ignored, which `exec` keeps, as `nohup` does), with `stderr`.
/// Returns once the child said READY.
fn child(role: &str, ignore_hangup: bool, dir: &Path, stderr: Stdio) -> Child {
    let exe = std::env::current_exe().unwrap();
    let args = [
        "--exact",
        "hangup_child",
        "--nocapture",
        "--test-threads",
        "1",
    ];
    let mut cmd = if ignore_hangup {
        let mut sh = Command::new("sh");
        sh.args(["-c", "trap '' HUP; exec \"$0\" \"$@\""])
            .arg(&exe)
            .args(args);
        sh
    } else {
        let mut direct = camerata_test_env::offline_command(&exe);
        direct.args(args);
        direct
    };
    let mut c = cmd
        .env(CHILD, role)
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

/// Must-fix 1: a run started under `nohup` (SIGHUP ignored at start) is not stopped by a SIGHUP;
/// a SIGTERM still stops it. Before the fix the listener took SIGHUP over and the SIGHUP stopped
/// the run.
#[test]
fn a_sighup_ignored_at_start_stays_ignored_and_a_sigterm_still_stops_the_run() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut c = child("once", true, dir.path(), Stdio::null());
    signal(&c, "-HUP");
    let after_hup = exit_within(&mut c, Duration::from_secs(2));
    if after_hup.is_some() {
        kill_child(&mut c);
    }
    assert_eq!(
        after_hup, None,
        "a SIGHUP ignored at start (nohup) must not stop the run"
    );
    signal(&c, "-TERM");
    let status = exit_within(&mut c, Duration::from_secs(10));
    if status.is_none() {
        kill_child(&mut c);
    }
    assert_eq!(
        status.and_then(|s| s.code()),
        Some(3),
        "the SIGTERM stopped the run: {status:?}"
    );
}

/// A pseudo terminal pair: the master side and the slave side opened for the child's stderr.
fn terminal() -> (rustix::fd::OwnedFd, std::fs::File) {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use std::os::unix::fs::OpenOptionsExt;
    // CLOEXEC: a master the child inherited would keep the terminal open.
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC).unwrap();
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
    let mut c = child("printing", false, dir.path(), Stdio::from(slave));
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

/// Only a SIGHUP moves the terminal: after a SIGTERM the terminal is still there, so what the run
/// prints next still reaches it (found by cargo-mutants on `Signals::next`).
#[test]
fn a_sigterm_leaves_the_terminal_where_it_was() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (master, slave) = terminal();
    let mut c = child("printing", false, dir.path(), Stdio::from(slave));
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
