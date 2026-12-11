#![allow(clippy::unwrap_used)]
//! The command line's prints never panic (#944).
//!
//! `println!` and `eprintln!` panic when the write fails: EIO once the terminal is gone, EPIPE
//! once the reader of a pipe went away. The command line's run paths print through
//! `camerata::outln!`, `camerata::out!` and `camerata::errln!`, which drop a failed write. Here a
//! child prints through them into a terminal whose other side was closed and into pipes whose
//! readers are gone, and must go on to exit 0 (a panic would end it with 101).
//!
//! The child is this test binary, run again with an environment variable naming its role.
#![cfg(unix)]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};

const CHILD: &str = "CAMERATA_PRINT_CHILD";
const DIR: &str = "CAMERATA_PRINT_DIR";

/// The child's half: say READY, wait for the parent to break the streams (its line on stdin), then
/// print through every helper on both streams, note that it got past the prints and exit 0.
#[test]
fn print_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    let dir = PathBuf::from(std::env::var(DIR).unwrap());
    camerata::outln!("READY");
    camerata::errln!("READY");
    let mut go = String::new();
    std::io::stdin().read_line(&mut go).unwrap();
    for n in 0..20 {
        camerata::outln!("camerata inspect: progress line {n}");
        camerata::out!("camerata inspect: part {n} of 20\n");
        camerata::outln!();
        camerata::errln!("camerata inspect: still working ({n})");
        camerata::errln!();
    }
    std::fs::write(dir.join("printed"), b"").unwrap();
    std::process::exit(0);
}

/// This test binary run again as the print child, with `stdout` and `stderr`.
fn child(dir: &Path, stdout: Stdio, stderr: Stdio) -> Child {
    let exe = std::env::current_exe().unwrap();
    let mut cmd = camerata_test_env::offline_command(&exe);
    cmd.args([
        "--exact",
        "print_child",
        "--nocapture",
        "--test-threads",
        "1",
    ])
    .env(CHILD, "1")
    .env(DIR, dir)
    .stdin(Stdio::piped())
    .stdout(stdout)
    .stderr(stderr);
    cmd.spawn().unwrap()
}

/// Read `from` until a line holds READY.
fn wait_ready(from: impl Read) {
    let mut lines = BufReader::new(from).lines();
    loop {
        let line = lines.next().expect("the child said READY").unwrap();
        if line.contains("READY") {
            return;
        }
    }
}

/// Tell the child to print (the streams are broken by now) and return how it ended.
fn print_and_end(mut c: Child) -> std::process::ExitStatus {
    let mut stdin = c.stdin.take().unwrap();
    stdin.write_all(b"go\n").unwrap();
    drop(stdin);
    c.wait().unwrap()
}

/// A pseudo terminal pair: the master side and the slave side for the child's streams.
fn terminal() -> (rustix::fd::OwnedFd, std::fs::File) {
    use rustix::pty::{grantpt, openpt, ptsname, unlockpt, OpenptFlags};
    use std::os::unix::fs::OpenOptionsExt;
    // Close-on-exec, so the child does not inherit the master and keep the terminal open (see
    // `inspect_hangup_e2e.rs`).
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

/// Both streams on a terminal that is then closed: every write fails with EIO. The child prints
/// on and exits 0, not 101.
#[test]
fn a_print_to_a_closed_terminal_does_not_panic() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (master, slave) = terminal();
    let c = child(
        dir.path(),
        Stdio::from(slave.try_clone().unwrap()),
        Stdio::from(slave),
    );
    let mut master = std::fs::File::from(master);
    let mut seen = Vec::new();
    let mut buf = [0u8; 4096];
    while !String::from_utf8_lossy(&seen).contains("READY") {
        let n = master.read(&mut buf).unwrap();
        assert!(n > 0, "the child said READY on its terminal");
        seen.extend_from_slice(&buf[..n]);
    }
    // The terminal closes: with the master gone the kernel hangs the slave up.
    drop(master);
    let status = print_and_end(c);
    assert_eq!(
        status.code(),
        Some(0),
        "printing into a closed terminal did not end the process: {status:?}"
    );
    assert!(
        dir.path().join("printed").exists(),
        "the child got past every print"
    );
}

/// Both streams on pipes whose readers are gone: every write fails with EPIPE (Rust ignores
/// SIGPIPE). The child prints on and exits 0, not 101.
#[test]
fn a_print_to_a_closed_pipe_does_not_panic() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut c = child(dir.path(), Stdio::piped(), Stdio::piped());
    let stdout = c.stdout.take().unwrap();
    let stderr = c.stderr.take().unwrap();
    wait_ready(stdout);
    drop(stderr);
    let status = print_and_end(c);
    assert_eq!(
        status.code(),
        Some(0),
        "printing into closed pipes did not end the process: {status:?}"
    );
    assert!(
        dir.path().join("printed").exists(),
        "the child got past every print"
    );
}
