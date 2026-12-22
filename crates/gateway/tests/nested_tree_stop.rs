#![allow(clippy::unwrap_used)]
//! A stop of the lead agent reaches what the gateway's delegates started (#867).
//!
//! In a fleet run the lead `claude` leads a process group of its own and starts this gateway
//! as its MCP server, so the gateway is in the lead's group. A `delegate` call starts the
//! delegate `claude` through the process tree too, which gives it a group of its own: the lead's
//! group stop cannot see it. The gateway therefore stops its own trees when the lead's stop
//! reaches it (SIGTERM to the lead's group) and when its stdin ends (the lead is gone).
//!
//! Each test runs the real gateway binary under a stand-in lead (`sh`), makes one real
//! `delegate` call, and lets a stub `claude` (named by `CAMERATA_CLAUDE_PROGRAM`) plant a
//! grandchild. The grandchild must be gone after the lead's stop, after the lead dies on its
//! own, and after the gateway's stdin ends. Every wait is on an event; [`CEILING`] only bounds a failure.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::process::Stdio;

use camerata_process_tree::{TreeChild, TreeCommand};
use camerata_test_env::planted::{PlantedGrandchild, CEILING};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines};
use tokio::process::{ChildStdin, ChildStdout};

/// A run of the lead with the gateway under it, its MCP pipes held by the test.
struct Lead {
    lead: Option<TreeChild>,
    stdin: Option<ChildStdin>,
    stdout: Lines<BufReader<ChildStdout>>,
    dir: PathBuf,
}

impl Drop for Lead {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Start the stand-in lead: `sh` leads the group and starts the gateway in it, with the
/// gateway's stdin and stdout on the test's pipes (as `claude` starts its MCP servers).
fn start_lead(planted: &PlantedGrandchild, tag: &str) -> Lead {
    let dir = std::env::temp_dir().join(format!("cam-gw-nested-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("worktree")).unwrap();
    // The stub delegate: it plants the grandchild and waits for it, like a `claude` running a
    // tool. Its prompt arrives on stdin and is never read.
    let stub = dir.join("claude-stub");
    std::fs::write(&stub, format!("#!/bin/sh\n{}\n", planted.script())).unwrap();
    make_executable(&stub);

    let gateway = env!("CARGO_BIN_EXE_camerata-gateway");
    let models = r#"{"fast":"stub-fast","balanced":"stub-balanced","strongest":"stub-strongest"}"#;
    let mut lead = tokio::process::Command::from(camerata_test_env::offline_command("sh"));
    lead.arg("-c")
        // dash gives a background command /dev/null as stdin, so the gateway reads the
        // lead's stdin through descriptor 3.
        .arg(r#"exec 3<&0; "$0" --delegate-models "$1" <&3 & wait"#)
        .arg(gateway)
        .arg(models)
        .env("CAMERATA_WORKTREE_ROOT", dir.join("worktree"))
        .env("CAMERATA_STATE_DIR", dir.join("state"))
        .env("CAMERATA_DELEGATE_ENABLED", "1")
        .env("CAMERATA_GATEWAY_BIN", gateway)
        .env("CAMERATA_CLAUDE_PROGRAM", &stub)
        .env_remove("CAMERATA_RULES_FILE")
        .env_remove("CAMERATA_GATE_EVENTS_FILE")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut lead = lead.spawn_tree().unwrap();
    let stdin = lead.take_stdin().unwrap();
    let stdout = BufReader::new(lead.take_stdout().unwrap()).lines();
    Lead {
        lead: Some(lead),
        stdin: Some(stdin),
        stdout,
        dir,
    }
}

fn make_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Initialize the MCP session and make one `delegate` call; the stub's grandchild comes up.
async fn delegate_once(run: &mut Lead, planted: &mut PlantedGrandchild) -> i32 {
    let init = serde_json::json!({
        "jsonrpc": "2.0", "id": 1, "method": "initialize",
        "params": {
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "nested-tree-stop-test", "version": "0.0.0" }
        }
    });
    send(run, &init).await;
    let line = tokio::time::timeout(CEILING, run.stdout.next_line())
        .await
        .expect("no initialize response from the gateway")
        .unwrap()
        .expect("the gateway closed its output before answering");
    let answer: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert!(
        answer.get("result").is_some(),
        "initialize failed: {answer}"
    );
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {
            "name": "delegate",
            "arguments": { "subtask": "plant the grandchild", "tier": "fast" }
        }
    });
    send(run, &call).await;
    tokio::task::block_in_place(|| planted.wait_up())
}

async fn send(run: &mut Lead, message: &serde_json::Value) {
    let stdin = run.stdin.as_mut().unwrap();
    stdin
        .write_all(format!("{message}\n").as_bytes())
        .await
        .unwrap();
    stdin.flush().await.unwrap();
}

fn gone(planted: &mut PlantedGrandchild) -> bool {
    tokio::task::block_in_place(|| planted.gone())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_of_the_lead_reaches_what_a_delegate_started() {
    let mut planted = PlantedGrandchild::new("gw-lead-stop");
    let mut run = start_lead(&planted, "lead-stop");
    let pid = delegate_once(&mut run, &mut planted).await;
    // The lead's stop: its owner is dropped (a stopped run). The gateway's stdin stays open,
    // so only the stop itself can reach the delegate.
    drop(run.lead.take());
    assert!(
        gone(&mut planted),
        "grandchild {pid} of a delegate still runs after the lead was stopped"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_lead_that_dies_on_its_own_leaves_no_delegate_running() {
    let mut planted = PlantedGrandchild::new("gw-lead-crash");
    let mut run = start_lead(&planted, "lead-crash");
    let pid = delegate_once(&mut run, &mut planted).await;
    // The lead crashes: only its own process dies, and its end of the gateway's input closes
    // with it. Its owner then sees the lead end, as the agent's stream does, and ends what the
    // lead left in its group: the gateway.
    let mut lead = run.lead.take().unwrap();
    let lead_pid = lead.id().unwrap().to_string();
    let killed = std::process::Command::new("kill")
        .args(["-KILL", &lead_pid])
        .status()
        .unwrap();
    assert!(killed.success());
    drop(run.stdin.take());
    tokio::time::timeout(CEILING, lead.wait())
        .await
        .expect("the owner's wait outlived the lead")
        .unwrap();
    assert!(
        gone(&mut planted),
        "grandchild {pid} of a delegate still runs after the lead died"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_the_gateways_input_stops_what_a_delegate_started() {
    let mut planted = PlantedGrandchild::new("gw-input-end");
    let mut run = start_lead(&planted, "input-end");
    let pid = delegate_once(&mut run, &mut planted).await;
    // The lead is gone without a stop reaching the gateway (it crashed, or was killed alone):
    // all the gateway sees is the end of its input. The lead's own process stays as it is.
    drop(run.stdin.take());
    assert!(
        gone(&mut planted),
        "grandchild {pid} of a delegate still runs after the gateway's input ended"
    );
}
