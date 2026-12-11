//! #940: one lock per session list, taken by every writer and by the delete, so a write racing a
//! delete can never lose or bring back an entry.
//!
//! PR 930 made the delete re-read a list just before it removes it, which left a window: a write
//! could land between the re-read and the removal (appended to a list about to go, or to a file
//! already unlinked) and its id was lost while its session file remained. Each test here puts the
//! write at one exact point of the delete through the list's hooks
//! ([`camerata_llm::session_sink::list_hooks`]) and asserts what the other party was doing when it
//! looked; no sleep decides an order.
//!
//! - A write under way (it holds the list open) when the delete reaches the list finishes first:
//!   the delete's re-read sees its id, the list stays and its item reads failed, and deleting again
//!   removes the late session's file and then the list.
//! - A write that starts while the delete holds the list waits for it, then starts a new list that
//!   holds only its own id.
//!
//! No `claude` is started: session files are synthetic files under the sandboxed Claude Code
//! folder.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use camerata_llm::session_sink::{
    list_hooks, list_lock_path, ListPoint, ListRole, ModelSession, SessionSink,
};

use super::delete::{delete_source, DeleteOutcome};
use super::delete_project::{delete_all, DeleteAllRequest};
use super::delete_project_tests::put_run;
use super::records::{DeletionRecord, PurgedKind};
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{delete_request, list_sessions, session_file, S1, S2, S3};
use super::test_support::{fixture, Fx};

fn session(id: &str) -> ModelSession {
    ModelSession {
        session_id: id.to_string(),
        cwd: "/work".to_string(),
        created_at: "2026-12-10T09:00:00Z".to_string(),
    }
}

fn listed(list: &Path) -> Vec<String> {
    crate::session_lists::read_list(list)
        .unwrap()
        .into_iter()
        .map(|s| s.session_id)
        .collect()
}

/// The project's own list (the project chat and development console steps write it), naming `S1`,
/// whose session file is in place.
fn project_list_with_a_planned_session(fx: &Fx) -> (PathBuf, PathBuf) {
    let state_dir = fx.roots().cli_state_dir.unwrap();
    let list = crate::session_lists::loose_list_in(&state_dir, &fx.project_id);
    let planned = session_file(fx, "planned", S1);
    SessionSink::journaled(&list)
        .try_record(session(S1))
        .unwrap();
    (list, planned)
}

/// A writer that is part way through putting `id` on `list` (it holds the list open and is about to
/// append) and stays there until the delete it races asks for the list's lock. The returned handle
/// is joined once the delete is done; the sender lets that writer go if the delete never asked
/// (with no lock there is nothing to wait for).
struct WriteUnderWay {
    writer: Writer,
    go: mpsc::Sender<()>,
    _hook: list_hooks::HookGuard,
}

impl WriteUnderWay {
    fn start(list: &Path, id: &'static str) -> Self {
        let (said, heard) = mpsc::channel::<()>();
        let (go, wait_go) = mpsc::channel::<()>();
        let wait_go = Mutex::new(wait_go);
        let let_go = go.clone();
        let first = AtomicBool::new(true);
        let hook = list_hooks::set(list, move |point| match point {
            ListPoint::Appending if first.swap(false, Ordering::SeqCst) => {
                said.send(()).unwrap();
                let _ = wait_go.lock().unwrap().recv();
            }
            // The delete found the list held: the write may finish now, and the delete waits.
            ListPoint::Waiting(ListRole::Delete) => {
                let _ = let_go.send(());
            }
            _ => {}
        });
        let writer = {
            let list = list.to_path_buf();
            std::thread::spawn(move || {
                SessionSink::journaled(list)
                    .try_record(session(id))
                    .map(drop)
                    .map_err(|e| e.to_string())
            })
        };
        heard.recv().expect("the writer reached its append");
        Self {
            writer,
            go,
            _hook: hook,
        }
    }

    /// Let the writer go if the delete did not, and wait for it.
    fn finish(self) -> Result<(), String> {
        let _ = self.go.send(());
        self.writer.join().unwrap()
    }
}

/// A writer started at the instant the delete has re-read `list` and is about to remove it, while
/// the delete holds the list. The delete goes on only once that writer is either waiting for the
/// lock or done; what it was is recorded for the test to assert.
/// A writer thread and what its `try_record` returned.
type Writer = std::thread::JoinHandle<Result<(), String>>;

struct WriteDuringRemoval {
    seen: Arc<Mutex<Option<&'static str>>>,
    writer: Arc<Mutex<Option<Writer>>>,
    _hook: list_hooks::HookGuard,
}

impl WriteDuringRemoval {
    fn arm(list: &Path, id: &'static str) -> Self {
        Self::arm_with(list, SessionSink::journaled(list), id)
    }

    /// [`Self::arm`] with the writer's own sink (a run's list is written through
    /// `sink_for_run_dir`, which never creates the run's folder).
    fn arm_with(list: &Path, sink: SessionSink, id: &'static str) -> Self {
        let seen = Arc::new(Mutex::new(None));
        let writer = Arc::new(Mutex::new(None));
        let (said, heard) = mpsc::channel::<&'static str>();
        let heard = Mutex::new(heard);
        let started = AtomicBool::new(false);
        let hook = {
            let seen = seen.clone();
            let writer = writer.clone();
            list_hooks::set(list, move |point| match point {
                ListPoint::Removing if !started.swap(true, Ordering::SeqCst) => {
                    let said = said.clone();
                    let sink = sink.clone();
                    *writer.lock().unwrap() = Some(std::thread::spawn(move || {
                        let out = sink
                            .try_record(session(id))
                            .map(drop)
                            .map_err(|e| e.to_string());
                        let _ = said.send("done");
                        out
                    }));
                    let first = heard.lock().unwrap().recv().unwrap();
                    *seen.lock().unwrap() = Some(first);
                }
                ListPoint::Waiting(ListRole::Writer) => {
                    let _ = said.send("waiting");
                }
                _ => {}
            })
        };
        Self {
            seen,
            writer,
            _hook: hook,
        }
    }

    /// What the writer was doing when the delete went on, and its result.
    fn finish(self) -> (Option<&'static str>, Result<(), String>) {
        let writer = self
            .writer
            .lock()
            .unwrap()
            .take()
            .expect("the delete reached the list");
        let out = writer.join().unwrap();
        let seen = *self.seen.lock().unwrap();
        (seen, out)
    }
}

async fn delete_source_record(fx: &Fx) -> DeletionRecord {
    match delete_source(
        &fx.state,
        &fx.project_id,
        super::test_support::REPO,
        &delete_request(),
    )
    .await
    .unwrap_or_else(|r| panic!("the delete ran: {r:?}"))
    {
        DeleteOutcome::Done { record, .. } => *record,
        DeleteOutcome::AlreadyDeleted(record) => *record,
    }
}

fn list_item<'a>(record: &'a DeletionRecord, list: &Path) -> &'a super::records::PurgedItem {
    let path = list.to_string_lossy();
    record
        .items
        .iter()
        .find(|i| i.kind == PurgedKind::ModelSessionList && i.path == path)
        .unwrap_or_else(|| panic!("the list is an item of the record: {:?}", record.items))
}

/// The issue's case: a writer that adds an id during the delete leaves the list in place and the
/// delete record reads failed. Then the retry ("Finish deleting") removes the late session's file
/// and then the list, its lock file with it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_under_way_when_delete_source_reaches_the_list_keeps_it_and_reads_failed() {
    let fx = fixture();
    fx.mark_head_pushed();
    let (list, planned) = project_list_with_a_planned_session(&fx);

    let write = WriteUnderWay::start(&list, S2);
    let record = delete_source_record(&fx).await;
    write.finish().expect("the late write was made");

    assert!(!planned.exists(), "the planned session is removed");
    assert!(
        list.exists(),
        "the list that names the late session is kept: {:?}",
        record.items
    );
    assert_eq!(listed(&list), [S1, S2], "no id is lost");
    let item = list_item(&record, &list);
    assert!(
        matches!(&item.outcome, super::PurgeOutcome::Failed { error }
            if error.contains("started after this delete was planned")),
        "the list item reads failed: {item:?}"
    );

    // The late call was made: its session file exists. Deleting again removes it, then the list.
    let late = session_file(&fx, "late", S2);
    let again = delete_source_record(&fx).await;
    assert!(!late.exists(), "the late session's file is removed");
    assert!(!list.exists(), "and then the list: {:?}", again.items);
    assert!(
        !list_lock_path(&list).exists(),
        "nothing of the list is left"
    );
    assert!(
        list_item(&again, &list).outcome.is_clear(),
        "the list item now reads removed: {:?}",
        again.items
    );
    let late_path = late.to_string_lossy();
    assert!(
        again
            .items
            .iter()
            .any(|i| i.kind == PurgedKind::ModelSessionFile
                && i.path == late_path
                && i.outcome.is_clear()),
        "the late session's file is an item of the record, removed: {:?}",
        again.items
    );
    assert!(again.items.iter().all(|i| i.outcome.is_clear()));
}

/// A write that starts while the delete holds the list (it has re-read it and is removing it)
/// waits, and then starts a new list: its id is never lost, and the removed ids never come back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_that_starts_while_delete_source_removes_the_list_waits_and_starts_a_new_one() {
    let fx = fixture();
    fx.mark_head_pushed();
    let (list, planned) = project_list_with_a_planned_session(&fx);

    let write = WriteDuringRemoval::arm(&list, S2);
    let record = delete_source_record(&fx).await;
    let (seen, out) = write.finish();
    out.expect("the late write was made");

    assert_eq!(
        seen,
        Some("waiting"),
        "the writer waited for the delete instead of writing to the list being removed"
    );
    assert!(!planned.exists());
    assert!(
        list_item(&record, &list).outcome.is_clear(),
        "the list the delete planned for is removed: {:?}",
        record.items
    );
    assert_eq!(
        listed(&list),
        [S2],
        "the late id is on a new list, and the removed id is not brought back"
    );
}

/// "Delete project and all its data" re-reads the project's list under the same lock
/// (delete_project.rs): a write under way when it reaches the list keeps the list and the project,
/// and deleting again finishes once the late session is removed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_under_way_when_the_project_delete_reaches_the_list_keeps_it_and_the_project() {
    let fx = fixture();
    let (list, planned) = project_list_with_a_planned_session(&fx);
    let req = DeleteAllRequest {
        confirm: "Acme".to_string(),
    };

    let write = WriteUnderWay::start(&list, S2);
    let first = delete_all(&fx.state, &fx.project_id, &req)
        .await
        .unwrap_or_else(|r| panic!("the project delete ran: {r:?}"));
    write.finish().expect("the late write was made");

    assert!(first.partial, "{:?}", first.record.items);
    assert!(!planned.exists());
    assert_eq!(listed(&list), [S1, S2], "the list is kept, no id lost");
    let path = list.to_string_lossy();
    let item = first
        .record
        .items
        .iter()
        .find(|i| i.path == path)
        .unwrap_or_else(|| panic!("the list is an item: {:?}", first.record.items));
    assert!(
        matches!(&item.outcome, super::PurgeOutcome::Failed { error }
            if error.contains("started after this delete was planned")),
        "{item:?}"
    );
    assert!(
        fx.state.projects.get(&fx.project_id).is_some(),
        "the project is kept until everything is clear"
    );

    let late = session_file(&fx, "late", S2);
    let second = delete_all(&fx.state, &fx.project_id, &req).await.unwrap();
    assert!(!second.partial, "{:?}", second.record.items);
    assert!(!late.exists(), "the late session's file is removed");
    assert!(!list.exists(), "and then the list");
    assert!(
        !list_lock_path(&list).exists(),
        "nothing of the list is left"
    );
}

/// "Delete source" on one saved run takes the run's list under the same lock: a recheck of the run
/// writes to it from another process without the run's own lock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_under_way_when_a_runs_delete_reaches_its_list_keeps_it() {
    let fx = fixture();
    let run = put_run(&fx, "run-kkkkkkkkkkkk", None);
    let planned = session_file(&fx, "planned", S1);
    let run_dir = list_sessions(&run, &[S1]);
    let list = crate::session_lists::run_list_path(&run_dir);

    let write = WriteUnderWay::start(&list, S2);
    let err = delete_run_sessions(&fx.state, "run-kkkkkkkkkkkk")
        .await
        .expect_err("the list names a session the delete did not remove");
    write.finish().expect("the late write was made");

    assert_eq!(err.code, "sessions_not_removed", "{err}");
    assert!(
        err.message
            .contains("started after this delete was planned"),
        "{err}"
    );
    assert!(!planned.exists());
    assert_eq!(
        listed(&list),
        [S1, S2],
        "the run's list is kept, no id lost"
    );
}

/// The project delete removes each of the project's saved run folders under the run's own lock
/// (#815) and its session list's lock (#940): a write under way when it reaches a run's list keeps
/// the list and the run, and deleting again finishes once the late session is removed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_write_under_way_when_the_project_delete_reaches_a_saved_runs_list_keeps_the_run() {
    let fx = fixture();
    let run = put_run(&fx, "run-mmmmmmmmmmmm", Some(&fx.project_id));
    let planned = session_file(&fx, "planned", S1);
    let run_dir = list_sessions(&run, &[S1]);
    let list = crate::session_lists::run_list_path(&run_dir);
    let req = DeleteAllRequest {
        confirm: "Acme".to_string(),
    };

    let write = WriteUnderWay::start(&list, S2);
    let first = delete_all(&fx.state, &fx.project_id, &req)
        .await
        .unwrap_or_else(|r| panic!("the project delete ran: {r:?}"));
    write.finish().expect("the late write was made");

    assert!(first.partial, "{:?}", first.record.items);
    assert!(!planned.exists());
    assert_eq!(
        listed(&list),
        [S1, S2],
        "the run's list is kept, no id lost"
    );
    assert!(run.exists(), "the run's record is kept with its list");
    assert!(
        first.record.items.iter().any(|i| matches!(&i.outcome,
            super::PurgeOutcome::Failed { error }
                if error.contains("started after this delete was planned"))),
        "{:?}",
        first.record.items
    );

    let late = session_file(&fx, "late", S2);
    let second = delete_all(&fx.state, &fx.project_id, &req).await.unwrap();
    assert!(!second.partial, "{:?}", second.record.items);
    assert!(!late.exists(), "the late session's file is removed");
    assert!(!run_dir.exists(), "and then the run's folder with its list");
}

/// Fail closed: a delete that cannot take the list's lock keeps the list, and its item reads failed.
#[tokio::test]
async fn a_list_whose_lock_cannot_be_taken_is_kept_and_reads_failed() {
    let fx = fixture();
    fx.mark_head_pushed();
    let (list, planned) = project_list_with_a_planned_session(&fx);
    std::fs::remove_file(list_lock_path(&list)).unwrap();
    // Something that is not a file stands where the lock file goes.
    std::fs::create_dir_all(list_lock_path(&list)).unwrap();

    let record = delete_source_record(&fx).await;

    assert!(!planned.exists());
    assert!(list.exists(), "the list is kept");
    let item = list_item(&record, &list);
    assert!(
        matches!(&item.outcome, super::PurgeOutcome::Failed { error }
            if error.contains("the lock of its session list could not be taken")),
        "{item:?}"
    );
}

/// #940 round 1: a run's list never creates its folder. Once a delete has removed the run, a write
/// through the run's sink is refused (no call is made) and the folder stays gone: a recreated
/// folder would hold only a list, no `run.json`, so no delete, cleanup or "Finish deleting" would
/// ever read the id while its session file held the client's prompt.
#[test]
fn a_write_to_a_removed_runs_list_is_refused_and_never_brings_the_folder_back() {
    let fx = fixture();
    let run = put_run(&fx, "run-mmmmmmmmmmmm", None);
    let run_dir = list_sessions(&run, &[S1]);
    std::fs::remove_dir_all(&run_dir).unwrap();

    let err = crate::session_lists::sink_for_run_dir(&run_dir)
        .try_record(session(S2))
        .expect_err("the run is gone: the write is refused");

    let why = err.to_string();
    assert!(
        why.contains("could not be written") && why.contains("its lock could not be taken"),
        "{why}"
    );
    assert!(!run_dir.exists(), "the run's folder is not brought back");
}

/// #940 round 1: "Delete project and all its data" removes a saved run of the project while a
/// recheck of that run writes to its list (it holds no run lock). The writer that arrived while the
/// delete held the list waits, then is refused; one that arrives after the delete is refused too.
/// Neither brings `runs/<id>/` back.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn writers_to_a_runs_list_during_and_after_the_project_delete_are_refused() {
    let fx = fixture();
    let run = put_run(&fx, "run-nnnnnnnnnnnn", None);
    let planned = session_file(&fx, "planned", S1);
    let run_dir = list_sessions(&run, &[S1]);
    let list = crate::session_lists::run_list_path(&run_dir);

    let write =
        WriteDuringRemoval::arm_with(&list, crate::session_lists::sink_for_run_dir(&run_dir), S2);
    let out = delete_all(
        &fx.state,
        &fx.project_id,
        &DeleteAllRequest {
            confirm: "Acme".to_string(),
        },
    )
    .await
    .unwrap_or_else(|r| panic!("the project delete ran: {r:?}"));
    let (seen, during) = write.finish();
    let after = crate::session_lists::sink_for_run_dir(&run_dir).try_record(session(S3));

    assert!(!out.partial, "{:?}", out.record.items);
    assert!(!planned.exists());
    assert_eq!(seen, Some("waiting"), "the writer waited for the delete");
    assert!(
        during.is_err(),
        "the writer that waited is refused: {during:?}"
    );
    assert!(
        after.is_err(),
        "a writer after the delete is refused: {after:?}"
    );
    assert!(
        !run_dir.exists(),
        "the run's folder is not brought back holding a list no delete reads"
    );
}
