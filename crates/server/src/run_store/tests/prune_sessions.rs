//! #889: the saved-run cleanup removes a run's Claude Code session files BEFORE its folder, so
//! the ids on the run's list are never lost with the folder. A run whose sessions cannot all be
//! removed is kept, ids and all, and the cleanup tries it again next time.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use super::{make_run, prune_runs_in_with, RunStatus};
use camerata_llm::session_sink::{ModelSession, SessionSink, SESSION_LIST_FILE};

const S1: &str = "11111111-1111-4111-8111-111111111111";
const S2: &str = "22222222-2222-4222-8222-222222222222";

/// Five complete runs of project `p`; the oldest, `20261001`, names `ids` on its own list, and
/// each id has a session file under `claude/<folder>/`.
fn five_runs(root: &Path, claude: &Path, ids: &[(&str, &str)]) -> Vec<PathBuf> {
    for id in ["20261005", "20261004", "20261003", "20261002", "20261001"] {
        make_run(root, id, "p", "c0", RunStatus::Complete);
    }
    let sink = SessionSink::journaled(root.join("20261001").join(SESSION_LIST_FILE));
    let mut files = Vec::new();
    for (folder, id) in ids {
        sink.try_record(ModelSession {
            session_id: (*id).to_string(),
            cwd: "/work".to_string(),
            created_at: String::new(),
        })
        .unwrap();
        let dir = claude.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{id}.jsonl"));
        std::fs::write(&file, "prompt with client source").unwrap();
        files.push(file);
    }
    files
}

#[test]
fn cleanup_removes_a_runs_session_files_before_its_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, claude) = (tmp.path().join("runs"), tmp.path().join("claude"));
    let files = five_runs(&root, &claude, &[("-a", S1), ("-b", S2)]);
    let deleted = prune_runs_in_with(&root, "p", 3, Some(&claude));
    assert_eq!(deleted, ["20261002", "20261001"]);
    assert!(files.iter().all(|f| !f.exists()), "the session files went");
    assert!(!root.join("20261001").exists(), "and then the folder");
}

#[test]
fn cleanup_keeps_a_run_whose_session_cannot_be_removed_and_finishes_it_next_time() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, claude) = (tmp.path().join("runs"), tmp.path().join("claude"));
    let files = five_runs(&root, &claude, &[("-a", S1), ("-b", S2)]);
    let stuck_dir = files[1].parent().unwrap().to_path_buf();
    std::fs::set_permissions(&stuck_dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let deleted = prune_runs_in_with(&root, "p", 3, Some(&claude));
    std::fs::set_permissions(&stuck_dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(
        !deleted.contains(&"20261001".to_string()),
        "the run is kept: {deleted:?}"
    );
    assert!(root.join("20261001").join("run.json").exists());
    assert!(
        root.join("20261001").join(SESSION_LIST_FILE).exists(),
        "its list, with every id, is kept"
    );
    assert!(files[1].exists(), "the stuck session file is still there");

    let again = prune_runs_in_with(&root, "p", 3, Some(&claude));
    assert!(again.contains(&"20261001".to_string()), "{again:?}");
    assert!(files.iter().all(|f| !f.exists()));
}

#[test]
fn cleanup_keeps_a_run_that_names_sessions_when_there_is_no_session_folder() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, claude) = (tmp.path().join("runs"), tmp.path().join("claude"));
    five_runs(&root, &claude, &[("-a", S1)]);
    let deleted = prune_runs_in_with(&root, "p", 3, None);
    assert!(!deleted.contains(&"20261001".to_string()), "{deleted:?}");
    assert!(root.join("20261001").join(SESSION_LIST_FILE).exists());
}

#[test]
fn cleanup_keeps_a_run_whose_list_cannot_be_read() {
    let tmp = tempfile::tempdir().unwrap();
    let (root, claude) = (tmp.path().join("runs"), tmp.path().join("claude"));
    let files = five_runs(&root, &claude, &[("-a", S1), ("-b", S2)]);
    let list = root.join("20261001").join(SESSION_LIST_FILE);
    let good = std::fs::read_to_string(&list).unwrap();
    std::fs::write(&list, format!("not json\n{good}")).unwrap();
    let deleted = prune_runs_in_with(&root, "p", 3, Some(&claude));
    assert!(!deleted.contains(&"20261001".to_string()), "{deleted:?}");
    assert!(files.iter().all(|f| f.exists()), "nothing was removed");
}

#[test]
fn a_run_with_no_list_is_cleaned_up_as_before() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("runs");
    for id in ["20261005", "20261004", "20261003", "20261002", "20261001"] {
        make_run(&root, id, "p", "c0", RunStatus::Complete);
    }
    let deleted = prune_runs_in_with(&root, "p", 3, None);
    assert_eq!(deleted, ["20261002", "20261001"]);
}

/// #940: a session listed while the cleanup removes the run (a recheck of the run writes to its
/// list without the run's lock) is never lost with the folder. The write is put part way through
/// (the list open, about to append) when the cleanup reaches the run; the cleanup waits for it
/// under the list's lock, re-reads the list, finds the new id and keeps the run.
#[test]
fn cleanup_keeps_a_run_whose_list_names_a_session_written_while_it_was_removed() {
    use camerata_llm::session_sink::{list_hooks, ListPoint, ListRole};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Mutex};

    const S3: &str = "33333333-3333-4333-8333-333333333333";
    let tmp = tempfile::tempdir().unwrap();
    let (root, claude) = (tmp.path().join("runs"), tmp.path().join("claude"));
    let files = five_runs(&root, &claude, &[("-a", S1)]);
    let list = root.join("20261001").join(SESSION_LIST_FILE);

    let (said, heard) = mpsc::channel::<()>();
    let (go, wait_go) = mpsc::channel::<()>();
    let wait_go = Mutex::new(wait_go);
    let let_go = go.clone();
    let first = AtomicBool::new(true);
    let _hook = list_hooks::set(&list, move |point| match point {
        ListPoint::Appending if first.swap(false, Ordering::SeqCst) => {
            said.send(()).unwrap();
            let _ = wait_go.lock().unwrap().recv();
        }
        ListPoint::Waiting(ListRole::Delete) => {
            let _ = let_go.send(());
        }
        _ => {}
    });
    let writer = {
        let list = list.clone();
        std::thread::spawn(move || {
            // The call ends with the thread (#1000): a delete waits for a call in flight.
            SessionSink::journaled(list)
                .try_record(ModelSession {
                    session_id: S3.to_string(),
                    cwd: "/work".to_string(),
                    created_at: String::new(),
                })
                .map(drop)
        })
    };
    heard.recv().unwrap();
    let deleted = prune_runs_in_with(&root, "p", 3, Some(&claude));
    let _ = go.send(());
    writer.join().unwrap().unwrap();

    assert!(files.iter().all(|f| !f.exists()), "the listed session went");
    assert!(
        !deleted.contains(&"20261001".to_string()),
        "the run that names a new session is kept: {deleted:?}"
    );
    let ids: Vec<String> = camerata_llm::session_sink::read_session_list(&list)
        .unwrap()
        .into_iter()
        .map(|s| s.session_id)
        .collect();
    assert_eq!(ids, [S1, S3], "no id is lost");
}
