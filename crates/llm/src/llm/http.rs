use super::*;

/// Pull the full token accounting from a Claude `usage` object (CLI JSON or API response).
/// Returns `(input, output, cache_read, cache_creation)`. `input` folds in both cache
/// fields so it reflects all input-side billing; absent fields are treated as zero only
/// when `input_tokens` itself is present. `cache_read` and `cache_creation` are always
/// returned separately so the meter can track savings independently.
/// Build an [`LlmResponse`] from an Anthropic Messages-shaped object: the body of a real-time
/// `/v1/messages` reply, or the `message` of a succeeded Message Batches row. One parser for both
/// so the two can never disagree about what a response means.
///
/// `text` concatenates the content's text blocks; cost is computed from usage times the model's
/// list price (the API reports no dollar figure); `truncated` is [`is_cut_off`].
pub(super) fn messages_response(
    msg: &serde_json::Value,
    model: &str,
    backend: &str,
    basis: PriceBasis,
) -> LlmResponse {
    let text = msg["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("")
        })
        .unwrap_or_default();
    let (input_tokens, output_tokens, cache_read, cache_creation) = usage_tokens(&msg["usage"]);
    let cost_usd = usage_cost_usd(
        model,
        &CallUsage {
            input: input_tokens,
            output: output_tokens,
            cache_read,
            cache_creation,
            cache_creation_1h: msg["usage"]["cache_creation"]["ephemeral_1h_input_tokens"].as_u64(),
        },
        basis,
    );
    LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: None,
        text,
        model: model.to_string(),
        backend: backend.to_string(),
        cost_usd,
        input_tokens,
        output_tokens,
        cache_read_input_tokens: cache_read,
        cache_creation_input_tokens: cache_creation,
        or_cache_discount: None,
        truncated: is_cut_off(msg["stop_reason"].as_str()),
    }
}

/// The stop reason of a reply that ended because the model's context window was full, before the
/// request's own output limit.
pub const WINDOW_FULL_STOP: &str = "model_context_window_exceeded";

/// Whether a reply with this stop reason ends in the middle: at the output limit, or because the
/// context window was full. Its text is a part of an answer, never a malformed one.
fn is_cut_off(stop_reason: Option<&str>) -> bool {
    matches!(stop_reason, Some("max_tokens" | WINDOW_FULL_STOP))
}

/// The shared `reqwest::Client` for every Anthropic API call (`complete_api` + the
/// Message Batches path). Built ONCE, lazily, on first use.
///
/// Two problems this fixes: (1) `reqwest::Client::new()` has **no default timeout** — a
/// stalled TCP connection or a server that accepts the connection but never responds hangs
/// the call FOREVER. This is especially dangerous on the streaming completion path, which
/// previously had no backstop at all (the 600s `total_backstop` in `ai_audit.rs` only
/// wraps the NON-streaming branch). (2) building a fresh `Client` per call throws away
/// connection pooling/keep-alive, forcing a new TCP+TLS handshake on every single request
/// in what can be a scan with hundreds of calls.
///
/// `.timeout(600s)` bounds the whole request (connect + send + full response body,
/// including a streamed one) — matching `total_backstop`'s ceiling so neither path can
/// hang longer than the other. `.connect_timeout(10s)` fails fast when the TCP handshake
/// itself can't complete (DNS black hole, firewall drop), well before the 600s ceiling.
pub(crate) fn shared_http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            // Building a `Client` only fails on TLS backend init / DNS resolver setup —
            // an environment problem so fundamental that every other HTTP call in the
            // process would also be broken. Panicking here (once, lazily, on first real
            // use) surfaces that immediately rather than deferring to a confusing later
            // failure inside `complete_api`.
            .expect("failed to build the shared Anthropic API reqwest::Client")
    })
}

/// The Messages endpoint the API leg posts to: production's, or the test rig's dead address
/// while a test holds [`crate::api_base::DeadApiGuard`].
pub(super) fn messages_url() -> String {
    crate::api_base::anthropic_url("/v1/messages")
}

/// The shared client for STREAMED calls. Unlike [`shared_http_client`] it has no total timeout:
/// a healthy streamed reply may run for minutes, and the idle window
/// ([`Llm::complete_api_streaming`]) is what fails a dead one. Only the connect step is bounded.
pub(crate) fn shared_stream_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("failed to build the shared Anthropic streaming reqwest::Client")
    })
}

/// A `reqwest` response body read a chunk at a time.
struct ResponseChunks(reqwest::Response);

#[async_trait::async_trait]
impl crate::sse::ChunkSource for ResponseChunks {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.0
            .chunk()
            .await
            .map(|c| c.map(|b| b.to_vec()))
            .map_err(|e| e.to_string())
    }
}

/// One attempt at a streamed Messages call: send, then read the event stream under the idle
/// window. `Done` carries the folded message (shaped like a non-streaming reply); a stream that
/// died after delivering text is `Done` too, with the stop reason of a reply cut off at the limit
/// and its output recorded at `max_tokens` (see [`Llm::complete_api_streaming`]).
async fn stream_attempt(
    url: &str,
    key: &str,
    body: &serde_json::Value,
    idle: std::time::Duration,
    max_tokens: u64,
    on_delta: &mut (dyn FnMut(&str) + Send),
    progress: Option<&crate::turn_progress::TurnProgress>,
) -> crate::retry::StreamAttempt<serde_json::Value> {
    use crate::retry::{RawResponse, StreamAttempt};
    use crate::sse::{read_stream, SseAccumulator, StreamEnd};

    // The streaming client has no total timeout, so the wait for the response HEADERS is bounded
    // by the same idle window as the body: a server that accepts the connection and never
    // answers is a stall, not a hang for ever.
    let sent = tokio::time::timeout(
        idle,
        shared_stream_client()
            .post(url)
            .header("x-api-key", key)
            .header("anthropic-version", "2023-06-01")
            .header("content-type", "application/json")
            .json(body)
            .send(),
    )
    .await;
    let resp = match sent {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            return StreamAttempt::Connect(
                e.to_string(),
                e.is_connect(),
                e.is_timeout() && !e.is_connect(),
            )
        }
        Err(_) => {
            return StreamAttempt::Stalled(format!(
                "the reply stream went silent for {}s before any answer (set \
                 CAMERATA_LLM_IDLE_SECS to tune)",
                idle.as_secs()
            ))
        }
    };
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let retry_after = crate::retry::retry_after_from_headers(resp.headers());
        let request_id = resp
            .headers()
            .get("request-id")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp.text().await.unwrap_or_default();
        return StreamAttempt::Status(RawResponse {
            status,
            body,
            retry_after,
            request_id,
        });
    }
    // Every content event is progress on the turn (#984); a `ping` is not.
    let mut acc = SseAccumulator::noting(progress.cloned());
    let end = read_stream(&mut ResponseChunks(resp), idle, &mut acc, on_delta).await;
    if acc.is_finished() {
        // The model reported its stop reason; only the trailing `message_stop` was lost.
        return StreamAttempt::Done(acc.message(None));
    }
    match end {
        StreamEnd::Finished => StreamAttempt::Done(acc.message(None)),
        failed if acc.has_text() => {
            eprintln!(
                "[camerata-llm] the stream ended before the reply was finished ({failed:?}); \
                 keeping the text that arrived as a reply cut off at the limit"
            );
            StreamAttempt::Done(acc.message(Some(max_tokens)))
        }
        StreamEnd::Stalled(window) => StreamAttempt::Stalled(format!(
            "the reply stream went silent for {}s (set CAMERATA_LLM_IDLE_SECS to tune)",
            window.as_secs()
        )),
        StreamEnd::Broken(message) => match acc.provider_error() {
            Some((error_type, text)) => StreamAttempt::Provider {
                error_type: error_type.clone(),
                message: text.clone(),
            },
            None => StreamAttempt::Interrupted(message),
        },
    }
}

/// Build the Anthropic `content` value for a user message that may carry MULTIPLE
/// prompt-cache breakpoints — the single shared builder behind [`Llm::complete_api`],
/// [`build_batch_item`], and `count_tokens_body`, so the three call sites can never drift on
/// how a `cache_breakpoints` list turns into content blocks.
///
/// `breakpoints` is defensively re-filtered/sorted/deduped here even though
/// [`LlmRequest::with_cache_breakpoints`] already does this on the way in (in case a caller
/// sets the field directly): any offset that is `0` or `>= prompt.len()` is dropped so no
/// resulting block is ever empty (the Anthropic API rejects empty text blocks). The
/// surviving offsets split `prompt` into `N + 1` text blocks. When `with_cache_control` is
/// true, every block EXCEPT THE LAST carries `cache_control: {type: ephemeral, ttl: ...}` —
/// each breakpoint marks the end of one cacheable segment; the final (last) block is always
/// left uncached since it's the per-call varying suffix. `count_tokens` doesn't need the
/// `cache_control` tag (caching has no effect on that endpoint, only the block SPLIT
/// matters for an accurate count) so it calls this with `with_cache_control = false`.
///
/// Falls back to a plain JSON string (no content-block array) when no valid breakpoint
/// survives filtering — this covers both "caching not requested" (empty `breakpoints`) and
/// "every offset given was degenerate" (e.g. all `>= prompt.len()`).
pub(super) fn cached_user_content(
    prompt: &str,
    breakpoints: &[usize],
    with_cache_control: bool,
    ttl: CacheTtl,
) -> serde_json::Value {
    let len = prompt.len();
    let mut offsets: Vec<usize> = breakpoints
        .iter()
        .copied()
        .filter(|&b| b < len)
        .map(|b| {
            // Snap down to the nearest valid UTF-8 char boundary <= b so a multi-byte
            // sequence is never sliced in half.
            prompt
                .char_indices()
                .map(|(i, _)| i)
                .take_while(|&i| i <= b)
                .last()
                .unwrap_or(0)
        })
        .filter(|&o| o > 0)
        .collect();
    offsets.sort_unstable();
    offsets.dedup();

    if offsets.is_empty() {
        return serde_json::json!(prompt);
    }

    let mut blocks: Vec<&str> = Vec::with_capacity(offsets.len() + 1);
    let mut start = 0;
    for &end in &offsets {
        blocks.push(&prompt[start..end]);
        start = end;
    }
    blocks.push(&prompt[start..]);

    let n = blocks.len();
    let arr: Vec<serde_json::Value> = blocks
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            if with_cache_control && i + 1 < n {
                serde_json::json!({
                    "type": "text",
                    "text": text,
                    "cache_control": ttl.cache_control_json()
                })
            } else {
                serde_json::json!({ "type": "text", "text": text })
            }
        })
        .collect();
    serde_json::json!(arr)
}

impl Llm {
    /// API path: POST the Anthropic Messages API with the key.
    ///
    /// Prompt caching: when `req.cache_breakpoints` is non-empty, the user message is sent
    /// as a MULTI-BLOCK content array instead of a plain string — see
    /// [`cached_user_content`] for the exact shape. Camerata's audit pass uses up to two
    /// breakpoints: one after the shared repo map (re-reads across every chunk in a scan)
    /// and one after a chunk's code digest (re-reads across that chunk's rule-batches).
    /// Each cached block is cached for [`CacheTtl::from_env`]'s TTL (5m default, opt-in 1h).
    ///
    /// Prompt caching is GA (no beta header needed) as of this writing. With no breakpoints
    /// the request falls through to the plain-string path (no structural change) so
    /// non-caching callers are unaffected.
    ///
    /// RETRY: the POST goes through [`crate::retry::execute_with_retry`], which re-sends
    /// this EXACT request (same model, same body) on 429/529/5xx/network errors — up to 3
    /// extra attempts with exponential backoff (2s/8s/30s), honoring the server's
    /// `retry-after` header when present. 400/401/403 come back as a terminal
    /// non-success status on the first attempt (never retried) and fall through to the
    /// `bail!` below exactly as before. This never routes through
    /// [`call_with_fallback`]/a different model — a transient limit on the CHOSEN model is
    /// not a reason to silently answer from a different one.
    pub(super) async fn complete_api(
        &self,
        req: &LlmRequest,
        model: &str,
    ) -> anyhow::Result<LlmResponse> {
        self.complete_api_streaming(&self.messages_url(), req, model, &mut |_| {})
            .await
    }

    /// The API leg: the request is sent with `stream: true` and the server-sent events are read
    /// to the end of the reply, each text delta passed to `on_delta` as it arrives.
    ///
    /// Why a stream. The reply is generated for as long as it takes, minutes for a large
    /// `max_tokens`, and a fixed total timeout around a one-shot request turns a healthy long
    /// reply into a transport failure that is retried (a second payment for the same answer).
    /// A stream shows progress, so only SILENCE is a failure: the idle window
    /// (`CAMERATA_LLM_IDLE_SECS`, 120 seconds by default, the CLI leg's knob) governs, never the
    /// total time, and the output ceiling can follow the model's own limit.
    ///
    /// A stream that dies after delivering text is SALVAGED (as the CLI leg does): the text that
    /// arrived is returned as a reply cut off at the limit, so the stage keeps every complete
    /// entry in it and asks only for the rest. The output such a call was billed is unknown, so
    /// it is recorded at the request's cap (the most it could have generated): a spend limit
    /// never under-counts. A stream that stalls or breaks with NOTHING delivered is a Transport
    /// failure; a stall is retried once, the other failures on the standard schedule.
    pub(super) async fn complete_api_streaming(
        &self,
        url: &str,
        req: &LlmRequest,
        model: &str,
        on_delta: &mut (dyn FnMut(&str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let key = self.api_key.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "API backend selected but no Anthropic API key is configured; {}",
                crate::credentials::API_KEY_FIX_HINT
            )
        })?;

        let (mut body, cache_ttl) = realtime_body(req, model);
        let mut basis = PriceBasis::realtime();
        basis.cache_ttl = cache_ttl;
        body["stream"] = serde_json::json!(true);
        let max_tokens = body["max_tokens"].as_u64().unwrap_or(0);
        let idle = env_secs("CAMERATA_LLM_IDLE_SECS", 120);
        // Every attempt writes to the same listener; a retry only starts when nothing was
        // delivered, so no text is ever forwarded twice.
        let listener = tokio::sync::Mutex::new(on_delta);

        // NOTE: no `anthropic-beta` header — `prompt-caching-2024-07-31` is GA now (the
        // feature activates whenever a `cache_control` block is present, beta or not).
        let attempt = || async {
            let mut guard = listener.lock().await;
            stream_attempt(
                url,
                key,
                &body,
                idle,
                max_tokens,
                &mut **guard,
                self.turn_progress(),
            )
            .await
        };
        match crate::retry::execute_stream(attempt, self.sleeper(), model).await? {
            crate::retry::StreamResult::Done(message, _trail) => {
                self.api_response_or_refusal(&message, model, basis)
            }
            crate::retry::StreamResult::Http(out) => Err(http_failure("Anthropic API", out)),
        }
    }

    /// Turn a parsed Messages response into the call's result. A refusal is an `Err`, but a
    /// refused call is still BILLED, so its usage is folded into the ledger first
    /// (`complete` only records successes).
    pub(super) fn api_response_or_refusal(
        &self,
        v: &serde_json::Value,
        model: &str,
        basis: PriceBasis,
    ) -> anyhow::Result<LlmResponse> {
        if let Some(refusal) = refusal_error_billed(v, model, "api", basis) {
            // A refused call is billed: the ledger counts it now, and the error carries the
            // same usage so a run's spend cap can count it too.
            if let Some(billed) = refusal_billed(&refusal) {
                self.ledger_record(billed);
            }
            return Err(refusal);
        }
        Ok(messages_response(v, model, "api", basis))
    }
}

/// `last` (the final attempt's error) carrying the whole trail of attempts. An error that is not a
/// typed transport failure (a model refusal) passes through unchanged.
pub(super) fn with_full_trail(
    last: anyhow::Error,
    trail: Vec<crate::failure::AttemptRecord>,
) -> anyhow::Error {
    match crate::failure::call_failure_of(&last) {
        Some(f) => {
            let mut full = f.clone();
            full.attempts = trail;
            anyhow::Error::new(full)
        }
        None => last,
    }
}

/// The typed error for a terminal non-success HTTP answer from the Messages API: the message is
/// the one the transport has always returned, the class says what waiting or credentials could
/// do about it, and the trail holds every attempt (status, provider error, request id, waits).
pub(super) fn http_failure(what: &str, out: crate::retry::ApiOutcome) -> anyhow::Error {
    let status = reqwest::StatusCode::from_u16(out.status)
        .map(|s| s.to_string())
        .unwrap_or_else(|_| out.status.to_string());
    let (etype, emsg) = crate::failure::provider_error_of(&out.body);
    let (class, retryable) = crate::failure::classify_http(
        out.status,
        etype.as_deref(),
        emsg.as_deref().unwrap_or(&out.body),
    );
    let mut failure =
        crate::failure::LlmCallFailure::new(class, format!("{what} HTTP {status}: {}", out.body));
    failure.retryable = retryable;
    failure.attempts = out.attempts;
    failure.http = Some((out.status, out.body));
    anyhow::Error::new(failure)
}

/// Write the request's own `effort` (when it asks for one) into `body.output_config.effort`.
/// Must run BEFORE [`crate::model_registry::conform_messages_body`]: the conformer only fills
/// the model's effort default when none is present, so a caller-chosen effort wins. A blank
/// effort is treated as none. Sent only to a model that accepts an effort setting
/// ([`crate::model_registry::accepts_effort`]): the stage that chose it does not know which
/// model it will run on, and an older model answers the field with HTTP 400. The one place a
/// request's effort reaches a wire body (real-time and batch alike).
pub(super) fn apply_request_effort(req: &LlmRequest, model: &str, body: &mut serde_json::Value) {
    if !crate::model_registry::accepts_effort(model) {
        return;
    }
    if let Some(effort) = req
        .effort
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty())
    {
        set_output_config(body, "effort", serde_json::json!(effort));
    }
}

/// The `output_config.effort` an Anthropic Messages body for `model` carries when its request
/// asks for `requested`: the request's own effort where the model takes one
/// ([`apply_request_effort`]), else the default the conformer fills
/// ([`crate::model_registry::conform_messages_body`]). The same two steps every real-time and
/// batch body goes through, run on an empty body, so a record of a call's effort names what its
/// body carried. `None`: the body carries no effort and the model runs at its own default.
pub fn sent_effort(model: &str, requested: Option<&str>) -> Option<String> {
    let mut req = LlmRequest::new(String::new());
    req.effort = requested.map(str::to_string);
    let mut body = serde_json::json!({ "messages": [] });
    apply_request_effort(&req, model, &mut body);
    crate::model_registry::conform_messages_body(model, &mut body);
    body["output_config"]["effort"].as_str().map(str::to_string)
}

/// Set one key of `body.output_config`, keeping whatever else is already there (the effort and
/// the response format share the object).
fn set_output_config(body: &mut serde_json::Value, key: &str, value: serde_json::Value) {
    if !body["output_config"].is_object() {
        body["output_config"] = serde_json::json!({});
    }
    body["output_config"][key] = value;
}

/// Put the request's JSON Schema on the wire as `output_config.format`
/// (`{type: "json_schema", schema}`), for a model that accepts structured output. It works
/// alongside the streamed response, the adaptive thinking this crate asks of the 5.x models
/// (the grammar constrains the final answer only; thinking is free), the effort setting and
/// the Message Batches API. A request with no schema, or to a model that does not accept one,
/// is left as it was: the reply is free text. The one place a schema reaches a wire body
/// (real-time and batch alike).
pub(super) fn apply_response_schema(req: &LlmRequest, model: &str, body: &mut serde_json::Value) {
    if !req.sends_schema_to(model) {
        return;
    }
    if let Some(schema) = &req.response_schema {
        set_output_config(
            body,
            "format",
            serde_json::json!({ "type": "json_schema", "schema": schema }),
        );
    }
}

/// Whether a reply that came back from `backend` for model `model` was produced under the
/// request's schema: the request carried one, the call went to the Anthropic API (real-time or
/// batch; the CLI and OpenRouter ignore it) and the model accepts structured output. What the
/// run store records as the reply's path: `"schema"` or `"tolerant"`.
pub fn structured_output_used(asked_schema: bool, backend: &str, model: &str) -> bool {
    asked_schema
        && matches!(backend, "api" | "api/batch")
        && crate::model_registry::accepts_structured_output(model)
}

/// Ask a model that thinks before it writes to stream a SUMMARY of its thinking
/// (`thinking: {type: "adaptive", display: "summarized"}`). With the API's default display the
/// thinking phase sends nothing down the stream (the block opens, then one empty delta and a
/// signature when it ends), so a long think is silence that an idle window cannot tell from a
/// stall: the call would be killed, billed, and sent again. The summary deltas are progress and
/// nothing else: the stream reader keeps only `text_delta`s, so no thinking text is stored or
/// shown, and the display changes neither what the model thinks nor what it bills. Sent only to
/// a model of the 5.x line ([`crate::model_registry::accepts_effort`]); the batch path, which is
/// not streamed, does not ask for it. The real-time body only.
fn apply_thinking_display(model: &str, body: &mut serde_json::Value) {
    if crate::model_registry::accepts_effort(model) && body.get("thinking").is_none() {
        body["thinking"] = serde_json::json!({ "type": "adaptive", "display": "summarized" });
    }
}

/// The `max_tokens` a request is sent with: its own, never above what `model` can write in one
/// reply (the registry's `max_output`; a model the registry lists without a figure keeps the
/// request's own). The API answers a larger value with HTTP 400, and a stage's runaway ceiling
/// is a constant that does not know the model.
pub(super) fn request_max_tokens(req: &LlmRequest, model: &str) -> u32 {
    match crate::model_registry::max_output_for(model) {
        Some(limit) => req.max_tokens.min(limit),
        None => req.max_tokens,
    }
}

/// Pure request-body builder for [`Llm::complete_api`]: the user message (split into cached
/// blocks per `req.cache_breakpoints`), the optional system prompt, the request's own effort
/// ([`apply_request_effort`]), and then [`crate::model_registry::conform_messages_body`], the
/// one place a body is made valid for its model (effort default, fields the model rejects).
/// Kept separate from the HTTP call so the exact request shape is unit-testable without a
/// network.
pub(super) fn messages_request_body(
    req: &LlmRequest,
    model: &str,
    cache_ttl: CacheTtl,
) -> serde_json::Value {
    // The model-input chokepoint: the prompt and the system prompt go out redacted.
    let req = crate::model_input::guarded(req);
    let req = &*req;
    let marks = req.prompt_cache != PromptCache::Off;
    let user_content = cached_user_content(&req.prompt, &req.cache_breakpoints, marks, cache_ttl);
    let mut body = serde_json::json!({
        "model": model,
        "max_tokens": request_max_tokens(req, model),
        "messages": [{ "role": "user", "content": user_content }],
    });
    if let Some(system) = &req.system {
        body["system"] = match req.prompt_cache {
            // A block of its own, so the next request with the same text reads it back.
            PromptCache::Keep(ttl) if !system.is_empty() => serde_json::json!([{
                "type": "text",
                "text": system,
                "cache_control": ttl.cache_control_json(),
            }]),
            _ => serde_json::json!(system),
        };
    }
    apply_request_effort(req, model, &mut body);
    apply_response_schema(req, model, &mut body);
    apply_thinking_display(model, &mut body);
    if let Some(t) = req.temperature_for(model) {
        body["temperature"] = serde_json::json!(t);
    }
    crate::model_registry::conform_messages_body(model, &mut body);
    body
}

/// Pure request-body builder for [`Llm::count_tokens`] — mirrors `complete_api`'s content
/// shape (same `cache_breakpoints` block split, same `system` field) via
/// [`cached_user_content`], so the count reflects exactly what a real completion call for
/// this `req` would send. No `cache_control` block: `count_tokens` only needs the split for
/// an accurate count, not caching (caching has no effect on this endpoint). Kept separate
/// from the HTTP call so the body-shape logic is unit-testable without a network call.
pub(super) fn count_tokens_body(req: &LlmRequest, model: &str) -> serde_json::Value {
    // The model-input chokepoint: the count is asked over the redacted request.
    let req = crate::model_input::guarded(req);
    let req = &*req;
    let user_content = cached_user_content(
        &req.prompt,
        &req.cache_breakpoints,
        false,
        CacheTtl::from_env(),
    );
    let mut body = serde_json::json!({
        "model": model,
        "messages": [{ "role": "user", "content": user_content }],
    });
    if let Some(system) = &req.system {
        body["system"] = serde_json::json!(system);
    }
    // Same conformer as every other body (one path), then drop the one thing it adds that
    // cannot change a token count: `output_config.effort` is a generation setting, and this
    // endpoint only needs the token-bearing content.
    crate::model_registry::conform_messages_body(model, &mut body);
    if let Some(obj) = body.as_object_mut() {
        obj.remove("output_config");
    }
    body
}

/// Exact pre-audit input-token estimate via [`Llm::count_tokens`], falling back to `None`
/// on ANY failure (no key, network/HTTP error, malformed response) — callers are expected
/// to fall back to the existing heuristic estimate
/// (`camerata_ui_core::scan::estimate_audit_cost`) when this returns `None`, rather than
/// treating it as a hard failure. A free, exact number is a nice-to-have precision upgrade
/// on top of the heuristic, not a new way for the audit (or its cost quote) to fail.
pub async fn exact_input_token_count(llm: &Llm, req: &LlmRequest, model: &str) -> Option<u64> {
    match llm.count_tokens(req, model).await {
        Ok(n) => Some(n),
        Err(e) => {
            eprintln!(
                "[camerata-llm] exact count_tokens estimate unavailable, falling back to the \
                 heuristic estimate: {e}"
            );
            None
        }
    }
}

/// The body a real-time call sends, and the cache TTL it asks for. A request with no
/// [`LlmRequest::cache_ttl`] is the ordinary real-time body ([`messages_request_body`]). One that
/// has it is a WARM call for a Message Batch item: its body is exactly that item's `params`
/// ([`build_batch_item`]), so the provider, which keys the cache on the model, the system text,
/// the messages, the cache marks and every other setting, writes the entry the batch items read.
/// The real-time extras (`thinking` display) are left out for that reason: equality is the rule.
pub(super) fn realtime_body(req: &LlmRequest, model: &str) -> (serde_json::Value, CacheTtl) {
    match req.cache_ttl {
        None => {
            let ttl = match req.prompt_cache {
                PromptCache::Keep(ttl) => ttl,
                PromptCache::Transport | PromptCache::Off => CacheTtl::from_env(),
            };
            (messages_request_body(req, model, ttl), ttl)
        }
        Some(ttl) => (batch_params_body(req, model, ttl), ttl),
    }
}

impl Llm {
    /// Convenience accessor for the API key (needed by the batch polling loop to confirm
    /// the backend is viable before submitting). Returns `None` for the CLI backend.
    pub fn api_key(&self) -> Option<&str> {
        self.api_key.as_deref()
    }

    /// Call `POST /v1/messages/count_tokens` for an EXACT input-token count, without
    /// running (or billing for) a completion. Free on Anthropic's side. Used to replace
    /// the heuristic char-based pre-audit cost estimate with an exact one when a key is
    /// available — see [`crate::llm::exact_input_token_count`] for the graceful
    /// heuristic-fallback wrapper callers should actually use.
    ///
    /// Mirrors [`Self::complete_api`]'s request shape (system + one user message, same
    /// `cache_breakpoints` splitting) so the token count reflects exactly what a real
    /// completion call would send. Same retry policy as the rest of this API surface.
    pub async fn count_tokens(&self, req: &LlmRequest, model: &str) -> anyhow::Result<u64> {
        let key = self.api_key.as_ref().ok_or_else(|| {
            anyhow::anyhow!(
                "count_tokens requires the `api` backend and an Anthropic API key; {}",
                crate::credentials::API_KEY_FIX_HINT
            )
        })?;
        let body = count_tokens_body(req, model);
        let make_request = || {
            shared_http_client()
                .post(crate::api_base::anthropic_url("/v1/messages/count_tokens"))
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01")
                .header("content-type", "application/json")
                .json(&body)
        };
        let (status, text) = crate::retry::execute_with_retry(make_request).await?;
        if !status.is_success() {
            anyhow::bail!("count_tokens HTTP {status}: {text}");
        }
        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("parse count_tokens JSON: {e}"))?;
        v["input_tokens"]
            .as_u64()
            .ok_or_else(|| anyhow::anyhow!("count_tokens response missing `input_tokens`: {text}"))
    }
}
