//! The test program under another name, for the tests that run it as a Camerata server.
//!
//! macOS checks a program file of this size when it first runs, with a window over whatever the
//! person at the machine does. So there is one copy for each build of the test program and name, and
//! every test uses it. Tests that run together can: the app finds a server by its address and stops
//! it by its process id, and only asks what the file is called.
//!
//! A second hard link does not give a program a name of its own: macOS shows a file under the name
//! it was last opened by, for every process that runs it. A symbolic link shows the copy's name.

#![allow(clippy::unwrap_used)]

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a copy can be called.
const NAMES: [&str; 2] = ["camerata-server", "camerata-server-notes"];
/// A copy that is not whole yet.
const NEW: &str = "new";
/// Locked by every test that uses the copies beside it.
const IN_USE: &str = "in-use";

/// This test program as `name`. It stays until the copies of a later build replace it.
pub(crate) fn named(name: &str) -> PathBuf {
    let program = std::env::current_exe().unwrap();
    let root = program.parent().unwrap().join("camerata-ui-test-programs");
    let (copy, in_use) = copy_in(&root, &program, name);
    // For as long as this process runs.
    std::mem::forget(in_use);
    copy
}

/// The copy of `program` as `name` under `root`, made when it is not there yet. No later build
/// removes it while the second value lives.
fn copy_in(root: &Path, program: &Path, name: &str) -> (PathBuf, File) {
    assert!(NAMES.contains(&name), "{name} would never be removed");
    let changed = program.metadata().unwrap().modified().unwrap();
    let changed = changed.duration_since(std::time::UNIX_EPOCH).unwrap();
    let file = program.file_name().unwrap().to_string_lossy();
    let dir = root.join(format!("{file}-{}", changed.as_nanos()));
    std::fs::create_dir_all(root).unwrap();
    // One at a time, over all test processes. The system lets go of it with the process.
    let turn = File::create(root.join("lock")).unwrap();
    turn.lock().unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    let in_use = File::create(dir.join(IN_USE)).unwrap();
    in_use.lock_shared().unwrap();
    let copy = dir.join(name);
    if !copy.exists() {
        std::fs::copy(program, dir.join(NEW)).unwrap();
        std::fs::rename(dir.join(NEW), &copy).unwrap();
        remove_others(root, &dir);
    }
    (copy, in_use)
}

/// Remove the copies of other builds that nothing uses: the files this module makes, and nothing
/// else that may lie there.
fn remove_others(root: &Path, ours: &Path) {
    for other in std::fs::read_dir(root).unwrap().flatten() {
        let other = other.path();
        let Ok(in_use) = File::open(other.join(IN_USE)) else {
            continue;
        };
        if other == ours || matches!(in_use.try_lock(), Err(TryLockError::WouldBlock)) {
            continue;
        }
        let files = NAMES.map(|name| other.join(name));
        if files.iter().any(|file| file.exists() && is_open(file)) {
            continue;
        }
        for file in files.iter().chain([&other.join(NEW), &other.join(IN_USE)]) {
            let _ = std::fs::remove_file(file);
        }
        let _ = std::fs::remove_dir(&other);
    }
}

/// Whether a process runs `file` or has it open. Yes when the system does not tell.
fn is_open(file: &Path) -> bool {
    let answer = Command::new("lsof").arg("-t").arg("--").arg(file).output();
    answer.map_or(true, |a| !a.stdout.is_empty() || !a.stderr.is_empty())
}

#[test]
fn a_build_has_one_copy_however_many_tests_ask_at_once() {
    use std::os::unix::fs::MetadataExt;
    let dir = tempfile::tempdir().unwrap();
    let (root, program) = (dir.path().join("copies"), dir.path().join("tests-1a2b"));
    std::fs::write(&program, "one").unwrap();
    let files = std::thread::scope(|threads| {
        let ask = || {
            let (copy, _in_use) = copy_in(&root, &program, NAMES[0]);
            assert_eq!(std::fs::read(&copy).unwrap(), b"one", "a whole file");
            (copy.metadata().unwrap().ino(), copy)
        };
        let asked: Vec<_> = (0..8).map(|_| threads.spawn(ask)).collect();
        asked
            .into_iter()
            .map(|t| t.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(files.iter().all(|file| *file == files[0]), "{files:?}");
}

#[test]
fn a_new_build_removes_the_copies_nothing_uses() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("copies");
    let copy_of = |build: &str| {
        let program = dir.path().join(build);
        std::fs::write(&program, build).unwrap();
        copy_in(&root, &program, NAMES[0])
    };
    let (old, _) = copy_of("old");
    let (used, _in_use) = copy_of("used");
    assert!(!old.parent().unwrap().exists(), "nothing used it");

    let (runs, _) = copy_of("runs");
    let _open = File::open(&runs).unwrap();
    let (with_more, _) = copy_of("with-more");
    let not_ours = with_more.with_file_name("notes.txt");
    std::fs::write(&not_ours, "").unwrap();
    let (new, _) = copy_of("new");
    assert!(used.exists(), "a test uses it");
    assert!(runs.exists(), "a process has it open");
    assert!(
        !with_more.exists() && not_ours.exists(),
        "only what is ours"
    );
    assert!(new.exists());
}
