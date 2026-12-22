//! #1000: a model call already running when a delete starts. The list's lock (#940) keeps a write
//! of the list and a delete of it apart, but the call's `claude` process writes its session file
//! for as long as it runs, after its id is on the list. A delete that removed the list while the
//! call ran would leave that file with no list naming it: a client prompt nothing could find.
//!
//! The delete now waits for the calls in flight on the list before it re-reads and removes it, so
//! a session file written by a call that was running is either removed or still named by a kept
//! list. Each test starts a call (its id on the list, its file not yet written), runs the delete,
//! and finishes the call at the point the delete reaches through the list's hooks
//! ([`camerata_llm::session_sink::list_hooks`]); no sleep decides an order. No `claude` is started:
//! session files are synthetic files under the sandboxed Claude Code folder.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use camerata_llm::session_sink::{
    calls_lock_path, list_hooks, list_lock_path, CallInFlight, ListPoint, ModelSession, SessionSink,
};

use super::delete::{delete_source, DeleteOutcome};
use super::delete_project_tests::put_run;
use super::records::DeletionRecord;
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{delete_request, S1};
use super::test_support::{fixture, Fx};

fn session(id: &str) -> ModelSession {
    ModelSession {
        session_id: id.to_string(),
        cwd: "/work".to_string(),
        created_at: "2026-12-10T09:00:00Z".to_string(),
    }
}

/// A model call under way: its id is on `list` and its `claude` process has not written its
/// session file yet. [`Self::finish`] is the process writing the file and ending.
struct CallUnderWay {
    fx_claude: PathBuf,
    id: &'static str,
    in_flight: Mutex<Option<CallInFlight>>,
    /// Where the session file was written, once it was.
    file: Mutex<Option<PathBuf>>,
    /// Whether the call finished while the delete waited for it.
    finished_while_delete_waited: Mutex<bool>,
}

impl CallUnderWay {
    fn start(fx: &Fx, sink: &SessionSink, id: &'static str) -> Arc<Self> {
        let in_flight = sink
            .try_record(session(id))
            .expect("the call's id is listed");
        Arc::new(Self {
            fx_claude: fx.roots().claude_projects_dir.unwrap(),
            id,
            in_flight: Mutex::new(Some(in_flight)),
            file: Mutex::new(None),
            finished_while_delete_waited: Mutex::new(false),
        })
    }

    /// The process writes its session file and ends (once).
    fn finish(&self) {
        let Some(in_flight) = self.in_flight.lock().unwrap().take() else {
            return;
        };
        let dir = self.fx_claude.join("-in-flight");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.jsonl", self.id));
        std::fs::write(&path, "the prompt, with client source").unwrap();
        *self.file.lock().unwrap() = Some(path);
        drop(in_flight);
    }

    /// Finish the call at the instant a delete of `list` finds it running.
    fn finish_when_a_delete_waits(self: &Arc<Self>, list: &Path) -> list_hooks::HookGuard {
        let call = self.clone();
        list_hooks::set(list, move |point| {
            if point == ListPoint::CallsRunning {
                *call.finished_while_delete_waited.lock().unwrap() = true;
                call.finish();
            }
        })
    }

    fn file(&self) -> PathBuf {
        self.file
            .lock()
            .unwrap()
            .clone()
            .expect("the call wrote its file")
    }
}

fn names(list: &Path, id: &str) -> bool {
    crate::session_lists::read_list(list)
        .map(|sessions| sessions.iter().any(|s| s.session_id == id))
        .unwrap_or(false)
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

/// The issue's case on the project's own list (the project chat, development console steps): a
/// call started, the project's "Delete source" runs, the call finishes. No session file is left
/// that no list names; deleting again removes the file and then the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_running_when_delete_source_starts_leaves_no_session_file_no_list_names() {
    let fx = fixture();
    fx.mark_head_pushed();
    let state_dir = fx.roots().cli_state_dir.unwrap();
    let list = crate::session_lists::loose_list_in(&state_dir, &fx.project_id);
    let call = CallUnderWay::start(&fx, &SessionSink::journaled(&list), S1);
    let hook = call.finish_when_a_delete_waits(&list);

    let first = delete_source_record(&fx).await;
    // The call finishes after the delete if the delete did not wait for it.
    call.finish();
    drop(hook);

    let file = call.file();
    assert!(
        !file.exists() || names(&list, S1),
        "the call's session file is removed or a kept list still names it: file {} exists, list \
         exists {}; record {:?}",
        file.display(),
        list.exists(),
        first.items
    );
    assert!(
        *call.finished_while_delete_waited.lock().unwrap(),
        "the delete waited for the call in flight"
    );

    // Deleting again removes the file, then the list and everything beside it.
    let again = delete_source_record(&fx).await;
    assert!(!file.exists(), "{:?}", again.items);
    assert!(!list.exists(), "{:?}", again.items);
    assert!(!list_lock_path(&list).exists());
    assert!(
        !calls_lock_path(&list).exists(),
        "nothing of the list is left"
    );
    assert!(
        again.items.iter().all(|i| i.outcome.is_clear()),
        "{:?}",
        again.items
    );
}

/// The same race on a run's list: a recheck's call writes it without the run's lock, so the run's
/// own "Delete source" can start while that call runs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_call_running_when_a_runs_delete_source_starts_leaves_no_session_file_no_list_names() {
    let fx = fixture();
    let run_json = put_run(&fx, "run-aaaaaaaaaaaa", None);
    let run_dir = run_json.parent().unwrap().to_path_buf();
    let list = crate::session_lists::run_list_path(&run_dir);
    let call = CallUnderWay::start(&fx, &crate::session_lists::sink_for_run_dir(&run_dir), S1);
    let hook = call.finish_when_a_delete_waits(&list);

    let first = delete_run_sessions(&fx.state, "run-aaaaaaaaaaaa").await;
    call.finish();
    drop(hook);

    let file = call.file();
    assert!(
        !file.exists() || names(&list, S1),
        "the call's session file is removed or the kept list still names it: file {} exists, \
         list exists {}; first delete {first:?}",
        file.display(),
        list.exists(),
    );
    let refused = first.expect_err("the first delete reports the call's file it could not remove");
    assert!(
        refused
            .message
            .contains("was running when this delete started"),
        "{}",
        refused.message
    );

    let again = delete_run_sessions(&fx.state, "run-aaaaaaaaaaaa")
        .await
        .unwrap_or_else(|r| panic!("deleting again removes it: {r:?}"));
    assert_eq!(again.removed.files_removed, 1);
    assert!(!file.exists());
    assert!(!list.exists());
    assert!(!calls_lock_path(&list).exists());
}
