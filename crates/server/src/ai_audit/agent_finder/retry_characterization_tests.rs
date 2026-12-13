//! Characterization of the agent finder's retries (#284): one scripted run that meets a rate
//! limit, an overload with a `retry-after`, a reply time-out, a server error and two dropped
//! connections before it succeeds. Written against the finder's own retry loop BEFORE that loop
//! moved into `camerata_llm::retry`, and kept after it: the waits it asked for and what the meter
//! holds at the end must not change with the move.
//!
//! A wait without a `retry-after` is jittered (30 percent either side) and a `retry-after` is
//! spread upward (up to 20 percent), so a jittered wait is checked against its band; a step of
//! the long network wait is never jittered and is checked exactly.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use super::{ApiPieceAgent, FinderWire, PauseFn};
use crate::ai_audit::agent_finder::{AgentStop, Piece, PieceAgent, PieceLimits, Room};
use crate::ai_audit::UsageMeter;
use crate::api_agent_driver::AnthropicPostError;
use crate::llm::LlmResponse;

const MODEL: &str = "claude-fable-5-2";

type Reply = Result<LlmResponse, AnthropicPostError>;

/// A wire that answers from a script and counts the requests it was sent.
struct Script {
    replies: Mutex<VecDeque<Reply>>,
    sent: Mutex<usize>,
}

#[async_trait::async_trait]
impl FinderWire for Script {
    async fn send(&self, _body: &Value, _use_caching: bool) -> Reply {
        *self.sent.lock().expect("lock") += 1;
        self.replies
            .lock()
            .expect("lock")
            .pop_front()
            .expect("the script ran out: the transport sent one request too many")
    }
}

fn http(status: u16, error_type: &str, retry_after: Option<u64>) -> Reply {
    Err(AnthropicPostError::Http {
        status,
        body: json!({"type": "error", "error": {"type": error_type, "message": "scripted"}})
            .to_string(),
        retry_after: retry_after.map(Duration::from_secs),
    })
}

fn reply_timeout() -> Reply {
    Err(AnthropicPostError::ReplyTimeout(
        "Anthropic API request failed: error sending request: operation timed out".to_string(),
    ))
}

fn connection_reset() -> Reply {
    Err(AnthropicPostError::Network(
        "Anthropic API request failed: connection reset by peer".to_string(),
    ))
}

fn done() -> Reply {
    let v = json!({
        "id": "msg_test", "type": "message", "role": "assistant", "model": MODEL,
        "content": [{"type": "text", "text": "done"}], "stop_reason": "end_turn",
        "usage": {"input_tokens": 1_000, "output_tokens": 500,
                  "cache_read_input_tokens": 0, "cache_creation_input_tokens": 0}
    });
    Ok(LlmResponse {
        text: v.to_string(),
        model: MODEL.to_string(),
        backend: "anthropic/api/agentic".to_string(),
        cost_usd: None,
        input_tokens: Some(1_000),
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
        max_turns: 20,
        max_turn_tokens: 32_000,
        ceiling_usd: 50.0,
    }
}

/// True when `d` lies in `lo_ms..=hi_ms`.
fn within(d: Duration, lo_ms: u128, hi_ms: u128) -> bool {
    (lo_ms..=hi_ms).contains(&d.as_millis())
}

#[tokio::test]
async fn the_finders_waits_and_meter_for_a_scripted_run_of_every_retried_failure() {
    let wire = Arc::new(Script {
        replies: Mutex::new(
            vec![
                http(429, "rate_limit_error", None),
                http(529, "overloaded_error", Some(7)),
                reply_timeout(),
                http(500, "api_error", None),
                connection_reset(),
                connection_reset(),
                done(),
            ]
            .into(),
        ),
        sent: Mutex::new(0),
    });
    let waits: Arc<Mutex<Vec<Duration>>> = Arc::default();
    let sink = Arc::clone(&waits);
    let pause: PauseFn = Arc::new(move |d| {
        sink.lock().expect("lock").push(d);
        Box::pin(async {})
    });
    let meter = Arc::new(UsageMeter::default());
    let as_wire: Arc<dyn FinderWire> = wire.clone();
    let agent = ApiPieceAgent::new(MODEL, "sk-test-not-a-real-key")
        .with_wire(as_wire)
        .with_pause(pause)
        .with_meter(Arc::clone(&meter));

    let run = agent
        .run(&room(), "Review the code.", &limits())
        .await
        .expect("the run sent requests");
    assert_eq!(run.stop, AgentStop::Finished, "the piece finishes");
    assert_eq!(
        *wire.sent.lock().expect("lock"),
        7,
        "one send per scripted reply"
    );

    let waits = waits.lock().expect("lock").clone();
    assert_eq!(waits.len(), 6, "{waits:?}");
    // The rate limit is waited out: 30 seconds, jittered.
    assert!(within(waits[0], 21_000, 39_000), "{waits:?}");
    // The overload names a retry-after of 7: honoured and spread upward only.
    assert!(within(waits[1], 7_000, 8_400), "{waits:?}");
    // The reply time-out takes the first step of the counted schedule: 2 seconds, jittered.
    assert!(within(waits[2], 1_400, 2_600), "{waits:?}");
    // The server error takes the second: 8 seconds, jittered.
    assert!(within(waits[3], 5_600, 10_400), "{waits:?}");
    // The first dropped connection takes the third: 30 seconds, jittered.
    assert!(within(waits[4], 21_000, 39_000), "{waits:?}");
    // The schedule is spent: the second drop waits the long network wait's first step, exactly.
    assert_eq!(waits[5], Duration::from_secs(30), "{waits:?}");

    // The meter: the one reply, plus the timed-out call at its request ceiling. Nothing else.
    // The whole snapshot, read off the finder before the move (#284), must come out the same.
    let usage = serde_json::to_value(meter.snapshot()).expect("serializes");
    assert_eq!(
        usage,
        json!({
            "input_tokens": 1_000,
            "output_tokens": 500,
            "cost_usd": 1.32008,
            "calls": 2,
            "cost_complete": true,
            "cache_read_input_tokens": 0,
            "cache_creation_input_tokens": 0,
            "resumed_cost_usd": 0.0
        }),
    );
    assert!(!meter.outage_stopped(), "the run never stopped");
}
