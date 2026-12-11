#![allow(clippy::unwrap_used)]
//! Stopping a started child stops its whole process tree (#867): each way a child is stopped
//! (a dropped future, a timeout, a cancel, a polite stop, the app's exit, the child's own end)
//! is shown with a planted grandchild that must be gone afterwards. Every wait is on an event
//! (the grandchild's FIFO reaching its end); the helper's ceiling only bounds a failure.
#![cfg(unix)]

use std::process::Stdio;
use std::time::Duration;

use camerata_process_tree::{TreeChild, TreeCommand};
use camerata_test_env::planted::{PlantedGrandchild, CEILING};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

/// `sh -c <the planted script>`: the shell starts the grandchild and waits for it.
fn shell_with(planted: &PlantedGrandchild) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(planted.script());
    cmd
}

/// Wait for the grandchild from a thread the runtime may block.
fn up(planted: &mut PlantedGrandchild) -> i32 {
    tokio::task::block_in_place(|| planted.wait_up())
}

fn gone(planted: &mut PlantedGrandchild) -> bool {
    tokio::task::block_in_place(|| planted.gone())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grandchild_is_gone_after_the_parent_future_is_dropped() {
    let mut planted = PlantedGrandchild::new("dropped-future");
    let mut cmd = shell_with(&planted);
    let task = tokio::spawn(async move {
        let mut child = cmd.spawn_tree().unwrap();
        child.wait().await
    });
    let pid = up(&mut planted);
    // A stopped run aborts its task: the future holding the child is dropped.
    task.abort();
    assert!(task.await.unwrap_err().is_cancelled());
    assert!(
        gone(&mut planted),
        "grandchild {pid} still runs after the future that owned its parent was dropped"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_grandchild_is_gone_after_a_timeout_drops_the_output_wait() {
    let mut planted = PlantedGrandchild::new("timeout");
    // The child starts when output_tree is called, so the grandchild comes up before the wait
    // is polled at all.
    let output = shell_with(&planted).output_tree();
    let pid = up(&mut planted);
    let timed_out = tokio::time::timeout(Duration::from_millis(1), output).await;
    assert!(timed_out.is_err(), "the shell waits for its grandchild");
    assert!(
        gone(&mut planted),
        "grandchild {pid} still runs after the timeout dropped the wait"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_kills_the_whole_group_and_reaps_the_leader() {
    let mut planted = PlantedGrandchild::new("cancel");
    let mut child = shell_with(&planted).spawn_tree().unwrap();
    let pid = up(&mut planted);
    // The ceiling only bounds a failure: a kill that missed the shell leaves it waiting.
    tokio::time::timeout(CEILING, child.kill())
        .await
        .expect("the cancel did not end the shell")
        .unwrap();
    assert!(child.id().is_none(), "the leader is reaped");
    assert!(gone(&mut planted), "grandchild {pid} survived the cancel");
    // The group has ended: another kill has nothing left to do.
    child.kill().await.unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_kill_signals_the_group_without_waiting() {
    let mut planted = PlantedGrandchild::new("start-kill");
    let mut child = shell_with(&planted).spawn_tree().unwrap();
    let pid = up(&mut planted);
    child.start_kill().unwrap();
    assert!(gone(&mut planted), "grandchild {pid} survived start_kill");
    let status = tokio::time::timeout(CEILING, child.wait()).await;
    assert!(!status
        .expect("start_kill did not end the shell")
        .unwrap()
        .success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_polite_stop_reaches_the_grandchild_with_sigterm() {
    let mut planted = PlantedGrandchild::new("terminate");
    // The shell ignores SIGTERM, so only the grace period's SIGKILL ends the leader; the
    // grandchild (`sleep`) ends on the SIGTERM sent to the group.
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("trap '' TERM; {}", planted.script()));
    let mut child = cmd.spawn_tree().unwrap();
    let pid = up(&mut planted);
    tokio::task::block_in_place(|| child.terminate(Duration::from_millis(200)));
    assert!(gone(&mut planted), "grandchild {pid} survived terminate");
    let status = tokio::time::timeout(CEILING, child.wait()).await;
    assert!(!status
        .expect("terminate did not end the shell")
        .unwrap()
        .success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_polite_stop_lets_the_child_finish_its_own_shutdown() {
    // On SIGTERM the shell takes a moment, then writes its last line and exits: a stop that
    // sent no SIGTERM, or killed without waiting the grace, never sees that line.
    let mut child = Command::new("sh")
        .args([
            "-c",
            "trap 'sleep 0.2; echo cleaned; exit 0' TERM; echo ready; while :; do sleep 1; done",
        ])
        .stdout(Stdio::piped())
        .spawn_tree()
        .unwrap();
    let mut lines = BufReader::new(child.take_stdout().expect("stdout was piped")).lines();
    assert_eq!(lines.next_line().await.unwrap().as_deref(), Some("ready"));
    tokio::task::block_in_place(|| child.terminate(CEILING));
    assert_eq!(
        lines.next_line().await.unwrap().as_deref(),
        Some("cleaned"),
        "the child was not given SIGTERM and its grace"
    );
    assert!(child.try_wait().unwrap().is_some(), "terminate reaped it");
}

#[tokio::test(flavor = "multi_thread")]
async fn try_wait_sees_the_end_and_stops_what_the_child_left() {
    let mut planted = PlantedGrandchild::new("try-wait");
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(format!(
        "sh -c 'echo $$; exec sleep 300' > '{}' & exit 3",
        planted.fifo().display()
    ));
    let mut child = cmd.spawn_tree().unwrap();
    let pid = up(&mut planted);
    // The ceiling only bounds a failure: a try_wait that never reports the end loops on.
    let status = tokio::time::timeout(CEILING, async {
        loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("try_wait never reported the end of the shell");
    assert_eq!(status.code(), Some(3));
    assert!(
        gone(&mut planted),
        "grandchild {pid} outlived the shell try_wait saw end"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_pipes_of_a_started_child_can_be_taken() {
    let mut child = Command::new("sh")
        .args([
            "-c",
            "read line; echo \"out:$line\"; echo \"err:$line\" >&2",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn_tree()
        .unwrap();
    let mut stdin = child.take_stdin().expect("stdin was piped");
    stdin.write_all(b"hello\n").await.unwrap();
    drop(stdin);
    let mut out = String::new();
    let mut err = String::new();
    let mut stdout = child.take_stdout().expect("stdout was piped");
    let mut stderr = child.take_stderr().expect("stderr was piped");
    let (read_out, read_err) = tokio::join!(
        stdout.read_to_string(&mut out),
        stderr.read_to_string(&mut err)
    );
    read_out.unwrap();
    read_err.unwrap();
    assert!(child.wait().await.unwrap().success());
    assert_eq!(out, "out:hello\n");
    assert_eq!(err, "err:hello\n");
    assert!(child.take_stdin().is_none(), "a pipe is taken once");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_child_leaves_running_ends_with_it_and_cannot_hold_its_output_open() {
    let mut planted = PlantedGrandchild::new("left-behind");
    // The shell starts the grandchild with the shell's own stdout as well (a pipe the output
    // wait reads), writes a line and exits without waiting for it.
    let mut cmd = Command::new("sh");
    cmd.arg("-c").arg(format!(
        "sh -c 'echo $$ > \"$0\"; exec sleep 300' '{}' & echo started",
        planted.fifo().display()
    ));
    let output = cmd.output_tree();
    let pid = up(&mut planted);
    let out = tokio::time::timeout(CEILING, output)
        .await
        .expect("the output wait outlived the command")
        .unwrap();
    assert!(out.status.success());
    assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "started");
    assert!(
        gone(&mut planted),
        "grandchild {pid} outlived the command that started it"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_child_reports_its_output_and_status_like_command_output() {
    let out = Command::new("sh")
        .args(["-c", "echo out; echo err >&2; exit 3"])
        .output_tree()
        .await
        .unwrap();
    assert_eq!(out.status.code(), Some(3));
    assert_eq!(out.stdout, b"out\n");
    assert_eq!(out.stderr, b"err\n");
    let status = Command::new("sh")
        .args(["-c", "exit 0"])
        .stdout(Stdio::null())
        .status_tree()
        .await
        .unwrap();
    assert!(status.success());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_that_cannot_start_is_an_error() {
    let err = Command::new("/nonexistent/camerata-no-such-program")
        .output_tree()
        .await
        .unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::NotFound);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_child_leads_a_process_group_of_its_own() {
    let child = Command::new("sh")
        .args(["-c", "ps -o pgid= -p $$"])
        .stdout(Stdio::piped())
        .spawn_tree()
        .unwrap();
    let pid = child.id().unwrap();
    let out = wait_output(child).await;
    let pgid: u32 = String::from_utf8_lossy(&out).trim().parse().unwrap();
    assert_eq!(pgid, pid, "the child's group id is its own pid");
    let own = std::process::Command::new("ps")
        .args(["-o", "pgid=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    let own: u32 = String::from_utf8_lossy(&own.stdout).trim().parse().unwrap();
    assert_ne!(pgid, own, "not the group of the process that started it");
}

async fn wait_output(child: TreeChild) -> Vec<u8> {
    child.wait_with_output().await.unwrap().stdout
}
