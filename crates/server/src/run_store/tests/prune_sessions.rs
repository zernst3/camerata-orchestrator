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

/// #940, #1042: a write under way on the run's list (a recheck of the run writes it without the
/// run's lock) is a model call in flight when the cleanup reaches the run. The cleanup refuses the
/// run at once, with its session files and list as they were; once the write has finished the
/// next cleanup removes the listed sessions, the late one too, and then the run.
#[test]
fn cleanup_keeps_a_run_with_a_write_under_way_and_removes_it_with_the_late_session_next_time() {
    use camerata_llm::session_sink::{list_hooks, ListPoint};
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
    let first = AtomicBool::new(true);
    let _hook = list_hooks::set(&list, move |point| {
        if point == ListPoint::Appending && first.swap(false, Ordering::SeqCst) {
            said.send(()).unwrap();
            let _ = wait_go.lock().unwrap().recv();
        }
    });
    let writer = {
        let list = list.clone();
        std::thread::spawn(move || {
            // The call ends with the thread (#1000).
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
    let first_pass = super::prune_runs_report_in(&root, "p", 3, Some(&claude));
    go.send(()).unwrap();
    writer.join().unwrap().unwrap();

    assert_eq!(
        first_pass.deleted,
        ["20261002"],
        "only the run with no call in flight went: {first_pass:?}"
    );
    assert!(
        first_pass
            .failed
            .iter()
            .any(|(id, why)| id == "20261001" && why.starts_with("Not deleted: a model call")),
        "the run with a call in flight is refused: {first_pass:?}"
    );
    assert!(
        files.iter().all(|f| f.exists()),
        "no session file was touched"
    );
    let ids = |l: &Path| -> Vec<String> {
        camerata_llm::session_sink::read_session_list(l)
            .unwrap()
            .into_iter()
            .map(|s| s.session_id)
            .collect()
    };
    assert_eq!(ids(&list), [S1, S3], "no id is lost");

    // The late call's file exists now; the next cleanup removes it with the rest, then the run.
    let late = claude.join("-late").join(format!("{S3}.jsonl"));
    std::fs::create_dir_all(late.parent().unwrap()).unwrap();
    std::fs::write(&late, "the prompt").unwrap();
    let second = super::prune_runs_report_in(&root, "p", 3, Some(&claude));
    assert!(
        second.deleted.contains(&"20261001".to_string()),
        "{second:?}"
    );
    assert!(!late.exists() && files.iter().all(|f| !f.exists()));
    assert!(!root.join("20261001").exists());
}
