//! #1042 and #1000: a delete that meets a model call in flight on its list.
//!
//! A model call's `claude` process writes its session file for as long as it runs, after its id is
//! on the list. A delete that removed the list meanwhile would leave that file holding a client
//! prompt with no list naming it (#1000). A delete that waited for the call would wait with no
//! upper bound (#1042). So a delete that meets a call in flight refuses at once with one sentence
//! and changes nothing on disk; deleting again once the call has finished removes the file and
//! then the list.
//!
//! Each test starts a call (its id on the list, its file not yet written), runs the delete and only
//! then finishes the call, so the order is forced by the test itself and no sleep decides it. The
//! delete is bounded by a deadline that only a failure reaches: a delete that waited for the call
//! fails the test (and lets the call go, so nothing is left hanging). No `claude` is started:
//! session files are synthetic files under the sandboxed Claude Code folder.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use camerata_llm::session_sink::{
    calls_lock_path, list_lock_path, CallInFlight, ModelSession, SessionSink,
};

use super::delete::{delete_source, DeleteOutcome};
use super::delete_project::{delete_all, DeleteAllRequest};
use super::delete_project_tests::put_run;
use super::run_sessions::delete_run_sessions;
use super::session_list_round2_tests::{delete_request, session_file, S1, S2};
use super::test_support::{fixture, Fx};

/// The sentence every delete answers with when it meets a call in flight (#1042).
const REFUSAL: &str =
    "Not deleted: a model call is using this list right now. Delete again when it has finished.";

/// How long a delete may take before the test calls it a wait. Only a failure reaches it.
const DEADLINE: Duration = Duration::from_secs(20);

fn session(id: &str) -> ModelSession {
    ModelSession {
        session_id: id.to_string(),
        cwd: "/work".to_string(),
        created_at: "2026-12-10T09:00:00Z".to_string(),
    }
}

/// A model call under way: its id is on its list and its `claude` process has not written its
/// session file yet. [`Self::finish`] is the process writing the file and ending.
struct CallUnderWay {
    claude: PathBuf,
    id: &'static str,
    in_flight: Mutex<Option<CallInFlight>>,
    /// Where the session file was written, once it was.
    file: Mutex<Option<PathBuf>>,
}

impl CallUnderWay {
    fn start(fx: &Fx, sink: &SessionSink, id: &'static str) -> Self {
        let in_flight = sink
            .try_record(session(id))
            .expect("the call's id is listed");
        Self {
            claude: fx.roots().claude_projects_dir.unwrap(),
            id,
            in_flight: Mutex::new(Some(in_flight)),
            file: Mutex::new(None),
        }
    }

    /// The process writes its session file and ends (once).
    fn finish(&self) {
        let Some(in_flight) = self.in_flight.lock().unwrap().take() else {
            return;
        };
        let dir = self.claude.join("-in-flight");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{}.jsonl", self.id));
        std::fs::write(&path, "the prompt, with client source").unwrap();
        *self.file.lock().unwrap() = Some(path);
        drop(in_flight);
    }

    fn file(&self) -> PathBuf {
        self.file
            .lock()
            .unwrap()
            .clone()
            .expect("the call wrote its file")
    }

    /// Run `delete` while this call is in flight. A delete that does not answer by the deadline
    /// waited for the call: the call is let go so the delete ends, and the test fails.
    async fn meets<T>(&self, delete: impl Future<Output = T>) -> T {
        match tokio::time::timeout(DEADLINE, delete).await {
            Ok(out) => out,
            Err(_) => {
                self.finish();
                panic!(
                    "the delete waited for the model call in flight instead of refusing at once"
                );
            }
        }
    }
}

/// Every file under `roots` with its bytes, to show a refusal changed nothing.
fn snapshot(roots: &[PathBuf]) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                out.insert(path.clone(), Vec::new());
                walk(&path, out);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap_or_default());
            }
        }
    }
    let mut out = BTreeMap::new();
    for root in roots {
        walk(root, &mut out);
    }
    out
}

fn state_roots(fx: &Fx) -> Vec<PathBuf> {
    let roots = fx.roots();
    [
        roots.cli_state_dir,
        roots.claude_projects_dir,
        roots.data_dir,
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn names(list: &Path, id: &str) -> bool {
    crate::session_lists::read_list(list)
        .map(|sessions| sessions.iter().any(|s| s.session_id == id))
        .unwrap_or(false)
}

/// No session file is left that no list names (#1000): the file is gone, or the list that is left
/// names it.
fn assert_no_orphan(file: &Path, list: &Path, id: &str, what: &str) {
    assert!(
        !file.exists() || names(list, id),
        "{what}: the session file {} holds a prompt and no list names it (list exists: {})",
        file.display(),
        list.exists()
    );
}

fn delete_all_request() -> DeleteAllRequest {
    DeleteAllRequest {
        confirm: "Acme".to_string(),
    }
}

/// The project's own list with an earlier, finished session `S2` (its file written) and a call
/// `S1` in flight: what the project chat and development console steps leave.
fn project_list_with_a_call(fx: &Fx) -> (PathBuf, PathBuf, CallUnderWay) {
    let state_dir = fx.roots().cli_state_dir.unwrap();
    let list = crate::session_lists::loose_list_in(&state_dir, &fx.project_id);
    let sink = SessionSink::journaled(&list);
    drop(sink.try_record(session(S2)).unwrap());
    let earlier = session_file(fx, "earlier", S2);
    let call = CallUnderWay::start(fx, &sink, S1);
    (list, earlier, call)
}

async fn delete_source_answer(fx: &Fx) -> Result<DeleteOutcome, super::Refusal> {
    delete_source(
        &fx.state,
        &fx.project_id,
        super::test_support::REPO,
        &delete_request(),
    )
    .await
}

/// #1042 and #1000, the project's "Delete source": a call is in flight on the project's own list.
/// The delete refuses at once with the sentence and changes nothing; the call then finishes and
/// its file is still named; deleting again removes both files and then the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_source_refuses_at_once_while_a_call_runs_on_the_projects_list() {
    let fx = fixture();
    fx.mark_head_pushed();
    let (list, earlier, call) = project_list_with_a_call(&fx);
    let before = snapshot(&state_roots(&fx));

    let answer = call.meets(delete_source_answer(&fx)).await;

    let refusal = answer
        .err()
        .expect("a call is in flight: the delete is refused");
    assert_eq!(refusal.message, REFUSAL);
    assert_eq!(refusal.status, axum::http::StatusCode::CONFLICT);
    assert_eq!(
        snapshot(&state_roots(&fx)),
        before,
        "the refusal changed nothing on disk"
    );
    assert!(earlier.exists(), "the earlier session file is untouched");
    assert!(
        names(&list, S1) && names(&list, S2),
        "the list is untouched"
    );

    // The call finishes after the delete (#1000): no session file is left that no list names.
    call.finish();
    assert_no_orphan(&call.file(), &list, S1, "after the refused delete");

    // Deleting again, with no call running, removes the files and then the list.
    let again = delete_source_answer(&fx)
        .await
        .unwrap_or_else(|r| panic!("deleting again ran: {r:?}"));
    let DeleteOutcome::Done {
        record, partial, ..
    } = again
    else {
        panic!("the purge ran");
    };
    assert!(!partial, "{:?}", record.items);
    assert!(!earlier.exists() && !call.file().exists());
    assert!(!list.exists());
    assert!(!list_lock_path(&list).exists());
    assert!(
        !calls_lock_path(&list).exists(),
        "nothing of the list is left"
    );
}

/// The twin of the one above: no call running, the same delete goes through.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_source_goes_through_when_no_call_runs_on_the_projects_list() {
    let fx = fixture();
    fx.mark_head_pushed();
    let (list, earlier, call) = project_list_with_a_call(&fx);
    call.finish();

    let out = delete_source_answer(&fx)
        .await
        .unwrap_or_else(|r| panic!("the delete ran: {r:?}"));

    let DeleteOutcome::Done {
        record, partial, ..
    } = out
    else {
        panic!("the purge ran");
    };
    assert!(!partial, "{:?}", record.items);
    assert!(!earlier.exists() && !call.file().exists());
    assert!(!list.exists());
}

/// #1042, "Delete project and all its data": the same refusal, the same untouched disk.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_project_refuses_at_once_while_a_call_runs_on_the_projects_list() {
    let fx = fixture();
    let (list, earlier, call) = project_list_with_a_call(&fx);
    let before = snapshot(&state_roots(&fx));

    let answer = call
        .meets(delete_all(&fx.state, &fx.project_id, &delete_all_request()))
        .await;

    let refusal = answer
        .err()
        .expect("a call is in flight: the delete is refused");
    assert_eq!(refusal.message, REFUSAL);
    assert_eq!(
        snapshot(&state_roots(&fx)),
        before,
        "nothing changed on disk"
    );
    assert!(earlier.exists() && list.exists());
    assert!(
        fx.state.projects.get(&fx.project_id).is_some(),
        "the project record is kept"
    );

    call.finish();
    assert_no_orphan(&call.file(), &list, S1, "after the refused project delete");

    let again = delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("deleting again ran: {r:?}"));
    assert!(!again.partial, "{:?}", again.record.items);
    assert!(!earlier.exists() && !call.file().exists() && !list.exists());
}

/// The twin: with no call running, "Delete project and all its data" removes the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn delete_project_goes_through_when_no_call_runs_on_the_projects_list() {
    let fx = fixture();
    let (list, earlier, call) = project_list_with_a_call(&fx);
    call.finish();

    let out = delete_all(&fx.state, &fx.project_id, &delete_all_request())
        .await
        .unwrap_or_else(|r| panic!("the delete ran: {r:?}"));

    assert!(!out.partial, "{:?}", out.record.items);
    assert!(!earlier.exists() && !call.file().exists() && !list.exists());
}

/// The run's own list: a recheck's call writes it without the run's lock, so the run's own
/// "Delete source" can start while that call runs.
fn run_list_with_a_call(fx: &Fx) -> (PathBuf, PathBuf, PathBuf, CallUnderWay) {
    let run_json = put_run(fx, "run-aaaaaaaaaaaa", None);
    let run_dir = run_json.parent().unwrap().to_path_buf();
    let list = crate::session_lists::run_list_path(&run_dir);
    let sink = crate::session_lists::sink_for_run_dir(&run_dir);
    drop(sink.try_record(session(S2)).unwrap());
    let earlier = session_file(fx, "earlier", S2);
    let call = CallUnderWay::start(fx, &sink, S1);
    (run_dir, list, earlier, call)
}

/// #1042 and #1000, a run's own "Delete source".
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_runs_delete_source_refuses_at_once_while_a_call_runs_on_its_list() {
    let fx = fixture();
    let (run_dir, list, earlier, call) = run_list_with_a_call(&fx);
    let before = snapshot(&state_roots(&fx));

    let answer = call
        .meets(delete_run_sessions(&fx.state, "run-aaaaaaaaaaaa"))
        .await;

    let refusal = answer.expect_err("a call is in flight: the delete is refused");
    assert_eq!(refusal.message, REFUSAL);
    assert_eq!(
        snapshot(&state_roots(&fx)),
        before,
        "nothing changed on disk"
    );
    assert!(earlier.exists() && names(&list, S1) && names(&list, S2));

    call.finish();
    assert_no_orphan(&call.file(), &list, S1, "after the refused run delete");

    let again = delete_run_sessions(&fx.state, "run-aaaaaaaaaaaa")
        .await
        .unwrap_or_else(|r| panic!("deleting again ran: {r:?}"));
    assert_eq!(again.removed.files_removed, 2);
    assert!(!earlier.exists() && !call.file().exists());
    assert!(!list.exists() && !calls_lock_path(&list).exists());
    assert!(run_dir.exists(), "the run itself stays");
}

/// The twin: no call, the run's delete removes both files and the list.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_runs_delete_source_goes_through_when_no_call_runs_on_its_list() {
    let fx = fixture();
    let (_run_dir, list, earlier, call) = run_list_with_a_call(&fx);
    call.finish();

    let out = delete_run_sessions(&fx.state, "run-aaaaaaaaaaaa")
        .await
        .unwrap_or_else(|r| panic!("the delete ran: {r:?}"));

    assert_eq!(out.removed.files_removed, 2);
    assert!(!earlier.exists() && !call.file().exists() && !list.exists());
}
