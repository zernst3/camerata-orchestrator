//! The API transport of the agent finder keeps the scan job's activity clock true (#948, #984).
//!
//! The live scan view warns "No progress for 2m ... scan may be stalled" when the job has been
//! idle for two minutes. Each test makes the job look idle for a very long time once the call
//! is under way (`JobStore::age_activity_for_test`), holds the call past the stall window on a
//! paused clock, and reads the job's idle time from the middle of it:
//!
//! * #984: a turn that streams for four minutes moves the clock with each content event, and a
//!   turn that only pings does not (a truly silent turn still raises the warning);
//! * #948: a wait the provider asked for (a 429 or a 529 with a long `retry-after`) is a pause,
//!   counted as activity with the label "paused: rate limited" as a stage waiting on a batch is;
//!   a wait for a network that is down is not.
//!
//! The wire is scripted; the streamed turn runs through the real fold. No provider is called.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use super::{ApiPieceAgent, FinderWire};
use crate::ai_audit::agent_finder::{Piece, PieceAgent, PieceLimits, Room};
use crate::ai_audit::UsageMeter;
use crate::api_agent_driver::{reply_from_stream, AnthropicPostError, ChunkError, FinderChunks};
use crate::jobs::JobStore;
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

/// A wire that answers from a script, at once. Each send notes the job's idle time first.
struct Scripted {
    script: Mutex<VecDeque<Reply>>,
    jobs: JobStore,
    id: String,
    idle_at_send: Mutex<Vec<u128>>,
}

#[async_trait::async_trait]
impl FinderWire for Scripted {
    async fn send(&self, _body: &Value, _use_caching: bool) -> Reply {
        self.idle_at_send
            .lock()
            .expect("lock")
            .push(self.jobs.idle_ms(&self.id, now_ms()).expect("known"));
        let reply = self
            .script
            .lock()
            .expect("lock")
            .pop_front()
            .expect("the script ran out of replies");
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

/// What the job read 100 seconds into a call whose first answer is `first`: its idle time and
/// its liveness label, and its idle time when each request was sent.
async fn waiting_on(first: Reply) -> (u128, Option<String>, Vec<u128>) {
    let (jobs, id, meter) = job();
    let wire = Arc::new(Scripted {
        script: Mutex::new(vec![first, final_reply()].into()),
        jobs: jobs.clone(),
        id: id.clone(),
        idle_at_send: Mutex::new(Vec::new()),
    });
    let agent = ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key")
        .with_wire(wire.clone() as Arc<dyn FinderWire>)
        .with_meter(meter);
    let room = room();
    let limits = limits();
    let sample = async {
        tokio::time::sleep(Duration::from_secs(100)).await;
        (
            jobs.idle_ms(&id, now_ms()).expect("the job is known"),
            jobs.last_progress_label(&id),
        )
    };
    let (run, (idle, label)) = tokio::join!(agent.run(&room, "Review the code.", &limits), sample);
    let run = run.expect("the piece ran");
    assert!(
        run.stop.is_finished(),
        "the call got through: {:?}",
        run.stop
    );
    let at_send = wire.idle_at_send.lock().expect("lock").clone();
    assert_eq!(at_send.len(), 2, "one retry after the wait");
    (idle, label, at_send)
}

/// #948: a rate limit (429) or an overload (529) with a `retry-after` past the stall window is a
/// pause the provider asked for: 100 seconds into it the job is active and says why.
#[tokio::test(start_paused = true)]
async fn a_long_rate_limit_or_overload_wait_is_a_pause_not_a_stall() {
    for (status, error_type, retry_after) in [
        (429, "rate_limit_error", 300),
        (529, "overloaded_error", 240),
        (503, "overloaded_error", 200),
    ] {
        let (idle, label, at_send) = waiting_on(http(status, error_type, Some(retry_after))).await;
        assert!(
            idle < STALL_WARNING_MS,
            "100 seconds into a {status} wait of {retry_after} s, the job had been idle for \
             {idle} ms: the live view would warn of a stall over a wait the provider asked for"
        );
        assert_eq!(label.as_deref(), Some("paused: rate limited"), "{status}");
        assert!(
            at_send[1] < STALL_WARNING_MS,
            "the retry after the {status} wait went out on a job idle for {} ms",
            at_send[1]
        );
    }
}

/// A wait for a network that is down is not one the provider asked for: the job ages through it,
/// so a run that cannot reach the provider still reads as a stall (fail closed).
#[tokio::test(start_paused = true)]
async fn a_wait_for_the_network_is_not_progress() {
    let (_, label, at_send) = waiting_on(Err(AnthropicPostError::Network(
        "connection refused".into(),
    )))
    .await;
    assert!(
        at_send[1] >= STALL_WARNING_MS,
        "the wait for the network moved the activity clock: idle {} ms at the retry",
        at_send[1]
    );
    assert_ne!(label.as_deref(), Some("paused: rate limited"));
}
