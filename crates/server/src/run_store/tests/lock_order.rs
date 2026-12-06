//! The order of the run lock (#644): a record is read only once its lock is held, and a lock is
//! let go without a moment in which a live holder reads as none. Every interleaving is put at an
//! exact point of the protocol by the store's test hook ([`super::set_lock_hook`]) or by a second
//! process that reports when it holds the lock: nothing here races a sleep.

use std::cell::RefCell;
use std::io::BufRead;
use std::rc::Rc;

use super::*;

/// Another worker's whole session on the run in `dir`, as it reaches the disk: it takes the lock,
/// changes the record with `change` and lets the lock go.
fn another_worker_writes(dir: &Path, change: impl FnOnce(&mut RunRecord)) {
    let lock = RunLock::acquire(dir).expect("the other worker takes the free lock");
    let mut record = load_record(dir).unwrap();
    change(&mut record);
    write_atomic(
        &dir.join("run.json"),
        &serde_json::to_vec_pretty(&record).unwrap(),
    )
    .unwrap();
    drop(lock);
}

const OTHER_NOTE: &str = "written by the other worker";

/// Run `hook` once, at the first [`LockPoint::BeforeTake`] on this thread.
fn once_before_take(hook: impl FnOnce(&Path) + 'static) -> LockHookGuard {
    let mut hook = Some(hook);
    set_lock_hook(Box::new(move |point, dir| {
        if point == LockPoint::BeforeTake {
            if let Some(hook) = hook.take() {
                hook(dir);
            }
        }
    }))
}

fn a_saved_run() -> (
    tempfile::TempDir,
    camerata_test_env::EnvGuard,
    tempfile::TempDir,
    String,
) {
    let (s, g) = state_dir();
    let repo = git_repo();
    let id = new_run(&repo).run_id();
    (s, g, repo, id)
}

/// A worker that finishes its write between this process's decision to open the run and its
/// lock is not missed: the record is read under the lock, so the opened run carries the write and
/// the opened run's first save does not put the older record back over it.
#[test]
#[serial_test::serial(process_env)]
fn a_write_that_lands_before_the_lock_is_taken_is_not_missed_by_open() {
    let (_s, _g, _repo, id) = a_saved_run();
    let _hook = once_before_take(|dir| {
        another_worker_writes(dir, |r| r.notes.push(OTHER_NOTE.to_string()));
    });
    let store = RunStore::open(&id).expect("the run opens");
    assert!(
        store.record().notes.iter().any(|n| n == OTHER_NOTE),
        "the opened run carries the other worker's write: {:?}",
        store.record().notes
    );
    drop(store);
    let on_disk = read_record(&id).unwrap();
    assert!(
        on_disk.notes.iter().any(|n| n == OTHER_NOTE),
        "the other worker's write is still on disk: {:?}",
        on_disk.notes
    );
}

/// The app's record of a released package reads the run under the lock too: a write that lands
/// before the lock is taken is kept beside the released seal.
#[test]
#[serial_test::serial(process_env)]
fn a_write_that_lands_before_the_lock_is_taken_is_not_missed_by_the_release_record() {
    let (_s, _g, _repo, id) = a_saved_run();
    let dir = runs_dir().join(&id);
    std::fs::write(dir.join(REPORT_FILE), b"{\"sealed\":true}").unwrap();
    let _hook = once_before_take(|dir| {
        another_worker_writes(dir, |r| r.notes.push(OTHER_NOTE.to_string()));
    });
    record_release_from_app(&id).expect("the release is recorded");
    let on_disk = read_record(&id).unwrap();
    assert!(on_disk.released_seal.is_some(), "the release is recorded");
    assert!(
        on_disk.notes.iter().any(|n| n == OTHER_NOTE),
        "the other worker's write is kept: {:?}",
        on_disk.notes
    );
}

/// The resume checks the record it opens: a run that another worker released a package from just
/// before the lock is taken is refused, and the release stays on disk.
#[test]
#[serial_test::serial(process_env)]
fn a_resume_checks_the_record_read_under_the_lock() {
    let (_s, _g, repo, id) = a_saved_run();
    let record = read_record(&id).unwrap();
    let pin = record.pin.clone().unwrap();
    let sources = vec![("acme/api".to_string(), repo.path().to_path_buf())];
    let _hook = once_before_take(|dir| {
        another_worker_writes(dir, |r| {
            r.released_seal = Some("sha256-released".to_string())
        });
    });
    let result = open_for_resume(&id, &sources, &key(), &models(), &pin);
    assert!(
        matches!(&result, Err(RunStoreError::Refused(m)) if m.contains("already released")),
        "the resume is refused on the run as it is now: {:?}",
        result.as_ref().err()
    );
    drop(result);
    assert_eq!(
        read_record(&id).unwrap().released_seal.as_deref(),
        Some("sha256-released"),
        "the release is not written over"
    );
}

/// While a lock is let go, a reader looking at each step never sees "no holder" while the holder
/// still holds the operating system's lock: every step before the unlock reads Live, the unlock
/// reads as nothing working on the run.
#[test]
#[serial_test::serial(process_env)]
fn a_lock_being_let_go_never_reads_as_free_while_it_is_still_held() {
    let (_s, _g) = state_dir();
    let repo = git_repo();
    let store = new_run(&repo);
    let dir = store.dir().to_path_buf();
    let seen: Rc<RefCell<Vec<(&'static str, Liveness)>>> = Rc::default();
    let _hook = {
        let seen = seen.clone();
        set_lock_hook(Box::new(move |point, at| {
            if let LockPoint::DropStep(step) = point {
                seen.borrow_mut().push((step, liveness_of(at)));
            }
        }))
    };
    drop(store);
    let seen = seen.borrow().clone();
    let (last, held) = seen.split_last().expect("the drop went through its steps");
    assert_eq!(*last, ("unlocked", Liveness::None), "{seen:?}");
    assert!(
        held.len() >= 2,
        "a reader looked at every step while the lock was held: {seen:?}"
    );
    for (step, liveness) in held {
        assert_eq!(
            *liveness,
            Liveness::Live,
            "after `{step}` the lock is still held, so a reader must see it live: {seen:?}"
        );
    }
    assert_eq!(liveness_of(&dir), Liveness::None, "a run let go cleanly");
}

/// A worker that takes the lock over from a dead holder while a reader is looking at the run (after
/// the reader found the lock free, before it read the file) reads as live, not as the dead holder.
#[test]
#[serial_test::serial(process_env)]
fn a_taker_that_locks_while_a_reader_looks_reads_as_live() {
    let (_s, _g, _repo, id) = a_saved_run();
    let dir = runs_dir().join(&id);
    let dead = serde_json::json!({ "pid": u32::MAX, "started_at": now(), "heartbeat_at": now() });
    std::fs::write(dir.join("lock.json"), dead.to_string()).unwrap();
    assert_eq!(liveness_of(&dir), Liveness::Stale, "a dead holder's file");
    let taker: Rc<RefCell<Option<RunLock>>> = Rc::default();
    let hook = {
        let taker = taker.clone();
        set_lock_hook(Box::new(move |point, at| {
            if point == LockPoint::FoundUnheld && taker.borrow().is_none() {
                *taker.borrow_mut() = Some(RunLock::acquire(at).expect("the taker takes it over"));
            }
        }))
    };
    assert_eq!(liveness_of(&dir), Liveness::Live);
    drop(hook);
    drop(taker.borrow_mut().take());
    assert_eq!(liveness_of(&dir), Liveness::None);
}

/// The fallback when the lock cannot be probed (judged from the file alone, unchanged by #644): a
/// heartbeat exactly at the limit is fresh, one second past it is stale, and a fresh heartbeat
/// from a process that is gone is stale.
#[test]
fn the_unprobed_fallback_judges_the_heartbeat_age_and_the_process() {
    let now = chrono::Utc::now();
    let at = |age: i64| (now - chrono::Duration::seconds(age)).to_rfc3339();
    let lock = |pid: u32, heartbeat_at: String| LockFile {
        pid,
        started_at: at(600),
        heartbeat_at,
    };
    let me = std::process::id();
    assert_eq!(
        liveness_from_content(&lock(me, at(STALE_HEARTBEAT_SECS)), now),
        Liveness::Live,
        "a heartbeat exactly at the limit is fresh"
    );
    assert_eq!(
        liveness_from_content(&lock(me, at(STALE_HEARTBEAT_SECS + 1)), now),
        Liveness::Stale,
        "one second past the limit is stale"
    );
    assert_eq!(
        liveness_from_content(&lock(me, "not a time".to_string()), now),
        Liveness::Stale,
        "an unreadable heartbeat is stale"
    );
    let gone = {
        let mut child = camerata_test_env::offline_command("sh")
            .args(["-c", "exit 0"])
            .spawn()
            .unwrap();
        let pid = child.id();
        child.wait().unwrap();
        pid
    };
    assert_eq!(
        liveness_from_content(&lock(gone, at(0)), now),
        Liveness::Stale,
        "a fresh heartbeat from a process that is gone is stale"
    );
}

/// The cleanup takes a run only under its lock: a worker that opens the run between the cleanup's
/// look at it and its delete keeps the run.
#[test]
fn the_cleanup_never_deletes_a_run_a_worker_takes_after_the_look() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    make_run(r, "20261002", "p", "c0", RunStatus::Complete);
    make_run(r, "20261001", "p", "c0", RunStatus::Complete);
    let worker: Rc<RefCell<Option<RunLock>>> = Rc::default();
    let _hook = {
        let worker = worker.clone();
        once_before_take(move |dir| {
            *worker.borrow_mut() = Some(RunLock::acquire(dir).expect("the worker takes the run"));
        })
    };
    let deleted = prune_runs_in(r, "p", 1);
    assert!(
        deleted.is_empty(),
        "the run the worker holds is not deleted: {deleted:?}"
    );
    assert!(r.join("20261001").join("run.json").is_file());
    assert!(r.join("20261002").join("run.json").is_file());
    // Once the worker lets go, the same cleanup deletes it, and leaves nothing behind.
    drop(worker.borrow_mut().take());
    assert_eq!(prune_runs_in(r, "p", 1), vec!["20261001".to_string()]);
    let left: Vec<String> = std::fs::read_dir(r)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["20261002".to_string()], "no leftover folder");
}

/// The name of the helper below, as the test harness filters it.
const HOLDER: &str = "run_store::tests::lock_order::lock_holder_process";
/// The folder the helper locks; unset, the helper does nothing.
const HOLDER_DIR_ENV: &str = "CAMERATA_TEST_LOCK_HOLDER_DIR";

/// Not a test of its own: the second process of
/// [`a_dead_holders_lock_is_still_taken_over_on_restart`]. With [`HOLDER_DIR_ENV`] set it takes
/// the run lock, says so on stdout and waits on stdin until it is killed.
#[test]
fn lock_holder_process() {
    let Some(dir) = std::env::var_os(HOLDER_DIR_ENV) else {
        return;
    };
    let lock = RunLock::acquire(Path::new(&dir)).expect("the holder takes the lock");
    println!("LOCKED {}", std::process::id());
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    drop(lock);
}

/// Restart is as it was: a run whose holder process was killed (SIGKILL: no drop, no cleanup) is
/// Interrupted at once and its lock is taken over by the resume; while that process lived, the run
/// was Live and a second worker was refused.
#[test]
#[serial_test::serial(process_env)]
fn a_dead_holders_lock_is_still_taken_over_on_restart() {
    let (_s, _g, _repo, id) = a_saved_run();
    let dir = runs_dir().join(&id);
    let mut holder = camerata_test_env::offline_command(std::env::current_exe().unwrap())
        .args(["--exact", HOLDER, "--nocapture", "--test-threads", "1"])
        .env(HOLDER_DIR_ENV, &dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // The barrier: the holder writes this line only once it holds the lock.
    let mut out = std::io::BufReader::new(holder.stdout.take().unwrap());
    let mut line = String::new();
    while !line.contains("LOCKED") {
        line.clear();
        assert_ne!(
            out.read_line(&mut line).unwrap(),
            0,
            "the holder ended early"
        );
    }
    assert_eq!(liveness_of(&dir), Liveness::Live);
    assert!(
        matches!(RunStore::open(&id), Err(RunStoreError::Busy(_))),
        "a second worker is refused while the holder lives"
    );
    holder.kill().unwrap();
    holder.wait().unwrap();
    assert_eq!(liveness_of(&dir), Liveness::Stale, "its lock file is left");
    assert_eq!(
        read_record(&id).unwrap().state(liveness_of(&dir)),
        RunState::Interrupted
    );
    let again = RunStore::open(&id).expect("the resume takes the dead holder's lock over");
    assert_eq!(again.record().attempt, 2);
    assert_eq!(liveness_of(&dir), Liveness::Live);
    drop(again);
    assert_eq!(liveness_of(&dir), Liveness::None);
}
