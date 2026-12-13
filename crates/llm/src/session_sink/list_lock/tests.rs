//! The list's lock (#940) without a server: two writers, and a writer waiting on a lock file that a
//! deletion removes. Every interleaving is forced through the list's hooks, and each test asserts
//! what the other party was doing when it looked (no sleep decides an order).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Mutex;

use super::super::{new_session_id, read_session_list, ModelSession, SessionSink};
use super::{hooks, list_lock_path, ListLock, ListPoint, ListRole};

fn session(id: &str) -> ModelSession {
    ModelSession {
        session_id: id.to_string(),
        cwd: "/work".to_string(),
        created_at: String::new(),
    }
}

/// A fresh folder of its own under the system's temp folder (this crate keeps no temp-dir crate).
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("camerata-list-lock-{name}-{}", new_session_id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn ids(list: &std::path::Path) -> Vec<String> {
    read_session_list(list)
        .unwrap()
        .into_iter()
        .map(|s| s.session_id)
        .collect()
}

#[test]
fn the_lock_file_sits_beside_its_list() {
    let list = std::path::Path::new("/state/model-sessions/proj-a.jsonl");
    assert_eq!(
        list_lock_path(list),
        std::path::Path::new("/state/model-sessions/proj-a.jsonl.lock")
    );
}

#[test]
fn a_deletion_of_a_list_whose_folder_is_gone_takes_no_lock_and_creates_nothing() {
    let dir = scratch("t1");
    let list = dir.join("model-sessions").join("proj-a.jsonl");
    assert!(ListLock::for_delete(&list).unwrap().is_none());
    assert!(!dir.join("model-sessions").exists());
}

/// Two sinks for one list (two calls of one project, or two processes) never write at once: the
/// second waits while the first holds the lock with the list open.
#[test]
fn a_second_writer_waits_while_the_first_appends() {
    let dir = scratch("t2");
    let list = dir.join("model-sessions.jsonl");
    let (said, heard) = mpsc::channel::<&'static str>();
    let (go, wait_go) = mpsc::channel::<()>();
    let wait_go = Mutex::new(wait_go);
    let first = AtomicBool::new(true);
    let _hook = {
        let said = said.clone();
        hooks::set(&list, move |point| match point {
            ListPoint::Appending if first.swap(false, Ordering::SeqCst) => {
                said.send("first appending").unwrap();
                wait_go.lock().unwrap().recv().unwrap();
            }
            ListPoint::Waiting(ListRole::Writer) => said.send("second waiting").unwrap(),
            _ => {}
        })
    };
    let one = {
        let list = list.clone();
        std::thread::spawn(move || SessionSink::journaled(list).try_record(session("a")))
    };
    assert_eq!(heard.recv().unwrap(), "first appending");
    let two = {
        let list = list.clone();
        let said = said.clone();
        std::thread::spawn(move || {
            let out = SessionSink::journaled(list).try_record(session("b"));
            said.send("second done").unwrap();
            out
        })
    };
    assert_eq!(
        heard.recv().unwrap(),
        "second waiting",
        "the second writer must wait for the first, not write beside it"
    );
    go.send(()).unwrap();
    one.join().unwrap().unwrap();
    two.join().unwrap().unwrap();
    assert_eq!(ids(&list), ["a", "b"]);
}

/// A deletion removes the lock file while it holds it. A writer that was waiting on that file then
/// holds a lock nobody else can see; it must take the lock again on the file now at the path, so it
/// still waits for a writer that took the new file meanwhile.
#[test]
fn a_writer_waiting_on_a_removed_lock_file_takes_the_new_one() {
    let dir = scratch("t3");
    let list = dir.join("model-sessions.jsonl");
    std::fs::write(&list, "").unwrap();
    let (said, heard) = mpsc::channel::<&'static str>();
    let _hook = {
        let said = said.clone();
        hooks::set(&list, move |point| {
            if point == ListPoint::Waiting(ListRole::Writer) {
                said.send("waiting").unwrap();
            }
        })
    };
    let deletion = ListLock::for_delete(&list)
        .unwrap()
        .expect("the folder exists");
    let writer = {
        let list = list.clone();
        std::thread::spawn(move || {
            let out = SessionSink::journaled(list).try_record(session("late"));
            said.send("done").unwrap();
            out
        })
    };
    assert_eq!(heard.recv().unwrap(), "waiting");
    // The deletion removes the list and its lock file, and a new writer takes a new lock file
    // before the deletion lets go of the old one.
    std::fs::remove_file(&list).unwrap();
    deletion.remove_file().unwrap();
    let newer = ListLock::for_writer(&list).unwrap();
    drop(deletion);
    assert_eq!(
        heard.recv().unwrap(),
        "waiting",
        "the waiting writer must wait again on the new lock file, not write beside its holder"
    );
    drop(newer);
    writer.join().unwrap().unwrap();
    assert_eq!(heard.recv().unwrap(), "done");
    assert_eq!(ids(&list), ["late"]);
}

/// The lock is the operating system's: an id is never lost to a deletion that removed the list and
/// let go, because the writer that waited writes a new list.
#[test]
fn a_writer_after_a_deletion_starts_a_new_list() {
    let dir = scratch("t4");
    let list = dir.join("model-sessions.jsonl");
    SessionSink::journaled(&list)
        .try_record(session("old"))
        .unwrap();
    let deletion = ListLock::for_delete(&list).unwrap().unwrap();
    std::fs::remove_file(&list).unwrap();
    deletion.remove_file().unwrap();
    drop(deletion);
    assert!(
        !list_lock_path(&list).exists(),
        "nothing of the list is left"
    );
    SessionSink::journaled(&list)
        .try_record(session("new"))
        .unwrap();
    assert_eq!(ids(&list), ["new"], "the removed id is not brought back");
}

/// Fail closed: a list whose lock cannot be taken is not written, so the call is not made.
#[test]
fn a_write_whose_lock_cannot_be_taken_is_refused_and_writes_nothing() {
    let dir = scratch("t5");
    let list = dir.join("model-sessions.jsonl");
    // Something that is not a file stands where the lock file goes.
    std::fs::create_dir_all(list_lock_path(&list)).unwrap();
    let err = SessionSink::journaled(&list)
        .try_record(session("a"))
        .expect_err("no lock, no write");
    let why = err.to_string();
    assert!(
        why.contains("could not be written") && why.contains("its lock could not be taken"),
        "{why}"
    );
    assert!(!list.exists(), "nothing was written");
}

/// #1000: a call is refused, and nothing is listed, while a deletion holds the calls of the list
/// (it waited for the calls in flight and is about to take the list's lock), so the call never
/// waits on a deletion that waits on it.
#[test]
fn a_call_is_refused_while_a_deletion_holds_the_calls() {
    let dir = scratch("t-calls-held");
    let list = dir.join("model-sessions.jsonl");
    SessionSink::journaled(&list)
        .try_record(session("a"))
        .unwrap();
    // The deletion's hold on the calls, as it is between its wait and the list's lock.
    let calls = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(super::calls_lock_path(&list))
        .unwrap();
    calls.lock().unwrap();

    let refused = SessionSink::journaled(&list).try_record(session("b"));

    let why = refused.expect_err("the call is refused").to_string();
    assert!(why.contains("is being deleted right now"), "{why}");
    assert_eq!(ids(&list), ["a"], "the refused call is not listed");
}

/// The sentence a delete that meets a model call in flight answers with (#1042).
const REFUSAL: &str =
    "Not deleted: a model call is using this list right now. Delete again when it has finished.";

/// Take the deletion's locks on a thread and report how it ended, so a take that wrongly waits
/// for the call is a failed assertion and not a test that never ends. `release` lets the held
/// call go, which unblocks a take that waited, so the thread is always joined.
fn take_on_a_thread(
    list: &std::path::Path,
    release: impl FnOnce(),
) -> Option<std::io::Result<Option<super::DeleteLocks>>> {
    let (done, finished) = mpsc::channel();
    let list = list.to_path_buf();
    let worker = std::thread::spawn(move || {
        let _ = done.send(super::DeleteLocks::take(&list));
    });
    // A bound for a failure only: a take that refuses at once answers long before it.
    let answer = finished
        .recv_timeout(std::time::Duration::from_secs(20))
        .ok();
    release();
    let _ = worker.join();
    answer
}

/// #1042: a deletion that meets a model call in flight refuses at once with the one sentence, and
/// takes no lock: the list and its lock file are as they were.
#[test]
fn a_deletion_refuses_at_once_while_a_call_is_in_flight() {
    let dir = scratch("t-calls-refuse");
    let list = dir.join("model-sessions.jsonl");
    let call = SessionSink::journaled(&list)
        .try_record(session("a"))
        .unwrap();
    let before = std::fs::read(&list).unwrap();
    let call = Mutex::new(Some(call));

    let answer = take_on_a_thread(&list, || drop(call.lock().unwrap().take()));

    let answer = answer.expect("the deletion answered while the call was still in flight");
    let err = answer.expect_err("a call is in flight: the deletion is refused");
    assert_eq!(err.kind(), std::io::ErrorKind::WouldBlock);
    assert_eq!(err.to_string(), REFUSAL);
    assert_eq!(
        std::fs::read(&list).unwrap(),
        before,
        "the list is untouched"
    );
    assert_eq!(ids(&list), ["a"]);
    // The refusal let go of everything it took: the list's lock is free again.
    assert!(ListLock::for_writer(&list).is_ok());
}

/// The twin: with no call running, the deletion takes its locks and removes the files it owns.
#[test]
fn a_deletion_takes_its_locks_when_no_call_is_in_flight() {
    let dir = scratch("t-calls-none");
    let list = dir.join("model-sessions.jsonl");
    drop(
        SessionSink::journaled(&list)
            .try_record(session("a"))
            .unwrap(),
    );

    let held = super::DeleteLocks::take(&list)
        .unwrap()
        .expect("the list's folder exists");

    held.remove_files().unwrap();
    assert!(!super::calls_lock_path(&list).exists());
    assert!(!list_lock_path(&list).exists());
}

/// #1042: the probe the delete paths use before they remove anything says whether a call is in
/// flight, and creates nothing when the list never had one.
#[test]
fn the_probe_sees_a_call_in_flight_and_creates_nothing() {
    let dir = scratch("t-calls-probe");
    let list = dir.join("model-sessions.jsonl");
    assert!(!super::calls_in_flight(&list).unwrap());
    assert!(
        !super::calls_lock_path(&list).exists(),
        "nothing is created"
    );

    let call = SessionSink::journaled(&list)
        .try_record(session("a"))
        .unwrap();
    assert!(super::calls_in_flight(&list).unwrap());
    drop(call);
    assert!(!super::calls_in_flight(&list).unwrap(), "the call ended");
}
