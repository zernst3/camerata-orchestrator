//! The agent finder's turn on the API transport, streamed (#984).
//!
//! The live scan view warns of a stall after two minutes with no activity on the scan job. A
//! finder turn sent as one plain request says nothing until its whole reply arrives, and a turn
//! with long thinking or a large file can take close to ten minutes, so a healthy turn read as a
//! stall. The finder now sends each turn with `stream: true` and folds the server-sent events
//! into the very message a plain reply carries ([`MessageFold`]): text, thinking with its
//! signature, redacted thinking and tool calls with their input. Every content event
//! ([`camerata_llm::turn_progress::is_content_event`]) tells the turn's watcher
//! ([`TurnProgress`]), which moves the job's activity clock. A `ping` does not, so a turn that
//! only pings still reads as silent.
//!
//! Fail closed: a delta this fold does not know, a tool input that is not JSON or a block out of
//! order fails the turn as a bad reply, never a turn with part of its content missing. A stream
//! that breaks or ends after the provider started answering may have been billed, so it is
//! [`AnthropicPostError::StreamBroken`], which the finder counts like a reply that timed out. A
//! provider `error` event is the provider's own answer: before the start it reads as the plain
//! response of its type would ([`AnthropicPostError::Http`]), after it as
//! [`AnthropicPostError::StreamError`], counted like a reply that timed out and waited out by its
//! type (an overload or a rate limit), never as a network failure.
//!
//! A reply that reached its token limit in the middle of a tool call is no bad reply: the call is
//! kept without its input, the stop reason says `max_tokens`, and the finder drops the call and
//! asks the model to go on, as it does for a plain reply that was cut off. A reply that filled the
//! model's context window (`model_context_window_exceeded`) is kept the same way, and the finder
//! ends the part on it: there is no room to go on.

use std::collections::HashMap;

use camerata_llm::turn_progress::{is_content_event, TurnProgress};
use serde_json::{json, Value};

use super::{
    anthropic_messages_url, finder_http_client, reply_from_message, AnthropicPostError,
    ANTHROPIC_VERSION,
};
use crate::llm::{LlmResponse, WINDOW_FULL_STOP};

/// Why the next chunk of a body did not come.
#[derive(Debug)]
pub(crate) enum ChunkError {
    /// The client's time limit ran out while the body was still coming.
    Timeout(String),
    /// The connection broke.
    Broken(String),
}

/// A streamed body, one chunk at a time: the provider's response, or a test's scripted body.
#[async_trait::async_trait]
pub(crate) trait FinderChunks: Send {
    /// The next chunk; `Ok(None)` at a clean end of body.
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, ChunkError>;
}

/// The provider's response as [`FinderChunks`].
struct ResponseChunks(reqwest::Response);

#[async_trait::async_trait]
impl FinderChunks for ResponseChunks {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, ChunkError> {
        match self.0.chunk().await {
            Ok(chunk) => Ok(chunk.map(|b| b.to_vec())),
            Err(e) if e.is_timeout() => Err(ChunkError::Timeout(format!("{e:#}"))),
            Err(e) => Err(ChunkError::Broken(format!("{e:#}"))),
        }
    }
}

/// POST a finder turn's Messages `body` as a stream to the provider and fold the reply
/// ([`post_anthropic_body_streamed_to`] with the finder's client and the Messages address).
pub(crate) async fn post_anthropic_body_streamed(
    api_key: &str,
    body: &Value,
    use_caching: bool,
    progress: Option<&TurnProgress>,
) -> Result<LlmResponse, AnthropicPostError> {
    post_anthropic_body_streamed_to(
        finder_http_client(),
        &anthropic_messages_url(),
        api_key,
        body,
        use_caching,
        progress,
    )
    .await
}

/// POST `body` with `stream: true` through `client` to `url`, telling `progress` each time a
/// content event arrives, and return the reply a plain request would have returned. A failure
/// status is read whole, as a plain request's is (its `retry-after` kept).
pub(crate) async fn post_anthropic_body_streamed_to(
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    body: &Value,
    use_caching: bool,
    progress: Option<&TurnProgress>,
) -> Result<LlmResponse, AnthropicPostError> {
    let started = std::time::Instant::now();
    let model = body["model"].as_str().unwrap_or_default().to_string();
    let mut body = body.clone();
    body["stream"] = json!(true);
    let mut builder = client
        .post(url)
        .header("x-api-key", api_key)
        .header("anthropic-version", ANTHROPIC_VERSION)
        .header("content-type", "application/json");
    // Only sent when a cache_control breakpoint is present, as the plain request does.
    if use_caching {
        builder = builder.header("anthropic-beta", "prompt-caching-2024-07-31");
    }
    let resp = builder.json(&body).send().await.map_err(|e| {
        // Past connecting, a timed out wait for the reply is the provider's.
        if e.is_timeout() && !e.is_connect() {
            AnthropicPostError::ReplyTimeout(format!("{e:#}"))
        } else {
            AnthropicPostError::Network(format!("{e:#}"))
        }
    })?;
    let status = resp.status();
    if !status.is_success() {
        let retry_after = resp
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<u64>().ok())
            .map(std::time::Duration::from_secs);
        let text = resp.text().await.map_err(|e| {
            if e.is_timeout() {
                AnthropicPostError::ReplyTimeout(format!("{e:#}"))
            } else {
                AnthropicPostError::Network(format!("{e:#}"))
            }
        })?;
        return Err(AnthropicPostError::Http {
            status: status.as_u16(),
            body: text,
            retry_after,
        });
    }
    reply_from_stream(&mut ResponseChunks(resp), &model, started, progress).await
}

/// Read a streamed reply from `src` to its end and return the reply a plain request would have
/// returned for it. `progress` is told each time a content event arrives.
pub(crate) async fn reply_from_stream(
    src: &mut dyn FinderChunks,
    model: &str,
    started: std::time::Instant,
    progress: Option<&TurnProgress>,
) -> Result<LlmResponse, AnthropicPostError> {
    let message = read_finder_stream(src, progress).await?;
    reply_from_message(message, model, started)
}

/// Fold `src` into the message a plain reply carries.
pub(crate) async fn read_finder_stream(
    src: &mut dyn FinderChunks,
    progress: Option<&TurnProgress>,
) -> Result<Value, AnthropicPostError> {
    let mut fold = MessageFold::default();
    loop {
        match src.next_chunk().await {
            Err(ChunkError::Timeout(e)) => return Err(AnthropicPostError::ReplyTimeout(e)),
            Err(ChunkError::Broken(e)) => {
                return Err(if fold.started() {
                    AnthropicPostError::StreamBroken(format!(
                        "the reply stream broke after the provider started answering: {e}"
                    ))
                } else {
                    AnthropicPostError::Network(e)
                })
            }
            Ok(None) => break,
            Ok(Some(chunk)) => {
                if fold.feed(&chunk) > 0 {
                    if let Some(p) = progress {
                        p.note();
                    }
                }
                if fold.ended() {
                    break;
                }
            }
        }
    }
    fold.finish()
}

/// Folds the Messages API's stream events into one message, shaped exactly like a plain reply.
///
/// `message_start` carries the message with its usage so far and no content;
/// `content_block_start` opens a block at its index; `content_block_delta` grows it (text,
/// thinking, the thinking's signature, a tool call's input as JSON text, a citation);
/// `content_block_stop` closes it (a tool call's input is parsed then); `message_delta` carries
/// the stop reason and the final usage; `message_stop` ends the message. `error` is the
/// provider's failure. `ping` and event types this fold does not know carry nothing it needs.
#[derive(Debug, Default)]
pub(crate) struct MessageFold {
    /// Bytes of a line not yet terminated.
    pending: Vec<u8>,
    /// The message `message_start` opened, without content.
    message: Option<Value>,
    /// The content blocks, by index.
    blocks: Vec<Option<Value>>,
    /// The JSON text of each open tool call's input, by block index.
    inputs: HashMap<usize, String>,
    /// Why the input of a closed tool call could not be read. A failure of the reply, unless the
    /// reply was cut off at its token limit.
    cut_input: Option<String>,
    stopped: bool,
    /// The `error` event's `error` object.
    error: Option<Value>,
    /// Why the stream cannot be folded faithfully.
    bad: Option<String>,
}

impl MessageFold {
    /// Feed the next chunk of the body; returns how many content events it carried.
    pub(crate) fn feed(&mut self, chunk: &[u8]) -> usize {
        self.pending.extend_from_slice(chunk);
        let mut content_events = 0;
        while let Some(newline) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=newline).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim_end_matches(['\n', '\r']);
            // Only `data:` lines carry an event; `event:` names the type the JSON repeats.
            let Some(payload) = line.strip_prefix("data:") else {
                continue;
            };
            let Ok(event) = serde_json::from_str::<Value>(payload.trim_start()) else {
                self.fail("an event that is not JSON".to_string());
                continue;
            };
            let kind = event["type"].as_str().unwrap_or_default();
            if is_content_event(kind) {
                content_events += 1;
            }
            self.event(kind, &event);
        }
        content_events
    }

    /// True once the provider started its message.
    pub(crate) fn started(&self) -> bool {
        self.message.is_some()
    }

    /// True once nothing more is read: the message stopped, the provider sent an error or the
    /// fold failed.
    pub(crate) fn ended(&self) -> bool {
        self.stopped || self.error.is_some() || self.bad.is_some()
    }

    fn fail(&mut self, why: String) {
        self.bad.get_or_insert(why);
    }

    fn block(&mut self, event: &Value) -> Option<(usize, &mut Value)> {
        let index = event["index"]
            .as_u64()
            .and_then(|i| usize::try_from(i).ok());
        match index {
            Some(i) if self.blocks.get(i).is_some_and(Option::is_some) => {
                self.blocks[i].as_mut().map(|b| (i, b))
            }
            _ => {
                self.fail(format!(
                    "a `{}` for a content block that was never started",
                    event["type"].as_str().unwrap_or_default()
                ));
                None
            }
        }
    }

    fn event(&mut self, kind: &str, event: &Value) {
        match kind {
            "message_start" => {
                let mut message = event["message"].clone();
                message["content"] = json!([]);
                self.message = Some(message);
            }
            "content_block_start" => {
                let Some(i) = event["index"]
                    .as_u64()
                    .and_then(|i| usize::try_from(i).ok())
                else {
                    self.fail("a content block with no index".to_string());
                    return;
                };
                let block = event["content_block"].clone();
                if matches!(block["type"].as_str(), Some("tool_use" | "server_tool_use")) {
                    self.inputs.insert(i, String::new());
                }
                if self.blocks.len() <= i {
                    self.blocks.resize(i + 1, None);
                }
                self.blocks[i] = Some(block);
            }
            "content_block_delta" => self.delta(event),
            "content_block_stop" => {
                let Some((i, _)) = self.block(event) else {
                    return;
                };
                if let Some(text) = self.inputs.remove(&i) {
                    let input = if text.trim().is_empty() {
                        Ok(json!({}))
                    } else {
                        serde_json::from_str::<Value>(&text)
                    };
                    match input {
                        Ok(input) => {
                            if let Some(Some(block)) = self.blocks.get_mut(i) {
                                block["input"] = input;
                            }
                        }
                        Err(e) => {
                            self.cut_input.get_or_insert(format!(
                                "a tool call whose input is not JSON ({e})"
                            ));
                        }
                    }
                }
            }
            "message_delta" => {
                let Some(message) = self.message.as_mut() else {
                    self.fail("a `message_delta` before the message started".to_string());
                    return;
                };
                if let Some(delta) = event["delta"].as_object() {
                    for (k, v) in delta {
                        message[k.as_str()] = v.clone();
                    }
                }
                if let Some(usage) = event["usage"].as_object() {
                    if !message["usage"].is_object() {
                        message["usage"] = json!({});
                    }
                    for (k, v) in usage {
                        message["usage"][k.as_str()] = v.clone();
                    }
                }
            }
            "message_stop" => self.stopped = true,
            "error" => self.error = Some(event["error"].clone()),
            // `ping`, and event types added after this fold was written, carry no content.
            _ => {}
        }
    }

    fn delta(&mut self, event: &Value) {
        let delta = &event["delta"];
        let kind = delta["type"].as_str().unwrap_or_default().to_string();
        let Some((i, block)) = self.block(event) else {
            return;
        };
        let append = |block: &mut Value, field: &str, part: &Value| {
            let mut text = block[field].as_str().unwrap_or_default().to_string();
            text.push_str(part.as_str().unwrap_or_default());
            block[field] = json!(text);
        };
        match kind.as_str() {
            "text_delta" => append(block, "text", &delta["text"]),
            "thinking_delta" => append(block, "thinking", &delta["thinking"]),
            "signature_delta" => block["signature"] = delta["signature"].clone(),
            "citations_delta" => {
                if !block["citations"].is_array() {
                    block["citations"] = json!([]);
                }
                if let Some(list) = block["citations"].as_array_mut() {
                    list.push(delta["citation"].clone());
                }
            }
            "input_json_delta" => match self.inputs.get_mut(&i) {
                Some(text) => text.push_str(delta["partial_json"].as_str().unwrap_or_default()),
                None => self.fail("tool input for a block that is not a tool call".to_string()),
            },
            other => self.fail(format!(
                "a content delta of a kind this fold does not know (`{other}`)"
            )),
        }
    }

    /// The folded message, or why there is none.
    pub(crate) fn finish(self) -> Result<Value, AnthropicPostError> {
        if let Some(why) = self.bad {
            return Err(AnthropicPostError::BadReply(format!(
                "the reply stream could not be read: {why}"
            )));
        }
        if let Some(error) = self.error {
            let kind = error["type"].as_str().unwrap_or("error").to_string();
            let body = json!({"type": "error", "error": error}).to_string();
            // Nothing was generated yet: the failure the provider would have answered with a
            // status, and the finder waits out an overload or a rate limit the same way.
            if self.message.is_none() {
                return Err(AnthropicPostError::Http {
                    status: status_for_error(&kind),
                    body,
                    retry_after: None,
                });
            }
            // Past the start: the call may have been billed, and it is still the provider's own
            // answer, waited out by its type (an overload, a rate limit), never as a network.
            return Err(AnthropicPostError::StreamError {
                status: status_for_error(&kind),
                error_type: kind,
                body,
            });
        }
        let Some(mut message) = self.message else {
            return Err(AnthropicPostError::Network(
                "the reply stream ended before the provider started answering".to_string(),
            ));
        };
        // A message is whole once it stopped, or once its final figures (the stop reason)
        // arrived and only the trailing `message_stop` was lost.
        let reported_stop = message["stop_reason"].as_str().is_some();
        if !self.stopped && !reported_stop {
            return Err(AnthropicPostError::StreamBroken(
                "the reply stream ended before the message did".to_string(),
            ));
        }
        let unread = self.cut_input.or_else(|| {
            (!self.inputs.is_empty()).then(|| "a tool call was never closed".to_string())
        });
        // Cut off at the token limit or at the end of the context window, or refused by the
        // provider, the call keeps the empty input its
        // block started with: the caller reads the stop reason first and never runs a call of such
        // a reply. None of them is damaged, so none may be asked for again as it is.
        let ended_early = matches!(
            message["stop_reason"].as_str(),
            Some("max_tokens" | WINDOW_FULL_STOP | "refusal")
        );
        if let Some(why) = unread.filter(|_| !ended_early) {
            let stop = message["stop_reason"].as_str().unwrap_or("none");
            return Err(AnthropicPostError::BadReply(format!(
                "the reply stream could not be read: {why} (stop reason: {stop})"
            )));
        }
        let mut content = Vec::with_capacity(self.blocks.len());
        for (i, block) in self.blocks.into_iter().enumerate() {
            match block {
                Some(b) => content.push(b),
                None => {
                    return Err(AnthropicPostError::BadReply(format!(
                        "the reply stream could not be read: content block {i} never started"
                    )))
                }
            }
        }
        message["content"] = Value::Array(content);
        Ok(message)
    }
}

/// The status a provider error type is answered with when it comes as a plain response.
fn status_for_error(kind: &str) -> u16 {
    match kind {
        "invalid_request_error" => 400,
        "authentication_error" => 401,
        "permission_error" => 403,
        "not_found_error" => 404,
        "request_too_large" => 413,
        "rate_limit_error" => 429,
        "overloaded_error" => 529,
        _ => 500,
    }
}

#[cfg(test)]
#[path = "finder_stream_tests.rs"]
mod tests;
