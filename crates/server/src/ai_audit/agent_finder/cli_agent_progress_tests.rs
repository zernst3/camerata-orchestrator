//! The command line transport moves the run's activity clock while a piece works (#195). On this
//! transport a whole piece is one call, up to many minutes long; the live view warns of a stall
//! after two minutes with no activity, so the transport reads the call's stream as it arrives
//! and a record that shows the model at work counts as activity. A call that prints nothing, or
//! only keepalive records, moves nothing: it still reads as a stall (fail closed).
//!
//! Against a stand-in `claude` program that prints records on a timer; no model is called.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use super::super::{Piece, PieceAgent, PieceLimits, Room};
use super::{CliPieceAgent, EngagementKind};
use crate::ai_audit::UsageMeter;
use crate::jobs::JobStore;

const MODEL: &str = "claude-fable-5-2";

/// A record the model prints while it works (one assistant turn).
const WORKING: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"reading"}],"usage":{"input_tokens":10,"output_tokens":5}}}"#;

/// A keepalive record: printed while a call waits, for example behind a rate limit.
const KEEPALIVE: &str = r#"{"type":"system","subtype":"status"}"#;

const RESULT: &str = r#"{"type":"result","subtype":"success","is_error":false,"result":"done","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":5,"cache_read_input_tokens":0,"cache_creation_input_tokens":0}}"#;

/// How the stand-in spends the call: 30 records 100 ms apart (`Some`), or 3 seconds of silence.
fn program(dir: &Path, record: Option<&str>) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let body = match record {
        Some(r) => format!(
            "i=0\nwhile [ $i -lt 30 ]; do printf '%s\\n' '{r}'; sleep 0.1; i=$((i+1)); done"
        ),
        None => "sleep 3".to_string(),
    };
    let script = format!("#!/bin/sh\ncat > /dev/null\n{body}\nprintf '%s\\n' '{RESULT}'\n");
    let bin = dir.join("claude");
    std::fs::write(&bin, script).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn room() -> Room {
    let piece = Piece {
        key: "acme/app#1:00000000".into(),
        unit: "acme/app".into(),
        files: vec!["src/a.rs".into()],
    };
    let files = vec![("src/a.rs".to_string(), "fn a() {}\n".to_string())];
    Room::build(&piece, &files, "# checklist\n").room
}

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

/// The job's idle time two seconds into a call whose stand-in prints `record` (or nothing).
async fn idle_two_seconds_in(record: Option<&str>) -> u128 {
    let dir = tempfile::tempdir().unwrap();
    let jobs = JobStore::new();
    let id = jobs.create("scan", None);
    let meter = Arc::new(UsageMeter::default());
    meter.follow_job(&jobs, &id);
    let agent = CliPieceAgent::new(MODEL, dir.path().join("work"), EngagementKind::Internal)
        .with_program(program(dir.path(), record))
        .with_meter(meter)
        .with_progress_tick(Duration::from_millis(100));
    let room = room();
    let limits = PieceLimits::for_piece(2, 1.0);
    let sample = async {
        tokio::time::sleep(Duration::from_secs(2)).await;
        jobs.idle_ms(&id, now_ms()).unwrap()
    };
    let (run, idle) = tokio::join!(agent.run(&room, "THE BRIEF", &limits), sample);
    run.expect("the call ran");
    idle
}

#[tokio::test]
async fn a_piece_that_prints_its_work_keeps_the_job_active_while_the_call_runs() {
    let idle = idle_two_seconds_in(Some(WORKING)).await;
    assert!(
        idle < 1_000,
        "two seconds into a call that prints a record every 100 ms, the job was idle for {idle} ms"
    );
}

#[tokio::test]
async fn a_silent_call_or_one_that_prints_only_keepalives_still_ages_the_job() {
    for record in [None, Some(KEEPALIVE)] {
        let idle = idle_two_seconds_in(record).await;
        assert!(
            idle >= 1_800,
            "a call that prints {record:?} moved the activity clock: idle only {idle} ms"
        );
    }
}
