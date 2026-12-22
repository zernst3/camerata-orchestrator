#![allow(clippy::unwrap_used)]
//! A check command's whole process tree stops when its run stops (#867). A manifest check runs
//! under `sh -c`, so what it starts is a grandchild of the engine; a stopped run (its task
//! aborted, its future dropped) must not leave that grandchild running.
#![cfg(unix)]

use std::sync::Arc;

use camerata_checks::subprocess::run_command;
use camerata_test_env::planted::PlantedGrandchild;

async fn dropped_run_leaves_no_grandchild(heartbeat: bool) {
    let mut planted = PlantedGrandchild::new("check-command");
    let script = planted.script();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().to_path_buf();
    let task = tokio::spawn(async move {
        let beat: camerata_liveness::HeartbeatFn = Arc::new(|| {});
        let on_progress = heartbeat.then_some(&beat);
        run_command(&path, "sh", &["-c", &script], on_progress).await
    });
    let pid = tokio::task::block_in_place(|| planted.wait_up());
    task.abort();
    assert!(matches!(task.await, Err(e) if e.is_cancelled()));
    assert!(
        tokio::task::block_in_place(|| planted.gone()),
        "grandchild {pid} of the check command still runs after its run was stopped"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_check_leaves_no_grandchild_running() {
    dropped_run_leaves_no_grandchild(false).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_streaming_check_leaves_no_grandchild_running() {
    dropped_run_leaves_no_grandchild(true).await;
}
