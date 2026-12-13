//! #1042: the saved-run cleanup meets a model call in flight on a run's list. The run is kept and
//! reported failed with the one sentence a delete answers with, nothing is changed on disk, and
//! the next cleanup, after the call has finished, removes the run.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{make_run, prune_runs_report_in, RunStatus};
use camerata_llm::session_sink::{ModelSession, SessionSink, SESSION_LIST_FILE};

const S1: &str = "11111111-1111-4111-8111-111111111111";

const REFUSAL: &str =
    "Not deleted: a model call is using this list right now. Delete again when it has finished.";

fn snapshot(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                out.insert(path.clone(), Vec::new());
                walk(&path, out);
            } else {
                out.insert(path.clone(), std::fs::read(&path).unwrap());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, &mut out);
    out
}

fn three_runs(root: &Path) {
    for id in ["20261003", "20261002", "20261001"] {
        make_run(root, id, "p", "c0", RunStatus::Complete);
    }
}

#[test]
fn the_cleanup_refuses_a_run_with_a_call_in_flight_and_removes_it_next_time() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("runs");
    let claude = tmp.path().join("claude");
    three_runs(&root);
    let old = root.join("20261001");
    let list = old.join(SESSION_LIST_FILE);
    let call = SessionSink::journaled(&list)
        .try_record(ModelSession {
            session_id: S1.to_string(),
            cwd: "/work".to_string(),
            created_at: String::new(),
        })
        .unwrap();
    let file = claude.join("-x").join(format!("{S1}.jsonl"));
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "the prompt, with client source").unwrap();
    let before = snapshot(tmp.path());

    // On a thread, with a deadline only a failure reaches: a cleanup that waited for the call would
    // otherwise never end. The call is let go afterwards so the thread always finishes.
    let (done, finished) = std::sync::mpsc::channel();
    let worker = {
        let (root, claude) = (root.clone(), claude.clone());
        std::thread::spawn(move || {
            let _ = done.send(prune_runs_report_in(&root, "p", 2, Some(&claude)));
        })
    };
    let answer = finished.recv_timeout(std::time::Duration::from_secs(20));
    drop(call);
    worker.join().unwrap();
    let first = answer.expect("the cleanup answered while the call was still in flight");

    assert!(first.deleted.is_empty(), "{first:?}");
    let failed: Vec<&str> = first.failed.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(failed, ["20261001"], "{first:?}");
    assert_eq!(first.failed[0].1, REFUSAL, "{first:?}");
    assert_eq!(snapshot(tmp.path()), before, "nothing changed on disk");

    let second = prune_runs_report_in(&root, "p", 2, Some(&claude));
    assert_eq!(second.deleted, ["20261001"], "{second:?}");
    assert!(!file.exists() && !old.exists());
}

/// The twin: with no call in flight the cleanup removes the oldest run, as it always did.
#[test]
fn the_cleanup_removes_a_run_with_no_call_in_flight() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("runs");
    let claude = tmp.path().join("claude");
    three_runs(&root);
    let old = root.join("20261001");
    drop(
        SessionSink::journaled(old.join(SESSION_LIST_FILE))
            .try_record(ModelSession {
                session_id: S1.to_string(),
                cwd: "/work".to_string(),
                created_at: String::new(),
            })
            .unwrap(),
    );

    let out = prune_runs_report_in(&root, "p", 2, Some(&claude));

    assert_eq!(out.deleted, ["20261001"], "{out:?}");
    assert!(out.failed.is_empty(), "{out:?}");
    assert!(!old.exists());
}
