//! An agent start's whole process tree stops when the agent is stopped (#867). The `claude`
//! command line starts children of its own (its tools, MCP servers, shells), so each way the
//! streaming helper stops a child must reach a grandchild too: a stopped run (its future
//! dropped) and a stall (the helper's own kill).
#![cfg(unix)]
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use camerata_test_env::planted::PlantedGrandchild;

use super::{stream_subprocess, AgentError};

fn shell(planted: &PlantedGrandchild) -> tokio::process::Command {
    let mut cmd = tokio::process::Command::new("sh");
    cmd.arg("-c").arg(planted.script());
    cmd
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stopped_agent_run_leaves_no_grandchild_running() {
    let mut planted = PlantedGrandchild::new("agent-stopped");
    let cmd = shell(&planted);
    let task = tokio::spawn(stream_subprocess(
        cmd,
        None,
        Duration::from_secs(600),
        Duration::from_secs(600),
    ));
    let pid = tokio::task::block_in_place(|| planted.wait_up());
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(
        tokio::task::block_in_place(|| planted.gone()),
        "grandchild {pid} of the agent still runs after its run was stopped"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stalled_agent_is_stopped_with_everything_it_started() {
    let mut planted = PlantedGrandchild::new("agent-stalled");
    let quiet = planted.fifo().with_file_name("quiet");
    // The shell starts the grandchild and keeps writing lines until the test has seen the
    // grandchild come up, then goes quiet, so the helper's inactivity window ends the run only
    // after the grandchild exists.
    let mut cmd = tokio::process::Command::new("sh");
    cmd.arg("-c").arg(format!(
        "sh -c 'echo $$; exec sleep 300' > '{fifo}' & \
         while [ ! -e '{quiet}' ]; do echo working; sleep 0.02; done; wait",
        fifo = planted.fifo().display(),
        quiet = quiet.display(),
    ));
    let run = tokio::spawn(stream_subprocess(
        cmd,
        None,
        Duration::from_secs(2),
        Duration::from_secs(600),
    ));
    let pid = tokio::task::block_in_place(|| planted.wait_up());
    std::fs::write(&quiet, b"").unwrap();
    let outcome = run.await.unwrap();
    assert!(
        matches!(outcome, Err(AgentError::Stalled { .. })),
        "{outcome:?}"
    );
    assert!(
        tokio::task::block_in_place(|| planted.gone()),
        "grandchild {pid} of the stalled agent still runs after the helper killed it"
    );
}
