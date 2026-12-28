//! The API transport of the agent finder keeps the scan job's activity clock true (#948, #984).
//!
//! The live scan view warns "No progress for 2m ... scan may be stalled" when the job has been
//! idle for two minutes. Each test makes the job look idle for a very long time once the call
//! is under way (`JobStore::age_activity_for_test`), holds the call past the stall window on a
//! paused clock, and reads the job's idle time from the middle of it:
//!
//! * #984: a turn that streams for four minutes moves the clock with each content event, and a
//!   turn that only pings does not (a truly silent turn still raises the warning);
//! * #948: a wait the provider asked for (a 429 or a 529 with a long `retry-after`, or an
//!   overload sent mid-stream) is a pause, counted as activity with the label "paused: rate
//!   limited" as a stage waiting on a batch is, and served by the job poll with its reason and
//!   the time left until the retry, which the live view shows; a wait for a network that is down
//!   is neither.
//!
//! The wire is scripted; the streamed turn runs through the real fold. No provider is called.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use camerata_llm::failure::AttemptRecord;
use camerata_llm::retry::{Attempt, Failure, RetryReason};
use tokio::time::Instant;

use super::{ApiPieceAgent, FinderControl, FinderWire};
use crate::ai_audit::agent_finder::{Piece, PieceAgent, PieceLimits, Room};
use crate::ai_audit::UsageMeter;
use crate::api_agent_driver::{reply_from_stream, AnthropicPostError, ChunkError, FinderChunks};
use crate::jobs::{JobStore, ProviderWait, ProviderWaitReason};
use crate::llm::LlmResponse;

const MODEL: &str = "claude-fable-5-2";

/// The live view's stall threshold (`scan_results.rs`): two minutes.
const STALL_WARNING_MS: u128 = 120_000;

type Reply = Result<LlmResponse, AnthropicPostError>;

fn now_ms() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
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

fn limits() -> PieceLimits {
    PieceLimits {
        max_turns: 5,
        max_turn_tokens: 32_000,
        ceiling_usd: 50.0,
    }
}

/// A job, and a meter that follows it.
fn job() -> (JobStore, String, Arc<UsageMeter>) {
    let jobs = JobStore::new();
    let id = jobs.create("scan", None);
    let meter = Arc::new(UsageMeter::default());
    meter.follow_job(&jobs, &id);
    (jobs, id, meter)
}

fn sse(kind: &str, data: &Value) -> String {
    format!("event: {kind}\ndata: {data}\n\n")
}

fn message_start() -> String {
    sse(
        "message_start",
        &json!({"type":"message_start","message":{
            "id":"msg_1","type":"message","role":"assistant","model":MODEL,"content":[],
            "stop_reason":null,"stop_sequence":null,
            "usage":{"input_tokens":1000,"output_tokens":1,
                     "cache_read_input_tokens":0,"cache_creation_input_tokens":0}}}),
    )
}

fn text_block() -> Vec<String> {
    vec![
        sse(
            "content_block_start",
            &json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        ),
        sse(
            "content_block_delta",
            &json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"No problems "}}),
        ),
        sse(
            "content_block_delta",
            &json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"found."}}),
        ),
        sse(
            "content_block_stop",
            &json!({"type":"content_block_stop","index":0}),
        ),
    ]
}

fn message_end() -> String {
    format!(
        "{}{}",
        sse(
            "message_delta",
            &json!({"type":"message_delta","delta":{"stop_reason":"end_turn","stop_sequence":null},
                    "usage":{"output_tokens":500}}),
        ),
        sse("message_stop", &json!({"type":"message_stop"}))
    )
}

fn ping() -> String {
    sse("ping", &json!({"type":"ping"}))
}

/// A streamed body: one chunk a minute.
struct Minutely(VecDeque<String>);

#[async_trait::async_trait]
impl FinderChunks for Minutely {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, ChunkError> {
        let Some(chunk) = self.0.pop_front() else {
            return Ok(None);
        };
        tokio::time::sleep(Duration::from_secs(60)).await;
        Ok(Some(chunk.into_bytes()))
    }
}

/// A wire whose one turn streams `chunks` a minute apart through the real fold.
struct StreamingWire {
    chunks: Mutex<Option<Vec<String>>>,
}

#[async_trait::async_trait]
impl FinderWire for StreamingWire {
    async fn send(&self, _body: &Value, _use_caching: bool) -> Reply {
        panic!("the finder streams its turns: send_noting, never send")
    }

    async fn send_noting(
        &self,
        _body: &Value,
        _use_caching: bool,
        progress: Option<&camerata_llm::TurnProgress>,
    ) -> Reply {
        let chunks = self
            .chunks
            .lock()
            .expect("lock")
            .take()
            .expect("one turn only");
        reply_from_stream(
            &mut Minutely(chunks.into()),
            MODEL,
            std::time::Instant::now(),
            progress,
        )
        .await
    }
}

/// The job's idle time 200 seconds into a piece whose one turn streams `chunks` a minute apart
/// (six chunks: six minutes), the job aged one second in.
async fn idle_in_the_middle_of_a_streamed_turn(chunks: Vec<String>) -> u128 {
    let (jobs, id, meter) = job();
    let wire: Arc<dyn FinderWire> = Arc::new(StreamingWire {
        chunks: Mutex::new(Some(chunks)),
    });
    let agent = ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key")
        .with_wire(wire)
        .with_meter(meter);
    let room = room();
    let limits = limits();
    let sample = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        jobs.age_activity_for_test(&id);
        tokio::time::sleep(Duration::from_secs(199)).await;
        jobs.idle_ms(&id, now_ms()).expect("the job is known")
    };
    let (run, idle) = tokio::join!(agent.run(&room, "Review the code.", &limits), sample);
    let run = run.expect("the piece ran");
    assert!(
        run.stop.is_finished(),
        "the streamed turn did not end the piece cleanly: {:?}",
        run.stop
    );
    idle
}

/// #984 on the API backend: one turn streams for six minutes of the paused clock; two hundred
/// seconds in, its content events have kept the job active.
#[tokio::test(start_paused = true)]
async fn a_single_api_turn_that_streams_past_the_stall_window_keeps_the_job_active() {
    let mut chunks = vec![message_start()];
    chunks.extend(text_block());
    chunks.push(message_end());
    let idle = idle_in_the_middle_of_a_streamed_turn(chunks).await;
    assert!(
        idle < STALL_WARNING_MS,
        "200 seconds into a turn that streamed a content event every minute, the job had been \
         idle for {idle} ms: the live view would warn of a stall over a model that is writing"
    );
}

/// A turn that only pings for minutes is silent: the job still ages, so the warning still comes
/// up (fail closed).
#[tokio::test(start_paused = true)]
async fn a_turn_that_only_pings_still_reads_as_a_stall() {
    let mut chunks = vec![ping(), ping(), ping(), ping(), message_start()];
    chunks.extend(text_block());
    chunks.push(message_end());
    let idle = idle_in_the_middle_of_a_streamed_turn(chunks).await;
    assert!(
        idle >= STALL_WARNING_MS,
        "pings moved the activity clock: idle only {idle} ms"
    );
}

// ─── #948: waits ─────────────────────────────────────────────────────────────────────────────

/// One answer of a scripted wire: a reply as it is, or a body streamed at once through the real
/// fold.
enum Answer {
    Reply(Reply),
    Stream(Vec<String>),
}

/// A body streamed with no gap between its chunks.
struct AtOnce(VecDeque<String>);

#[async_trait::async_trait]
impl FinderChunks for AtOnce {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, ChunkError> {
        Ok(self.0.pop_front().map(String::into_bytes))
    }
}

/// A wire that answers from a script, at once. Each send notes the job's idle time and the wait
/// its poll serves first, and keeps the body it was sent.
struct Scripted {
    script: Mutex<VecDeque<Answer>>,
    jobs: JobStore,
    id: String,
    idle_at_send: Mutex<Vec<u128>>,
    shown_at_send: Mutex<Vec<Option<ProviderWait>>>,
    bodies: Mutex<Vec<Value>>,
}

impl Scripted {
    fn new(jobs: &JobStore, id: &str, script: Vec<Answer>) -> Arc<Self> {
        Arc::new(Self {
            script: Mutex::new(script.into()),
            jobs: jobs.clone(),
            id: id.to_string(),
            idle_at_send: Mutex::new(Vec::new()),
            shown_at_send: Mutex::new(Vec::new()),
            bodies: Mutex::new(Vec::new()),
        })
    }
}

#[async_trait::async_trait]
impl FinderWire for Scripted {
    async fn send(&self, body: &Value, _use_caching: bool) -> Reply {
        self.bodies.lock().expect("lock").push(body.clone());
        self.idle_at_send
            .lock()
            .expect("lock")
            .push(self.jobs.idle_ms(&self.id, now_ms()).unwrap_or(0));
        self.shown_at_send
            .lock()
            .expect("lock")
            .push(self.jobs.provider_wait(&self.id, Instant::now(), now_ms()));
        let answer = self
            .script
            .lock()
            .expect("lock")
            .pop_front()
            .expect("the script ran out of replies");
        let reply = match answer {
            Answer::Reply(reply) => reply,
            Answer::Stream(chunks) => {
                reply_from_stream(
                    &mut AtOnce(chunks.into()),
                    MODEL,
                    std::time::Instant::now(),
                    None,
                )
                .await
            }
        };
        // Nothing happened on the job for a long while before this answer.
        self.jobs.age_activity_for_test(&self.id);
        reply
    }
}

fn final_reply() -> Reply {
    let v = json!({
        "id":"msg_ok","type":"message","role":"assistant","model":MODEL,
        "content":[{"type":"text","text":"No problems found."}],"stop_reason":"end_turn",
        "usage":{"input_tokens":1000,"output_tokens":500,
                 "cache_read_input_tokens":0,"cache_creation_input_tokens":0}
    });
    Ok(LlmResponse {
        text: v.to_string(),
        model: MODEL.to_string(),
        backend: "anthropic/api/agentic".to_string(),
        cost_usd: None,
        input_tokens: Some(1000),
        output_tokens: Some(500),
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount: None,
        truncated: false,
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
    })
}

fn http(status: u16, error_type: &str, retry_after_secs: Option<u64>) -> Reply {
    Err(AnthropicPostError::Http {
        status,
        body: json!({"type":"error","error":{"type":error_type,"message":"wait"}}).to_string(),
        retry_after: retry_after_secs.map(Duration::from_secs),
    })
}

/// A streamed turn the provider started, then ended with an `error` event of `error_type`.
fn error_after_the_start(error_type: &str) -> Answer {
    Answer::Stream(vec![
        message_start(),
        sse(
            "error",
            &json!({"type":"error","error":{"type":error_type,"message":"Overloaded"}}),
        ),
    ])
}

/// What the job showed while a call waited, read `at` into the call.
struct Waited {
    /// The job's idle time at `at`.
    idle: u128,
    /// The job's liveness label at `at`.
    label: Option<String>,
    /// The wait the job poll served at `at`.
    shown: Option<ProviderWait>,
    /// The job's idle time when each request went out.
    idle_at_send: Vec<u128>,
    /// The wait the job poll served when each request went out.
    shown_at_send: Vec<Option<ProviderWait>>,
}

/// What the job showed `at` into a call answered by `script`, the last answer a good reply.
async fn waiting_on(script: Vec<Answer>, at: Duration) -> Waited {
    let (jobs, id, meter) = job();
    let sends = script.len();
    let wire = Scripted::new(&jobs, &id, script);
    let agent = ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key")
        .with_wire(wire.clone() as Arc<dyn FinderWire>)
        .with_meter(meter);
    let room = room();
    let limits = limits();
    let sample = async {
        tokio::time::sleep(at).await;
        (
            jobs.idle_ms(&id, now_ms()).expect("the job is known"),
            jobs.last_progress_label(&id),
            jobs.provider_wait(&id, Instant::now(), now_ms()),
        )
    };
    let (run, (idle, label, shown)) =
        tokio::join!(agent.run(&room, "Review the code.", &limits), sample);
    let run = run.expect("the piece ran");
    assert!(
        run.stop.is_finished(),
        "the call got through: {:?}",
        run.stop
    );
    let idle_at_send = wire.idle_at_send.lock().expect("lock").clone();
    assert_eq!(idle_at_send.len(), sends, "one send per answer");
    let shown_at_send = wire.shown_at_send.lock().expect("lock").clone();
    Waited {
        idle,
        label,
        shown,
        idle_at_send,
        shown_at_send,
    }
}

/// #948: a rate limit (429) or an overload (529, 503) with a `retry-after` past the stall window
/// is a pause the provider asked for. 100 seconds into it the job is active and says why, and its
/// poll serves the wait: why, and the time left until the retry (the `retry-after` less the 100
/// seconds gone, plus the policy's spread of up to a fifth). The retry goes out on a job no
/// longer waiting.
#[tokio::test(start_paused = true)]
async fn a_long_rate_limit_or_overload_wait_is_a_pause_not_a_stall() {
    for (status, error_type, retry_after, reason) in [
        (429, "rate_limit_error", 300, ProviderWaitReason::RateLimit),
        (529, "overloaded_error", 240, ProviderWaitReason::Overload),
        (503, "overloaded_error", 200, ProviderWaitReason::Overload),
    ] {
        let first = Answer::Reply(http(status, error_type, Some(retry_after)));
        let waited = waiting_on(
            vec![first, Answer::Reply(final_reply())],
            Duration::from_secs(100),
        )
        .await;
        assert!(
            waited.idle < STALL_WARNING_MS,
            "100 seconds into a {status} wait of {retry_after} s, the job had been idle for \
             {} ms: the live view would warn of a stall over a wait the provider asked for",
            waited.idle
        );
        assert_eq!(
            waited.label.as_deref(),
            Some("paused: rate limited"),
            "{status}"
        );
        let shown = waited.shown.unwrap_or_else(|| {
            panic!(
                "100 seconds into a {status} wait the job poll served no wait: the live view \
                 cannot say the scan is waiting on the provider"
            )
        });
        assert_eq!(shown.reason, reason, "{status}");
        let left_ms = u128::from(retry_after - 100) * 1_000;
        let most_ms = u128::from(retry_after * 6 / 5 - 100) * 1_000;
        assert!(
            (left_ms..=most_ms).contains(&shown.retry_in_ms),
            "100 seconds into a {status} wait of {retry_after} s the poll says the retry is \
             {} ms away, not {left_ms} to {most_ms}",
            shown.retry_in_ms
        );
        assert!(
            shown.until_ms >= now_ms() + left_ms - 1_000,
            "the retry's time is {} ms ahead: {shown:?}",
            shown.until_ms.saturating_sub(now_ms())
        );
        assert!(
            waited.idle_at_send[1] < STALL_WARNING_MS,
            "the retry after the {status} wait went out on a job idle for {} ms",
            waited.idle_at_send[1]
        );
        assert_eq!(
            waited.shown_at_send,
            vec![None, None],
            "the wait shows only while it runs: gone once the retry goes out ({status})"
        );
    }
}

/// A wait for a network that is down is not one the provider asked for: the job ages through it,
/// so a run that cannot reach the provider still reads as a stall (fail closed), and its poll
/// serves no wait.
#[tokio::test(start_paused = true)]
async fn a_wait_for_the_network_is_not_progress() {
    let down = Answer::Reply(Err(AnthropicPostError::Network(
        "connection refused".into(),
    )));
    let waited = waiting_on(
        vec![down, Answer::Reply(final_reply())],
        Duration::from_secs(10),
    )
    .await;
    assert!(
        waited.idle_at_send[1] >= STALL_WARNING_MS,
        "the wait for the network moved the activity clock: idle {} ms at the retry",
        waited.idle_at_send[1]
    );
    assert_ne!(waited.label.as_deref(), Some("paused: rate limited"));
    assert_eq!(
        waited.shown, None,
        "a wait for the network is not the provider's"
    );
}

/// An overload the provider sends as an `error` event after it started streaming is still the
/// provider asking to wait, never a broken network: six in a row through the real fold, and 100
/// seconds in the job is active and its poll serves an overload wait. Six, because a wait is 30
/// seconds with a spread of 30 percent: five of them last at least 105 seconds, while four can be
/// over after 84, and then there is no wait left to show. The reason shown is read from the
/// failed attempt's record, which has no status for a streamed error: it is there only because
/// the record carries `overloaded_error`.
#[tokio::test(start_paused = true)]
async fn an_overload_sent_mid_stream_is_a_pause_not_a_stall() {
    let mut script: Vec<Answer> = (0..6)
        .map(|_| error_after_the_start("overloaded_error"))
        .collect();
    script.push(Answer::Reply(final_reply()));
    let waited = waiting_on(script, Duration::from_secs(100)).await;
    assert!(
        waited.idle < STALL_WARNING_MS,
        "100 seconds into the waits after mid-stream overloads, the job had been idle for {} ms",
        waited.idle
    );
    assert_eq!(
        waited.shown.map(|w| w.reason),
        Some(ProviderWaitReason::Overload),
        "the poll serves the overload wait"
    );
    assert!(
        waited
            .idle_at_send
            .iter()
            .all(|idle| *idle < STALL_WARNING_MS),
        "every retry after a mid-stream overload went out on an active job: {:?}",
        waited.idle_at_send
    );
}

/// One attempt answered by `reply`, as the retry loop reads it.
async fn one_attempt(reply: Reply) -> (Failure, AttemptRecord) {
    let (jobs, id, _) = job();
    let wire = Scripted::new(&jobs, &id, vec![Answer::Reply(reply)]);
    let agent =
        ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key").with_wire(wire as Arc<dyn FinderWire>);
    let control = FinderControl {
        agent: &agent,
        provider_wait: std::sync::Mutex::new(None),
        unanswered: Mutex::default(),
    };
    match agent
        .attempt(&control, &json!({"model": MODEL}), false)
        .await
    {
        Attempt::Retry {
            failure, record, ..
        } => (failure, record),
        Attempt::Done(_) => panic!("the attempt failed"),
        Attempt::Stop { record, .. } => panic!("the attempt is retried: {record:?}"),
    }
}

fn stream_error(error_type: &str, status: u16) -> Reply {
    Err(AnthropicPostError::StreamError {
        error_type: error_type.to_string(),
        status,
        body: json!({"type":"error","error":{"type":error_type,"message":"Overloaded"}})
            .to_string(),
    })
}

/// A provider error mid-stream keeps its type on the attempt's record and is retried by it: an
/// overload on the overload schedule, a rate limit as a 429, neither covered by the long network
/// wait. A body that truly breaks is still the network.
#[tokio::test]
async fn a_mid_stream_provider_error_is_retried_by_its_type() {
    let (failure, record) = one_attempt(stream_error("overloaded_error", 529)).await;
    assert_eq!(record.error_type.as_deref(), Some("overloaded_error"));
    assert_eq!(record.http_status, None, "a streamed error came with a 200");
    assert_eq!(
        (failure.reason, failure.long_wait, failure.retry_after),
        (RetryReason::Overloaded, false, None)
    );

    let (failure, record) = one_attempt(stream_error("rate_limit_error", 429)).await;
    assert_eq!(record.error_type.as_deref(), Some("rate_limit_error"));
    assert_eq!(
        (failure.reason, failure.long_wait),
        (RetryReason::HttpStatus(429), false)
    );

    // A server error sent mid-stream keeps the long network wait the same error gets as a
    // plain response (the `Http` arm): it is the provider's side failing, not a wait it asked for.
    let (failure, record) = one_attempt(stream_error("api_error", 500)).await;
    assert_eq!(record.error_type.as_deref(), Some("api_error"));
    assert_eq!(
        (failure.reason, failure.long_wait),
        (RetryReason::HttpStatus(500), true),
        "a mid-stream api_error is retried as a 500, with the long network wait"
    );

    let (failure, record) = one_attempt(Err(AnthropicPostError::StreamBroken(
        "connection reset".into(),
    )))
    .await;
    assert_eq!(record.error_type, None);
    assert_eq!(
        (failure.reason, failure.long_wait),
        (RetryReason::Network, true)
    );
}

/// What the meter holds after a call answered by `script`, and the bodies sent.
async fn spent_on(script: Vec<Answer>) -> (f64, Vec<Value>) {
    let (jobs, id, meter) = job();
    let wire = Scripted::new(&jobs, &id, script);
    let agent = ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key")
        .with_wire(wire.clone() as Arc<dyn FinderWire>)
        .with_meter(meter.clone());
    let run = agent
        .run(&room(), "Review the code.", &limits())
        .await
        .expect("the piece ran");
    assert!(run.stop.is_finished(), "{:?}", run.stop);
    let bodies = wire.bodies.lock().expect("lock").clone();
    (meter.snapshot().cost_usd, bodies)
}

/// A mid-stream overload may have been billed: it counts once, at the request's cost ceiling, as
/// a broken stream does; only how it is retried differs.
#[tokio::test(start_paused = true)]
async fn a_mid_stream_overload_is_counted_once_at_the_request_ceiling() {
    let (baseline, _) = spent_on(vec![Answer::Reply(final_reply())]).await;
    let (spent, bodies) = spent_on(vec![
        error_after_the_start("overloaded_error"),
        Answer::Reply(final_reply()),
    ])
    .await;
    assert_eq!(bodies.len(), 2, "the overload is retried");
    let ceiling = crate::api_agent_driver::request_ceiling_usd_for_body(MODEL, &bodies[0])
        .expect("the finder model is priced");
    assert!(ceiling > 0.0);
    assert!(
        (spent - baseline - ceiling).abs() < 1e-6,
        "the mid-stream overload counts once at its ceiling: {spent} - {baseline} vs {ceiling}"
    );
}

/// Found by the first full click-through: one damaged reply ended a third of the inspection. It is
/// asked for once more, and it counts, because the provider generated it.
#[tokio::test(start_paused = true)]
async fn a_reply_that_cannot_be_read_is_asked_for_once_more_and_counted() {
    let damaged = || {
        Answer::Stream(vec![
            message_start(),
            sse(
                "content_block_start",
                &json!({"type":"content_block_start","index":0,
                        "content_block":{"type":"tool_use","id":"t","name":"Read","input":{}}}),
            ),
            sse(
                "message_delta",
                &json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},
                        "usage":{"output_tokens":5}}),
            ),
            sse("message_stop", &json!({"type":"message_stop"})),
        ])
    };
    let (baseline, _) = spent_on(vec![Answer::Reply(final_reply())]).await;
    let (spent, bodies) = spent_on(vec![damaged(), Answer::Reply(final_reply())]).await;
    assert_eq!(bodies.len(), 2, "the damaged reply is asked for again");
    assert_eq!(bodies[0], bodies[1], "with the same request");
    let ceiling = crate::api_agent_driver::request_ceiling_usd_for_body(MODEL, &bodies[0])
        .expect("the finder model is priced");
    assert!(
        (spent - baseline - ceiling).abs() < 1e-6,
        "it counts once at its ceiling: {spent} - {baseline} vs {ceiling}"
    );

    // A second one in a row fails the part, and says why.
    let (jobs, id, meter) = job();
    let wire = Scripted::new(&jobs, &id, vec![damaged(), damaged()]);
    let run = ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key")
        .with_wire(wire.clone() as Arc<dyn FinderWire>)
        .with_meter(meter)
        .run(&room(), "Review the code.", &limits())
        .await
        .expect("the piece ran");
    assert_eq!(wire.bodies.lock().expect("lock").len(), 2, "once, not more");
    assert!(
        format!("{:?}", run.stop).contains("a tool call was never closed"),
        "{:?}",
        run.stop
    );
}
