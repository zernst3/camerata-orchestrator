//! A turn that streams tells its watcher while it runs (#984), on both legs. The scan job's live
//! view warns of a stall after two minutes with no activity; a call is recorded only when it
//! ends, so these legs must tell the watcher ([`crate::turn_progress::TurnProgress`]) as content
//! arrives. Keepalives (an API `ping`, a command line `system` record) never count, so a turn
//! that prints only those still reads as silent.
//!
//! The command line leg reads a scripted stand-in for `claude`; the API leg reads a scripted
//! body on a paused clock, and the whole API leg runs against a local mock server. No model is
//! called.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::sse::fixtures::{event, finish, start, text};
use crate::sse::{read_stream, ChunkSource, SseAccumulator, StreamEnd};
use crate::turn_progress::TurnProgress;

/// A watcher that counts what it is told.
fn counting() -> (TurnProgress, Arc<AtomicUsize>) {
    let told = Arc::new(AtomicUsize::new(0));
    let seen = told.clone();
    let progress = TurnProgress::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    });
    (progress, told)
}

fn spawn_scripted_cli(script: &str) -> camerata_process_tree::TreeChild {
    use camerata_process_tree::TreeCommand;
    tokio::process::Command::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn_tree()
        .expect("spawn the scripted stand-in for `claude`")
}

const DELTA: &str = r#"{"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"x"}}}"#;
const KEEPALIVE: &str = r#"{"type":"system","subtype":"status"}"#;
const RATE_LIMIT: &str =
    r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning"}}"#;
/// Printed last before the result: the capture below sees it while the call is still open.
const MARK: &str = r#"{"type":"system","subtype":"mark"}"#;
const RESULT: &str = r#"{"type":"result","is_error":false,"result":"FINAL","usage":{"input_tokens":5,"output_tokens":2}}"#;

/// What the watcher had been told when the stand-in printed [`MARK`] (before its result, so
/// while the call was open), reading a stand-in that prints `records` first.
async fn told_before_the_call_ended(records: &[&str]) -> usize {
    let mut script = String::new();
    for r in records {
        script.push_str(&format!("printf '%s\\n' '{r}'\n"));
    }
    script.push_str(&format!(
        "printf '%s\\n' '{MARK}'\nprintf '%s\\n' '{RESULT}'\n"
    ));
    let (progress, told) = counting();
    let at_mark = Arc::new(Mutex::new(None));
    let seen = at_mark.clone();
    let counter = told.clone();
    let mut capture = move |line: &str| {
        if line.contains("\"mark\"") {
            *seen.lock().unwrap() = Some(counter.load(Ordering::SeqCst));
        }
    };
    let resp = read_cli_stream_capturing(
        spawn_scripted_cli(&script),
        "m",
        Duration::from_secs(30),
        Duration::from_secs(30),
        &mut |_| {},
        Some(&mut capture),
        Some(&progress),
    )
    .await
    .expect("the stand-in answers");
    assert_eq!(resp.text, "FINAL");
    let told_at_mark = at_mark.lock().unwrap().expect("the mark was read");
    told_at_mark
}

#[tokio::test]
async fn the_command_line_leg_tells_the_watcher_as_content_streams_in_a_turn() {
    let told = told_before_the_call_ended(&[DELTA, DELTA, DELTA]).await;
    assert!(
        told >= 1,
        "three content deltas streamed and the call was still open, but the watcher was told \
         {told} times: a long turn would read as a stall"
    );
}

#[tokio::test]
async fn keepalives_on_the_command_line_leg_are_not_progress() {
    let told = told_before_the_call_ended(&[KEEPALIVE, RATE_LIMIT, KEEPALIVE]).await;
    assert_eq!(told, 0, "keepalive records told the watcher {told} times");
}

/// A body that waits `gap` of the (paused) clock before each chunk and notes, before each one,
/// how often the watcher had been told so far.
struct Held {
    chunks: std::collections::VecDeque<String>,
    gap: Duration,
    told: Arc<AtomicUsize>,
    before_each: Vec<usize>,
}

#[async_trait::async_trait]
impl ChunkSource for Held {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        let Some(chunk) = self.chunks.pop_front() else {
            return Ok(None);
        };
        tokio::time::sleep(self.gap).await;
        self.before_each.push(self.told.load(Ordering::SeqCst));
        Ok(Some(chunk.into_bytes()))
    }
}

fn ping() -> String {
    event("ping", &json!({"type":"ping"}))
}

/// Read `chunks`, each one a minute of the paused clock after the last (four minutes in all,
/// past the two minute stall window), and return what the watcher had been told before each
/// chunk and in all.
async fn read_a_held_turn(chunks: Vec<String>) -> (Vec<usize>, usize) {
    let (progress, told) = counting();
    let mut src = Held {
        chunks: chunks.into(),
        gap: Duration::from_secs(60),
        told: told.clone(),
        before_each: Vec::new(),
    };
    let mut acc = SseAccumulator::noting(Some(progress));
    let end = read_stream(&mut src, Duration::from_secs(120), &mut acc, &mut |_| {}).await;
    assert_eq!(end, StreamEnd::Finished);
    (src.before_each, told.load(Ordering::SeqCst))
}

#[tokio::test(start_paused = true)]
async fn the_api_leg_tells_the_watcher_through_a_turn_held_past_the_stall_window() {
    let (before_each, total) =
        read_a_held_turn(vec![start(10), text("a"), text("b"), finish("end_turn", 3)]).await;
    assert_eq!(
        before_each,
        [0, 1, 2, 3],
        "each content event a minute apart must reach the watcher while the turn runs"
    );
    assert_eq!(total, 4);
}

#[tokio::test(start_paused = true)]
async fn pings_on_the_api_leg_are_not_progress() {
    let (_, total) = read_a_held_turn(vec![
        ping(),
        ping(),
        ping(),
        event("message_stop", &json!({"type":"message_stop"})),
    ])
    .await;
    assert_eq!(total, 0, "pings told the watcher {total} times");
}

/// The whole API leg: an [`Llm`] with a watcher attached tells it while the reply streams.
#[tokio::test]
async fn an_llm_with_a_watcher_tells_it_from_the_api_leg() {
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};
    let server = MockServer::start().await;
    let body = format!("{}{}{}", start(10), text("hello"), finish("end_turn", 2));
    Mock::given(method("POST"))
        .and(path("/v1/messages"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(body.into_bytes(), "text/event-stream"),
        )
        .mount(&server)
        .await;
    let (progress, told) = counting();
    let llm = Llm::for_backend(Backend::Api, Some("sk-test".to_string()))
        .with_messages_url(format!("{}/v1/messages", server.uri()))
        .with_turn_progress(progress);
    let resp = llm
        .complete(
            LlmRequest::new("scan this")
                .with_model("claude-sonnet-5-5")
                .with_max_tokens(100),
        )
        .await
        .expect("the mock answers");
    assert_eq!(resp.text, "hello");
    assert!(
        told.load(Ordering::SeqCst) >= 1,
        "the reply streamed and the watcher was never told"
    );
}
