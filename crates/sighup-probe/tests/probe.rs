#![allow(clippy::unwrap_used)]
//! The read against real processes: this test binary run again, its SIGHUP set by how it is
//! started, printing what the probe read.
#![cfg(unix)]

use std::process::{Command, Stdio};

const CHILD: &str = "CAMERATA_SIGHUP_PROBE_CHILD";

/// The child's half: print what the probe reads.
#[test]
fn probe_child() {
    if std::env::var_os(CHILD).is_none() {
        return;
    }
    println!("READ {:?}", camerata_sighup_probe::sighup_ignored());
}

/// What the child read when started by `program` with `args` ahead of this test binary.
fn read_by(program: &str, args: &[&str]) -> String {
    let exe = std::env::current_exe().unwrap();
    let out = Command::new(program)
        .args(args)
        .arg(&exe)
        .args([
            "--exact",
            "probe_child",
            "--nocapture",
            "--test-threads",
            "1",
        ])
        .env(CHILD, "1")
        .env("CAMERATA_OFFLINE", "1")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    // The harness prints "test probe_child ... " ahead of the child's own line.
    text.split_once("READ ")
        .and_then(|(_, rest)| rest.split_whitespace().next())
        .unwrap_or_else(|| panic!("the child printed what it read: {text:?}"))
        .to_string()
}

const VIA_SH: &str = "exec \"$0\" \"$@\"";

#[test]
fn sighup_trapped_away_reads_as_ignored() {
    assert_eq!(
        read_by("sh", &["-c", &format!("trap '' HUP; {VIA_SH}")]),
        "Some(true)"
    );
}

#[test]
fn sighup_under_nohup_reads_as_ignored() {
    assert_eq!(read_by("nohup", &[]), "Some(true)");
}

#[test]
fn sighup_at_its_default_reads_as_not_ignored() {
    assert_eq!(
        read_by("sh", &["-c", &format!("trap - HUP; {VIA_SH}")]),
        "Some(false)"
    );
}

/// The read installs nothing: two reads in a row agree, and the second is not "ignored" because
/// of the first.
#[test]
fn the_read_installs_nothing() {
    if std::env::var_os(CHILD).is_some() {
        return;
    }
    let first = camerata_sighup_probe::sighup_ignored();
    assert!(first.is_some(), "the read works on Unix");
    assert_eq!(camerata_sighup_probe::sighup_ignored(), first);
}
