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

/// #1000: a deletion takes the calls at once when no call is running, and waits (outside the
/// list's lock) for a call that is: the call ends at the point the deletion found it running.
#[test]
fn a_deletion_waits_for_the_calls_in_flight() {
    let dir = scratch("t-calls-wait");
    let list = dir.join("model-sessions.jsonl");
    let quiet = SessionSink::journaled(&list)
        .try_record(session("a"))
        .unwrap();
    drop(quiet);
    let held = super::DeleteLocks::take(&list)
        .unwrap()
        .expect("the list's folder exists");
    assert!(!held.waited_for_calls(), "no call was running");
    drop(held);

    let running = Mutex::new(Some(
        SessionSink::journaled(&list)
            .try_record(session("b"))
            .unwrap(),
    ));
    let ended_while_waited = std::sync::Arc::new(AtomicBool::new(false));
    let _hook = {
        let ended = ended_while_waited.clone();
        hooks::set(&list, move |point| {
            if point == ListPoint::CallsRunning {
                drop(running.lock().unwrap().take());
                ended.store(true, Ordering::SeqCst);
            }
        })
    };
    let held = super::DeleteLocks::take(&list)
        .unwrap()
        .expect("the list's folder exists");
    assert!(ended_while_waited.load(Ordering::SeqCst));
    assert!(held.waited_for_calls(), "the deletion waited for the call");
    held.remove_files().unwrap();
    assert!(!super::calls_lock_path(&list).exists());
    assert!(!list_lock_path(&list).exists());
}
