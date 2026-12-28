//! The agent finder's streamed turn (#984): the events fold into the very message a plain reply
//! carries, every content event tells the turn's watcher as it arrives, a `ping` does not, and a
//! stream that cannot be folded faithfully fails closed. Scripted bodies on a paused clock and a
//! local listener; no provider is called.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use camerata_llm::TurnProgress;
use serde_json::{json, Value};

use super::*;

fn sse(kind: &str, data: &Value) -> String {
    format!("event: {kind}\ndata: {data}\n\n")
}

fn message_start() -> String {
    sse(
        "message_start",
        &json!({"type":"message_start","message":{
            "id":"msg_1","type":"message","role":"assistant","model":"claude-fable-5-2",
            "content":[],"stop_reason":null,"stop_sequence":null,
            "usage":{"input_tokens":1200,"output_tokens":1,
                     "cache_read_input_tokens":300,"cache_creation_input_tokens":0}}}),
    )
}

fn block_start(index: usize, block: &Value) -> String {
    sse(
        "content_block_start",
        &json!({"type":"content_block_start","index":index,"content_block":block}),
    )
}

fn delta(index: usize, delta: &Value) -> String {
    sse(
        "content_block_delta",
        &json!({"type":"content_block_delta","index":index,"delta":delta}),
    )
}

fn block_stop(index: usize) -> String {
    sse(
        "content_block_stop",
        &json!({"type":"content_block_stop","index":index}),
    )
}

fn message_end(stop_reason: &str, output: u64) -> String {
    format!(
        "{}{}",
        sse(
            "message_delta",
            &json!({"type":"message_delta","delta":{"stop_reason":stop_reason,"stop_sequence":null},
                    "usage":{"output_tokens":output}}),
        ),
        sse("message_stop", &json!({"type":"message_stop"}))
    )
}

fn ping() -> String {
    sse("ping", &json!({"type":"ping"}))
}

/// A turn with thinking, text and a tool call whose input arrives in three parts.
fn tool_turn() -> Vec<String> {
    vec![
        message_start(),
        block_start(0, &json!({"type":"thinking","thinking":"","signature":""})),
        delta(0, &json!({"type":"thinking_delta","thinking":"Read a.rs "})),
        delta(0, &json!({"type":"thinking_delta","thinking":"first."})),
        delta(0, &json!({"type":"signature_delta","signature":"sig-abc"})),
        block_stop(0),
        block_start(1, &json!({"type":"text","text":""})),
        ping(),
        delta(1, &json!({"type":"text_delta","text":"Reading "})),
        delta(1, &json!({"type":"text_delta","text":"now."})),
        block_stop(1),
        block_start(
            2,
            &json!({"type":"tool_use","id":"toolu_1","name":"Read","input":{}}),
        ),
        delta(2, &json!({"type":"input_json_delta","partial_json":""})),
        delta(
            2,
            &json!({"type":"input_json_delta","partial_json":"{\"file_path\": "}),
        ),
        delta(
            2,
            &json!({"type":"input_json_delta","partial_json":"\"src/a.rs\"}"}),
        ),
        block_stop(2),
        message_end("tool_use", 87),
    ]
}

/// The message a plain (not streamed) reply carries for [`tool_turn`].
fn plain_tool_turn() -> Value {
    json!({
        "id":"msg_1","type":"message","role":"assistant","model":"claude-fable-5-2",
        "content":[
            {"type":"thinking","thinking":"Read a.rs first.","signature":"sig-abc"},
            {"type":"text","text":"Reading now."},
            {"type":"tool_use","id":"toolu_1","name":"Read","input":{"file_path":"src/a.rs"}}
        ],
        "stop_reason":"tool_use","stop_sequence":null,
        "usage":{"input_tokens":1200,"output_tokens":87,
                 "cache_read_input_tokens":300,"cache_creation_input_tokens":0}
    })
}

/// A body that waits `gap` of the clock before each chunk and notes, before each one, how often
/// the watcher had been told so far.
struct Held {
    chunks: VecDeque<String>,
    gap: Duration,
    told: Arc<AtomicUsize>,
    before_each: Vec<usize>,
    ending: Option<ChunkError>,
}

impl Held {
    fn new(chunks: Vec<String>, gap: Duration, told: &Arc<AtomicUsize>) -> Self {
        Self {
            chunks: chunks.into(),
            gap,
            told: told.clone(),
            before_each: Vec::new(),
            ending: None,
        }
    }
}

#[async_trait::async_trait]
impl FinderChunks for Held {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, ChunkError> {
        let Some(chunk) = self.chunks.pop_front() else {
            return match self.ending.take() {
                Some(e) => Err(e),
                None => Ok(None),
            };
        };
        tokio::time::sleep(self.gap).await;
        self.before_each.push(self.told.load(Ordering::SeqCst));
        Ok(Some(chunk.into_bytes()))
    }
}

fn counting() -> (TurnProgress, Arc<AtomicUsize>) {
    let told = Arc::new(AtomicUsize::new(0));
    let seen = told.clone();
    (
        TurnProgress::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        }),
        told,
    )
}

async fn fold(chunks: Vec<String>) -> Result<Value, AnthropicPostError> {
    let told = Arc::new(AtomicUsize::new(0));
    read_finder_stream(&mut Held::new(chunks, Duration::ZERO, &told), None).await
}

#[tokio::test]
async fn a_streamed_turn_folds_into_the_message_a_plain_reply_carries() {
    let message = fold(tool_turn()).await.expect("the turn folds");
    assert_eq!(message, plain_tool_turn());
    // Byte by byte, the same: the event boundaries never matter.
    let whole: String = tool_turn().concat();
    let bytes: Vec<String> = whole.chars().map(String::from).collect();
    assert_eq!(fold(bytes).await.expect("folds"), plain_tool_turn());
}

#[tokio::test]
async fn the_folded_turn_reads_as_the_plain_reply_does() {
    let started = std::time::Instant::now();
    let told = Arc::new(AtomicUsize::new(0));
    let reply = reply_from_stream(
        &mut Held::new(tool_turn(), Duration::ZERO, &told),
        "claude-fable-5-2",
        started,
        None,
    )
    .await
    .expect("a reply");
    let plain = reply_from_message(plain_tool_turn(), "claude-fable-5-2", started).expect("plain");
    let read = |text: &str| serde_json::from_str::<Value>(text).expect("JSON");
    assert_eq!(read(&reply.text), read(&plain.text));
    assert_eq!(reply.input_tokens, Some(1200));
    assert_eq!(reply.output_tokens, Some(87));
    assert_eq!(reply.cache_read_input_tokens, 300);
}

/// #984: a turn held open for four minutes of the (paused) clock, past the live view's two
/// minute stall window, tells its watcher as each content event arrives, not once at the end.
#[tokio::test(start_paused = true)]
async fn each_content_event_of_a_held_turn_tells_the_watcher_as_it_arrives() {
    let (progress, told) = counting();
    let chunks = vec![
        message_start(),
        block_start(0, &json!({"type":"text","text":""})),
        delta(0, &json!({"type":"text_delta","text":"a"})),
        delta(0, &json!({"type":"text_delta","text":"b"})),
        block_stop(0),
        message_end("end_turn", 2),
    ];
    let mut src = Held::new(chunks, Duration::from_secs(48), &told);
    read_finder_stream(&mut src, Some(&progress))
        .await
        .expect("the turn folds");
    assert_eq!(src.before_each, [0, 1, 2, 3, 4, 5]);
    assert_eq!(told.load(Ordering::SeqCst), 6);
}

#[tokio::test(start_paused = true)]
async fn pings_and_the_end_of_the_message_are_not_progress() {
    let (progress, told) = counting();
    let mut chunks = vec![ping(), ping(), ping()];
    chunks.push(sse("message_stop", &json!({"type":"message_stop"})));
    let mut src = Held::new(chunks, Duration::from_secs(60), &told);
    let _ = read_finder_stream(&mut src, Some(&progress)).await;
    assert_eq!(told.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_delta_the_fold_does_not_know_fails_the_turn_closed() {
    let mut chunks = tool_turn();
    chunks.insert(9, delta(1, &json!({"type":"brand_new_delta","stuff":"x"})));
    let err = fold(chunks)
        .await
        .expect_err("an unknown delta is never dropped");
    assert!(
        matches!(&err, AnthropicPostError::BadReply(why) if why.contains("brand_new_delta")),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_tool_input_that_is_not_json_fails_the_turn_closed() {
    let chunks = vec![
        message_start(),
        block_start(
            0,
            &json!({"type":"tool_use","id":"t","name":"Read","input":{}}),
        ),
        delta(
            0,
            &json!({"type":"input_json_delta","partial_json":"{\"file_path\": "}),
        ),
        block_stop(0),
        message_end("tool_use", 5),
    ];
    let err = fold(chunks).await.expect_err("bad input");
    assert!(
        matches!(&err, AnthropicPostError::BadReply(why) if why.contains("stop reason: tool_use")),
        "{err:?}"
    );
}

/// A tool call the reply ends in: its input is not whole, and its block is closed or not.
fn unfinished_tool_call(closed: bool, stop_reason: &str) -> Vec<String> {
    let mut chunks = vec![
        message_start(),
        block_start(0, &json!({"type":"text","text":""})),
        delta(0, &json!({"type":"text_delta","text":"Writing."})),
        block_stop(0),
        block_start(
            1,
            &json!({"type":"tool_use","id":"t","name":"Write","input":{}}),
        ),
        delta(
            1,
            &json!({"type":"input_json_delta","partial_json":"{\"content\": \"half"}),
        ),
    ];
    if closed {
        chunks.push(block_stop(1));
    }
    chunks.push(message_end(stop_reason, 5));
    chunks
}

/// Found by the first full click-through: such a reply ended a whole part of the inspection. It is
/// a cut off reply like any other, and the finder asks the model to go on.
#[tokio::test]
async fn a_tool_call_cut_off_at_the_token_limit_is_a_cut_off_reply() {
    for closed in [false, true] {
        let message = fold(unfinished_tool_call(closed, "max_tokens"))
            .await
            .unwrap_or_else(|e| panic!("closed {closed}: {e:?}"));
        assert_eq!(message["stop_reason"], "max_tokens");
        assert_eq!(message["content"][0]["text"], "Writing.");
        assert_eq!(message["content"][1]["input"], json!({}), "closed {closed}");
    }
}

/// The context window was full in the middle of a tool call: the same request would end the same
/// way, so this is no damaged reply that is asked for again.
#[tokio::test]
async fn a_tool_call_cut_off_by_a_full_context_window_is_no_damaged_reply() {
    for closed in [false, true] {
        let message = fold(unfinished_tool_call(
            closed,
            "model_context_window_exceeded",
        ))
        .await
        .unwrap_or_else(|e| panic!("closed {closed}: {e:?}"));
        assert_eq!(message["stop_reason"], "model_context_window_exceeded");
        assert_eq!(message["content"][1]["input"], json!({}), "closed {closed}");
    }
}

#[tokio::test]
async fn an_unfinished_tool_call_of_a_reply_that_was_not_cut_off_still_fails_closed() {
    for closed in [false, true] {
        let err = fold(unfinished_tool_call(closed, "tool_use"))
            .await
            .expect_err("never a call with part of its input missing");
        assert!(
            matches!(&err, AnthropicPostError::BadReply(why) if why.contains("stop reason: tool_use")),
            "closed {closed}: {err:?}"
        );
    }
}

#[tokio::test]
async fn a_stream_that_breaks_after_the_start_may_have_been_billed() {
    let told = Arc::new(AtomicUsize::new(0));
    let mut src = Held::new(tool_turn()[..4].to_vec(), Duration::ZERO, &told);
    src.ending = Some(ChunkError::Broken("connection reset".into()));
    let err = read_finder_stream(&mut src, None)
        .await
        .expect_err("broken");
    assert!(
        matches!(&err, AnthropicPostError::StreamBroken(why) if why.contains("connection reset")),
        "{err:?}"
    );
    // Ending cleanly before the message did is the same failure.
    let err = fold(tool_turn()[..4].to_vec()).await.expect_err("cut");
    assert!(
        matches!(err, AnthropicPostError::StreamBroken(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_stream_that_breaks_before_the_start_is_a_network_failure() {
    let told = Arc::new(AtomicUsize::new(0));
    let mut src = Held::new(vec![ping()], Duration::ZERO, &told);
    src.ending = Some(ChunkError::Broken("connection reset".into()));
    let err = read_finder_stream(&mut src, None)
        .await
        .expect_err("broken");
    assert!(matches!(err, AnthropicPostError::Network(_)), "{err:?}");
    let mut src = Held::new(vec![], Duration::ZERO, &told);
    src.ending = Some(ChunkError::Timeout("operation timed out".into()));
    let err = read_finder_stream(&mut src, None)
        .await
        .expect_err("timed out");
    assert!(
        matches!(err, AnthropicPostError::ReplyTimeout(_)),
        "{err:?}"
    );
}

#[tokio::test]
async fn an_overload_before_the_start_is_waited_out_as_a_529_and_one_after_it_keeps_its_type() {
    let overloaded = sse(
        "error",
        &json!({"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}),
    );
    let err = fold(vec![overloaded.clone()])
        .await
        .expect_err("overloaded");
    assert!(
        matches!(&err, AnthropicPostError::Http { status: 529, body, retry_after: None } if body.contains("overloaded_error")),
        "{err:?}"
    );
    // Past the start it is still the provider's overload, typed, never a broken network.
    let err = fold(vec![message_start(), overloaded])
        .await
        .expect_err("overloaded mid-stream");
    assert!(
        matches!(
            &err,
            AnthropicPostError::StreamError { error_type, status: 529, body }
                if error_type == "overloaded_error" && body.contains("Overloaded")
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_rate_limit_after_the_start_keeps_its_type() {
    let limited = sse(
        "error",
        &json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}}),
    );
    let err = fold(vec![message_start(), limited])
        .await
        .expect_err("rate limited mid-stream");
    assert!(
        matches!(
            &err,
            AnthropicPostError::StreamError { error_type, status: 429, .. }
                if error_type == "rate_limit_error"
        ),
        "{err:?}"
    );
}

#[tokio::test]
async fn a_refusal_streamed_is_the_refusal_a_plain_reply_is() {
    let chunks = vec![message_start(), message_end("refusal", 3)];
    let told = Arc::new(AtomicUsize::new(0));
    let err = reply_from_stream(
        &mut Held::new(chunks, Duration::ZERO, &told),
        "claude-fable-5-2",
        std::time::Instant::now(),
        None,
    )
    .await
    .expect_err("refused");
    assert!(
        matches!(&err, AnthropicPostError::Refusal(v) if v["usage"]["output_tokens"] == 3),
        "{err:?}"
    );
}

/// A refusal in the middle of a tool call is a refusal with its real usage, never a damaged reply:
/// that one is counted at the request's ceiling and sent again.
#[tokio::test]
async fn a_refusal_in_the_middle_of_a_tool_call_is_a_refusal() {
    for closed in [false, true] {
        let told = Arc::new(AtomicUsize::new(0));
        let err = reply_from_stream(
            &mut Held::new(
                unfinished_tool_call(closed, "refusal"),
                Duration::ZERO,
                &told,
            ),
            "claude-fable-5-2",
            std::time::Instant::now(),
            None,
        )
        .await
        .expect_err("refused");
        assert!(
            matches!(&err, AnthropicPostError::Refusal(v) if v["usage"]["output_tokens"] == 5),
            "closed {closed}: {err:?}"
        );
    }
}

/// A local listener that reads one request and answers `status`, `headers` and `body`, handing
/// back the request it read.
async fn one_answer(
    status: &'static str,
    headers: &'static str,
    body: String,
) -> (String, tokio::task::JoinHandle<String>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let url = format!(
        "http://{}/v1/messages",
        listener.local_addr().expect("addr")
    );
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.expect("accept");
        let mut seen = Vec::new();
        let mut chunk = [0u8; 8192];
        loop {
            let n = socket.read(&mut chunk).await.expect("read");
            if n == 0 {
                break;
            }
            seen.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&seen).to_string();
            if let Some(head_end) = text.find("\r\n\r\n") {
                let wanted = text[..head_end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|v| v.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if seen.len() >= head_end + 4 + wanted {
                    break;
                }
            }
        }
        let answer = format!(
            "HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        socket.write_all(answer.as_bytes()).await.expect("write");
        let _ = socket.shutdown().await;
        String::from_utf8_lossy(&seen).to_string()
    });
    (url, task)
}

/// A client with short limits, so a broken listener fails the test instead of hanging it.
fn test_client() -> reqwest::Client {
    super::super::build_finder_http_client(Duration::from_secs(20), Duration::from_secs(5))
}

#[tokio::test]
async fn the_finder_posts_its_turn_as_a_stream_and_reads_the_folded_reply() {
    let (url, task) = one_answer(
        "200 OK",
        "content-type: text/event-stream\r\n",
        tool_turn().concat(),
    )
    .await;
    let (progress, told) = counting();
    let body = json!({"model":"claude-fable-5-2","max_tokens":100,"messages":[]});
    let reply = post_anthropic_body_streamed_to(
        &test_client(),
        &url,
        "sk-test-not-a-real-key",
        &body,
        false,
        Some(&progress),
    )
    .await
    .expect("a reply");
    let request = task.await.expect("the listener ran");
    let sent: Value =
        serde_json::from_str(request.split("\r\n\r\n").nth(1).expect("a request body"))
            .expect("JSON");
    assert_eq!(
        sent["stream"],
        json!(true),
        "the turn is asked for as a stream"
    );
    assert_eq!(
        serde_json::from_str::<Value>(&reply.text).expect("JSON"),
        plain_tool_turn()
    );
    assert!(told.load(Ordering::SeqCst) >= 1, "the watcher was told");
}

#[tokio::test]
async fn a_rate_limit_answer_keeps_its_retry_after_as_a_plain_request_does() {
    let (url, task) = one_answer(
        "429 Too Many Requests",
        "retry-after: 240\r\ncontent-type: application/json\r\n",
        json!({"type":"error","error":{"type":"rate_limit_error","message":"slow down"}})
            .to_string(),
    )
    .await;
    let body = json!({"model":"claude-fable-5-2","max_tokens":100,"messages":[]});
    let err = post_anthropic_body_streamed_to(
        &test_client(),
        &url,
        "sk-test-not-a-real-key",
        &body,
        false,
        None,
    )
    .await
    .expect_err("a rate limit");
    task.await.expect("the listener ran");
    assert!(
        matches!(&err, AnthropicPostError::Http { status: 429, retry_after: Some(d), body } if *d == Duration::from_secs(240) && body.contains("rate_limit_error")),
        "{err:?}"
    );
}
