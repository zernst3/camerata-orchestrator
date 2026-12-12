use super::*;

// The agent finder's turn, streamed (#984).
mod finder_stream;
pub(crate) use finder_stream::*;

/// Sends one provider request and reads the whole body. Both phases keep the typed `reqwest`
/// error in the chain (the `Display` of a `reqwest::Error` omits its source, so flattening it to
/// text loses the "timed out"), which is what `is_timeout_error` walks; a body that fails to read
/// is an error, never an empty string.
pub(super) async fn send_and_read(
    builder: reqwest::RequestBuilder,
    what: &str,
) -> anyhow::Result<(reqwest::StatusCode, String)> {
    let (status, _headers, text) = send_and_read_with_headers(builder, what).await?;
    Ok((status, text))
}

/// [`send_and_read`] that also hands back the reply's headers (the finder reads `retry-after`).
async fn send_and_read_with_headers(
    builder: reqwest::RequestBuilder,
    what: &str,
) -> anyhow::Result<(reqwest::StatusCode, reqwest::header::HeaderMap, String)> {
    let resp = builder
        .send()
        .await
        .map_err(|e| anyhow::Error::new(e).context(format!("{what} request failed")))?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let text = resp
        .text()
        .await
        .map_err(|e| anyhow::Error::new(e).context(format!("{what} response body failed")))?;
    Ok((status, headers, text))
}

/// True when the call failed by timing out: a typed `reqwest` timeout anywhere in the chain, or
/// the text of one (the OpenRouter path flattens the error to a string).
pub(super) fn is_timeout_error(e: &anyhow::Error) -> bool {
    e.chain().any(|c| {
        c.downcast_ref::<reqwest::Error>()
            .is_some_and(reqwest::Error::is_timeout)
            || c.to_string().to_ascii_lowercase().contains("timed out")
    })
}

/// The output cap both request bodies carry (`max_tokens`).
pub(super) const AGENT_MAX_OUTPUT_TOKENS: u64 = 8192;

// ─── provider call ────────────────────────────────────────────────────────────

/// Make one provider API call with the current conversation history and tool schemas.
///
/// `tool_schemas` is embedded in the request body via the OpenAI `tools` field.
/// The `LlmPort` trait doesn't natively carry tool schemas, so we build the
/// request body manually here and call the underlying HTTP client directly.
///
/// `session_id` enables sticky routing + KV-cache warmth (passed to OpenRouter via the
/// request body). `bust_cache` adds `X-OpenRouter-Cache-Clear: true` for one-shot cache
/// invalidation on stuck-loop retries. Both are no-ops for non-OR completers.
///
/// **Design note:** The `LlmPort` trait is designed for bare-LLM (no tools). To send
/// tool schemas, we build the full OpenRouter request body and post it directly, bypassing
/// the `LlmPort` abstraction for this specific call. The response normalization stays
/// shared. TODO(provider-agnostic-followup): extend `LlmRequest` to carry tool schemas so
/// the `LlmPort` trait covers the agentic path too.
pub(super) async fn call_provider(
    driver: &ApiAgentDriver,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
    bust_cache: bool,
) -> anyhow::Result<LlmResponse> {
    let completer = driver.completer.as_ref();
    let model = &driver.model;

    // ── Anthropic Messages API shape ───────────────────────────────────────
    // Selected explicitly via `with_shape(ApiShape::Anthropic)` AND with a key attached.
    // The Anthropic key is carried on the driver (resolved by `credentials::anthropic_api_key`), not
    // read off the completer. If the shape is Anthropic but no key is attached, fall
    // through to the schema-less LlmPort path so test stubs still work.
    if driver.shape == ApiShape::Anthropic {
        if let Some(key) = driver.anthropic_api_key.as_deref() {
            return call_anthropic_with_tools(key, model, system, messages, tool_schemas).await;
        }
        // No key attached (e.g. a stub-completer unit test on the Anthropic shape):
        // fall through to the LlmPort-trait path below.
    }

    // ── OpenRouter / OpenAI-compatible shape ───────────────────────────────
    // Attempt to downcast to OpenRouterCompleter for tool-schema support.
    // If the downcast fails (unknown completer type / stub), fall back to a schema-less
    // call via the LlmPort trait (works for text-only models + tests).
    let any = completer.as_any();

    if any.is::<crate::llm::OpenRouterCompleter>() {
        // Use OpenRouter directly with tool schemas + caching controls.
        let openrouter_key = get_openrouter_key_from_completer(completer)?;
        let (policy, registry) = get_policy_and_registry_from_completer(completer)?;
        call_openrouter_with_tools(
            &openrouter_key,
            model,
            system,
            messages,
            tool_schemas,
            &driver.session_id,
            bust_cache,
            &policy,
            &registry,
        )
        .await
    } else {
        // Fallback: use the LlmPort trait (no tool schemas — text only).
        // This handles test stubs and future completers.
        // TODO(provider-agnostic-followup): wire tool schemas into the LlmPort trait.
        let prompt = messages_to_text_prompt(messages);
        let mut req = LlmRequest::new(prompt).with_model(model);
        if let Some(sys) = system {
            req = req.with_system(sys);
        }
        completer.complete(req).await
    }
}

/// Extract the OpenRouter API key from an `OpenRouterCompleter` reference.
/// The field is private, so we use the `as_any` downcast + a dedicated accessor.
fn get_openrouter_key_from_completer(completer: &dyn LlmPort) -> anyhow::Result<String> {
    // `OpenRouterCompleter` is in the same crate; we access the key via a helper method
    // added below (see `impl OpenRouterCompleter` extension).
    let any = completer.as_any();
    let or = any
        .downcast_ref::<crate::llm::OpenRouterCompleter>()
        .ok_or_else(|| anyhow::anyhow!("expected OpenRouterCompleter"))?;
    Ok(or.api_key_for_agent())
}

/// Extract the provider-safety policy + model registry from an `OpenRouterCompleter`
/// reference — the SAME two values `OpenRouterCompleter::call_api_inner` (the bare-LLM
/// path, in `camerata-llm`) enforces with, so this direct-HTTP tool-schema path
/// (`call_openrouter_with_tools`) can never drift from it. See
/// `crate::llm::OpenRouterCompleter::policy_for_agent` / `registry_for_agent`.
fn get_policy_and_registry_from_completer(
    completer: &dyn LlmPort,
) -> anyhow::Result<(
    crate::provider_policy::ProviderPolicy,
    crate::model_registry::ModelRegistry,
)> {
    let any = completer.as_any();
    let or = any
        .downcast_ref::<crate::llm::OpenRouterCompleter>()
        .ok_or_else(|| anyhow::anyhow!("expected OpenRouterCompleter"))?;
    Ok((or.policy_for_agent(), or.registry_for_agent()))
}

/// The conversation as a model may see it: the system prompt and every message (user turns,
/// assistant turns with their tool calls, tool results) with each secret value replaced by its
/// redacted form. This direct-HTTP path does not pass the transports in `camerata-llm`, so it
/// passes the same chokepoint (`camerata_llm::model_input`) here, in both body builders. Text
/// that holds no secret is unchanged. Also returns, per message, whether redaction rewrote an
/// ASSISTANT turn: that is an edit to what the model wrote. A user turn or tool result that is
/// redacted was redacted on its first send too, and on every send since, so the model has only
/// ever seen the redacted text and nothing it holds changed between turns.
pub(crate) fn redact_conversation(
    system: Option<&str>,
    messages: &[Value],
) -> (Option<String>, Vec<Value>, Vec<bool>) {
    let system = system.map(|s| camerata_llm::model_input::redact_for_model(s).into_owned());
    let mut messages = messages.to_vec();
    let mut edited = Vec::with_capacity(messages.len());
    for message in &mut messages {
        let assistant = message["role"] == "assistant";
        edited.push(camerata_llm::model_input::redact_json_for_model(message) > 0 && assistant);
    }
    (system, messages, edited)
}

/// Drop the thinking blocks (`thinking` and `redacted_thinking`) from every assistant turn at or
/// after the first message `edited` marks. Fable 5.2 answers a request that sends a thinking block
/// back after any edit to an earlier message with HTTP 400 ("The block is bound to a different
/// conversation"), and sending the same body again does not clear it. Turns before the first edit
/// are sent as the model wrote them.
fn drop_thinking_after_edit(messages: &mut [Value], edited: &[bool]) {
    let Some(first) = edited.iter().position(|e| *e) else {
        return;
    };
    for message in messages.iter_mut().skip(first) {
        if message["role"] != "assistant" {
            continue;
        }
        if let Some(blocks) = message["content"].as_array_mut() {
            blocks
                .retain(|b| !matches!(b["type"].as_str(), Some("thinking" | "redacted_thinking")));
        }
    }
}

/// The OpenRouter chat-completions body for one turn of the agentic loop (pure, no HTTP): an
/// optional system message with a cache breakpoint, the conversation so far (assistant turns,
/// tool calls and tool results included), the tool schemas and the provider constraint.
///
/// Every text in `system` and `messages` is model input, so it passes the model-input chokepoint
/// (`camerata_llm::model_input`) on its way in: no raw secret is sent, whatever an earlier tool
/// result or assistant turn carried.
pub(super) fn build_openrouter_agent_body(
    model: &str,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
    session_id: &str,
    provider_constraint: Option<Value>,
) -> Value {
    let (system, mut messages, edited) = redact_conversation(system, messages);
    drop_thinking_after_edit(&mut messages, &edited);
    let (system, messages) = (system.as_deref(), messages.as_slice());
    // Build the full messages array with an optional system message prepended.
    // The system message gets a `cache_control` breakpoint so Anthropic-compatible
    // models routed via OpenRouter cache the static system prefix once per session.
    let mut full_messages: Vec<Value> = Vec::new();
    if let Some(sys) = system {
        full_messages.push(serde_json::json!({
            "role": "system",
            "content": [{
                "type": "text",
                "text": sys,
                "cache_control": {"type": "ephemeral", "ttl": "1h"}
            }],
        }));
    }
    full_messages.extend_from_slice(messages);

    let mut body = serde_json::json!({
        "model": model,
        "messages": full_messages,
        "max_tokens": AGENT_MAX_OUTPUT_TOKENS,
        // Sticky routing: same backend slot across all turns so the KV cache stays warm.
        "session_id": session_id,
    });
    if !tool_schemas.is_empty() {
        body["tools"] = Value::Array(tool_schemas.to_vec());
        // "auto" = model decides whether to call a tool or respond with text.
        body["tool_choice"] = serde_json::json!("auto");
    }
    if let Some(constraint) = provider_constraint {
        body["provider"] = constraint;
    }
    body
}

/// POST directly to OpenRouter's `/api/v1/chat/completions` with tool schemas included.
///
/// `session_id` enables sticky routing + KV-cache warmth from request #1.
/// `bust_cache` adds `X-OpenRouter-Cache-Clear: true` to force a fresh model call
/// (use on stuck-loop / bad-cached-response retries).
#[allow(clippy::too_many_arguments)]
async fn call_openrouter_with_tools(
    api_key: &str,
    model: &str,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
    session_id: &str,
    bust_cache: bool,
    // THE TRUST CORE, second call site: the agentic/tool-schema path bypasses
    // `OpenRouterCompleter::call_api_inner` (it builds + posts the body directly, see
    // the module docs on `call_provider`), so the SAME provider-safety enforcement is
    // re-applied here rather than shared through one code path. `policy` and `registry`
    // are pulled from the driver's `OpenRouterCompleter` via
    // `get_policy_and_registry_from_completer` — the identical values
    // `call_api_inner` would use for the same run, so the two call sites can't disagree.
    policy: &crate::provider_policy::ProviderPolicy,
    registry: &crate::model_registry::ModelRegistry,
) -> anyhow::Result<LlmResponse> {
    let started = std::time::Instant::now();
    // Resolve the provider-safety constraint BEFORE building the request body — see
    // `crate::provider_policy::provider_constraint_for_request` for the fail-closed
    // contract (never an unconstrained request while safe_mode is on).
    let safe_providers = registry
        .ensure_safe_providers_loaded(Some(api_key), model)
        .await;
    let provider_constraint =
        crate::provider_policy::provider_constraint_for_request(policy, &safe_providers, model)
            .map_err(|reason| {
                anyhow::anyhow!("OpenRouter provider-safety check refused this request: {reason}")
            })?;

    let body = build_openrouter_agent_body(
        model,
        system,
        messages,
        tool_schemas,
        session_id,
        provider_constraint,
    );

    let mut builder = agent_http_client()
        .post(camerata_llm::api_base::openrouter_url(
            "/api/v1/chat/completions",
        ))
        .header("Authorization", format!("Bearer {api_key}"))
        .header("Content-Type", "application/json")
        .header("HTTP-Referer", "https://camerata.ai")
        .header("X-Title", "Camerata")
        // Enable OpenRouter response-level caching; `cache_discount` in the body tracks savings.
        .header("X-OpenRouter-Cache", "true");
    if bust_cache {
        builder = builder.header("X-OpenRouter-Cache-Clear", "true");
    }

    let (status, text) = send_and_read(builder.json(&body), "OpenRouter API").await?;
    if !status.is_success() {
        anyhow::bail!("OpenRouter API HTTP {status}: {text}");
    }

    let v: Value = serde_json::from_str(&text)
        .map_err(|e| anyhow::anyhow!("parse OpenRouter response JSON: {e}"))?;

    // Extract text content from the first choice.
    let choice = v["choices"]
        .as_array()
        .and_then(|c| c.first())
        .cloned()
        .unwrap_or_default();

    // The raw LlmResponse carries the full JSON for normalization by `parse_response`.
    // We embed the raw provider response in the `text` field as JSON so the normalizer
    // can access `tool_calls`. This is the "raw pass-through" strategy.
    let raw_json = serde_json::to_string(&choice).unwrap_or_default();
    let input_tokens = v["usage"]["prompt_tokens"].as_u64();
    let output_tokens = v["usage"]["completion_tokens"].as_u64();
    let model_returned = v["model"].as_str().unwrap_or(model).to_string();
    // Track OR response-level cache savings; log when non-zero.
    let or_cache_discount = v["cache_discount"].as_f64();
    if let Some(d) = or_cache_discount {
        if d > 0.0 {
            eprintln!(
                "[camerata-server/api_agent_driver] OpenRouter cache_discount={d:.2} \
                 session={session_id} model={model_returned}"
            );
        }
    }

    Ok(LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)),
        text: raw_json,
        model: model_returned,
        backend: "openrouter/api/agentic".to_string(),
        // OpenRouter reports the dollars a call was billed; absent, the loop prices the tokens
        // from the registry.
        cost_usd: v["usage"]["cost"].as_f64(),
        input_tokens,
        output_tokens,
        cache_read_input_tokens: 0,
        cache_creation_input_tokens: 0,
        or_cache_discount,
        truncated: false,
    })
}

/// The provider-neutral marker that terminates the Layer-2 grounding block in a prompt (emitted
/// by `grounding::assemble`). The prompt builders stay provider-neutral: they never mention
/// Anthropic and never place a `cache_control`. This body builder is the ONLY place that knows
/// how to translate the layering into Anthropic's cache breakpoints, so it detects the end of
/// Layer 2 by this marker and splits the first user message there.
pub(super) const LAYER2_GROUNDING_TERMINATOR: &str = "=== END PROJECT GROUNDING ===";

/// Split a first-user-message string into its cacheable stable prefix (Layer 1 in the system
/// block already, plus Layer 2 grounding here) and its volatile Layer-3 tail, using the
/// grounding terminator. Returns `Some((prefix, tail))` only when the marker is present AND
/// there is real Layer-3 content after it (so we never place a degenerate breakpoint at the very
/// end). The prefix INCLUDES the terminator line so the whole grounding block is cached.
///
/// Provider-neutral by construction: the builders emit the marker via `grounding::assemble`
/// without knowing this split exists; only the Anthropic body builder consumes it.
pub(super) fn split_grounding_prefix(text: &str) -> Option<(&str, &str)> {
    let idx = text.find(LAYER2_GROUNDING_TERMINATOR)?;
    // Boundary = just past the terminator marker (end of Layer 2).
    let boundary = idx + LAYER2_GROUNDING_TERMINATOR.len();
    let (prefix, tail) = text.split_at(boundary);
    // Only split when there is non-whitespace Layer-3 content after the boundary; otherwise the
    // second breakpoint would be redundant with the end of the message.
    if tail.trim().is_empty() {
        return None;
    }
    Some((prefix, tail))
}

/// Wrap a first-user-message `Value` (whose content is a plain string) in a two-block content
/// array with a `cache_control` breakpoint at the end of the Layer-2 grounding prefix, when that
/// message carries a grounding block. Any other message (tool_result arrays, non-string content,
/// or a message with no grounding marker) is returned unchanged. Pure: testable without HTTP.
///
/// This is the "end of Layer 2" breakpoint from the cache-layering design: the system block
/// caches Layer 1, and this caches Layer 1+2's continuation in the first user turn, so only the
/// volatile Layer-3 tail is billed at full price on each turn.
fn apply_grounding_cache_breakpoint(first_user_msg: &Value) -> Value {
    let Some(content) = first_user_msg.get("content").and_then(Value::as_str) else {
        return first_user_msg.clone();
    };
    let Some((prefix, tail)) = split_grounding_prefix(content) else {
        return first_user_msg.clone();
    };
    let mut msg = first_user_msg.clone();
    msg["content"] = serde_json::json!([
        {
            "type": "text",
            "text": prefix,
            "cache_control": {"type": "ephemeral"}
        },
        {
            "type": "text",
            "text": tail
        }
    ]);
    msg
}

/// Build the Anthropic Messages API request body (pure — no HTTP). Returns the body and
/// whether prompt-caching is active (drives the `anthropic-beta` header in the caller).
///
/// Extracted so the request shape is unit-testable without a live HTTP endpoint. The body
/// carries: `model`, `max_tokens`, `messages` (already Anthropic-shaped, including
/// tool_result user messages), a top-level `system` text block with a `cache_control`
/// ephemeral breakpoint (when a system prompt is present), and `tools` in Anthropic format
/// (`{name, description, input_schema}`) with `tool_choice: {type:"auto"}`.
///
/// CACHE LAYERING: two `cache_control` breakpoints are placed, both provider-neutral in the
/// builders (which never mention Anthropic):
///   - the top-level `system` block = the end of Layer 1 (kernel + role);
///   - the end of the Layer-2 grounding block INSIDE the first user message (detected via the
///     grounding terminator marker), so Layer 2 is cached too and only the volatile Layer-3 tail
///     is billed at full price on each turn.
pub(crate) fn build_anthropic_request_body(
    model: &str,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
) -> (Value, bool) {
    let (system, mut messages, edited) = redact_conversation(system, messages);
    drop_thinking_after_edit(&mut messages, &edited);
    let (system, messages) = (system.as_deref(), messages.as_slice());
    // Place the Layer-2 grounding breakpoint on the FIRST user message when it carries a
    // grounding block. Every other message is passed through untouched.
    let mut use_caching = false;
    let shaped_messages: Vec<Value> = messages
        .iter()
        .enumerate()
        .map(|(i, m)| {
            if i == 0 && m.get("role").and_then(Value::as_str) == Some("user") {
                let shaped = apply_grounding_cache_breakpoint(m);
                // A shaped (array-content) first message means a grounding breakpoint was placed,
                // so the beta header must be sent even if there is no system prompt.
                if shaped.get("content").map(Value::is_array).unwrap_or(false) {
                    use_caching = true;
                }
                shaped
            } else {
                m.clone()
            }
        })
        .collect();

    let mut body = serde_json::json!({
        "model": model,
        "max_tokens": AGENT_MAX_OUTPUT_TOKENS,
        "messages": shaped_messages,
    });

    // Top-level `system` with a prompt-cache breakpoint on the static prefix. Sending it
    // as a single text block with `cache_control` (rather than a bare string) lets the
    // Anthropic prompt-caching beta cache the system prefix across the multi-turn loop.
    if let Some(sys) = system {
        body["system"] = serde_json::json!([{
            "type": "text",
            "text": sys,
            "cache_control": {"type": "ephemeral"}
        }]);
        use_caching = true;
    }

    if !tool_schemas.is_empty() {
        body["tools"] = Value::Array(tool_schemas.to_vec());
        // "auto" = let the model decide whether to call a tool or respond with text.
        body["tool_choice"] = serde_json::json!({"type": "auto"});
    }

    // The one place a body is made valid for its model (effort default, rejected fields).
    crate::model_registry::conform_messages_body(model, &mut body);

    (body, use_caching)
}

/// [`build_anthropic_request_body`] with the caller's output limit for the turn instead of
/// [`AGENT_MAX_OUTPUT_TOKENS`]. Everything else (redaction of the whole conversation, the dropped
/// thinking blocks after an edit, the model's conforming) is the one builder above.
pub(crate) fn build_anthropic_request_body_with_limit(
    model: &str,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
    max_tokens: u32,
) -> (Value, bool) {
    let (mut body, use_caching) =
        build_anthropic_request_body(model, system, messages, tool_schemas);
    body["max_tokens"] = serde_json::json!(max_tokens);
    (body, use_caching)
}

/// POST directly to the Anthropic Messages API (`/v1/messages`) with tool schemas in
/// Anthropic format.
///
/// Mirrors `call_openrouter_with_tools`, but speaks the Anthropic wire shape (verified
/// against `llm.rs::complete_api` for the exact headers + version):
/// - URL `https://api.anthropic.com/v1/messages`
/// - headers `x-api-key: <key>` + `anthropic-version: 2023-06-01` (+ the prompt-caching
///   beta header when a `cache_control` breakpoint is set on the system block)
/// - body with a TOP-LEVEL `system` field (with a `cache_control` ephemeral breakpoint so
///   the static system prefix is cached per Anthropic prompt caching), `messages`,
///   `max_tokens`, and `tools` in Anthropic format (`[{name, description, input_schema}]`).
///
/// The `messages` array already carries Anthropic-shaped tool-result user messages
/// (see [`append_tool_results`]). The response is passed through verbatim as JSON so the
/// shared [`parse_response`] normalizer parses the Anthropic `content[].type=="tool_use"`
/// blocks — the same normalizer the OpenRouter path uses for text/tool calls.
async fn call_anthropic_with_tools(
    api_key: &str,
    model: &str,
    system: Option<&str>,
    messages: &[Value],
    tool_schemas: &[Value],
) -> anyhow::Result<LlmResponse> {
    let (body, use_caching) = build_anthropic_request_body(model, system, messages, tool_schemas);
    // The agent driver keeps its own client and its 600 s bound; only the finder has the 30
    // minute one ([`post_anthropic_body_streamed`]).
    post_anthropic_body_to(
        agent_http_client(),
        &anthropic_messages_url(),
        api_key,
        &body,
        use_caching,
    )
    .await
    .map_err(AnthropicPostError::into_anyhow)
}

/// Why one POST of a Messages body did not give a usable reply. The finder loop needs the parts
/// (status, body, `retry-after`, the whole refused reply); [`Self::into_anyhow`] gives the
/// plain errors the agent loop has always returned.
#[derive(Debug)]
pub(crate) enum AnthropicPostError {
    /// The API answered with a non-success status.
    Http {
        status: u16,
        body: String,
        retry_after: Option<std::time::Duration>,
    },
    /// The request never got an answer (connect, timeout, dropped connection).
    Network(String),
    /// The request was sent and the wait for its reply (or its body) timed out: past connecting,
    /// so the provider took the request and did not answer in time. A connect time-out is
    /// [`Self::Network`].
    ReplyTimeout(String),
    /// HTTP 200 with `stop_reason: "refusal"`: the whole reply, usage included.
    Refusal(Value),
    /// A success status with a body that is not JSON, or a stream that does not fold into a
    /// message.
    BadReply(String),
    /// A streamed reply broke after the provider started answering (#984): the body broke or
    /// ended before the message did. Past the start the call may have been billed, so it is
    /// counted like [`Self::ReplyTimeout`].
    StreamBroken(String),
    /// The provider sent an `error` event after it started answering: an overload or a rate
    /// limit mid-stream. `status` is the one a plain response of `error_type` comes with and
    /// `body` the error as a plain response's body, so the finder waits it out by its type as it
    /// does [`Self::Http`]. Past the start the call may have been billed, so it is counted like
    /// [`Self::ReplyTimeout`].
    StreamError {
        error_type: String,
        status: u16,
        body: String,
    },
}

impl AnthropicPostError {
    /// The error the agent loop returns for this failure (the same texts as ever).
    pub(crate) fn into_anyhow(self) -> anyhow::Error {
        match self {
            Self::Http { status, body, .. } => {
                anyhow::anyhow!("Anthropic API HTTP {}: {body}", status_text(status))
            }
            Self::Network(e) | Self::ReplyTimeout(e) | Self::StreamBroken(e) => {
                anyhow::anyhow!("Anthropic API request failed: {e}")
            }
            Self::StreamError {
                error_type, body, ..
            } => anyhow::anyhow!("Anthropic API stream error ({error_type}): {body}"),
            Self::Refusal(v) => crate::llm::refusal_error(&v)
                .unwrap_or_else(|| anyhow::anyhow!("the model refused the request")),
            Self::BadReply(e) => anyhow::anyhow!("parse Anthropic response JSON: {e}"),
        }
    }
}

/// The status as `reqwest::StatusCode` prints it ("429 Too Many Requests").
fn status_text(status: u16) -> String {
    reqwest::StatusCode::from_u16(status).map_or_else(|_| status.to_string(), |s| s.to_string())
}

/// The Messages endpoint: production's, or the test rig's dead address while a test holds
/// `camerata_llm::api_base::DeadApiGuard`.
fn anthropic_messages_url() -> String {
    camerata_llm::api_base::anthropic_url("/v1/messages")
}

/// POST an already built Messages `body` through `client` to `url` and read the reply: the
/// second half of [`call_anthropic_with_tools`], reachable on its own so a caller that builds the
/// body itself sees the typed failure (a test points it at a local listener). The agent finder
/// streams its turns instead ([`post_anthropic_body_streamed`], #984).
pub(crate) async fn post_anthropic_body_to(
    client: &reqwest::Client,
    url: &str,
    api_key: &str,
    body: &Value,
    use_caching: bool,
) -> Result<LlmResponse, AnthropicPostError> {
    let started = std::time::Instant::now();
    let model = body["model"].as_str().unwrap_or_default().to_string();
    let mut builder = client
        .post(url)
        .header("x-api-key", api_key)
        .header("anthropic-version", ANTHROPIC_VERSION)
        .header("content-type", "application/json");
    // Only sent when a cache_control breakpoint is present, mirroring llm.rs::complete_api.
    if use_caching {
        builder = builder.header("anthropic-beta", "prompt-caching-2024-07-31");
    }

    let (status, headers, text) = send_and_read_with_headers(builder.json(body), "Anthropic API")
        .await
        .map_err(|e| {
            // Past connecting, a timed out wait for the reply or its body is the provider's.
            let reply_timeout = e.chain().any(|c| {
                c.downcast_ref::<reqwest::Error>()
                    .is_some_and(|r| r.is_timeout() && !r.is_connect())
            });
            if reply_timeout {
                AnthropicPostError::ReplyTimeout(format!("{e:#}"))
            } else {
                AnthropicPostError::Network(format!("{e:#}"))
            }
        })?;
    let retry_after = headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map(std::time::Duration::from_secs);
    if !status.is_success() {
        return Err(AnthropicPostError::Http {
            status: status.as_u16(),
            body: text,
            retry_after,
        });
    }

    let v: Value =
        serde_json::from_str(&text).map_err(|e| AnthropicPostError::BadReply(e.to_string()))?;
    reply_from_message(v, &model, started)
}

/// The reply of one finder or agent turn from the whole Messages response `v` (a non-streamed
/// body, or the message a stream folds into): a refusal is its own failure, and the response is
/// passed through whole as the reply's text with its usage read out.
pub(crate) fn reply_from_message(
    v: Value,
    model: &str,
    started: std::time::Instant,
) -> Result<LlmResponse, AnthropicPostError> {
    // `stop_reason: "refusal"` arrives with HTTP 200 and no usable content. Parsed as a
    // normal turn it would be an empty final answer; fail the turn instead.
    if v["stop_reason"].as_str() == Some("refusal") {
        return Err(AnthropicPostError::Refusal(v));
    }

    // Pass the FULL response object through as `text`: it has the `content` array the
    // normalizer's Anthropic branch reads (`content[].type=="tool_use"` / `"text"`).
    let raw_json = serde_json::to_string(&v).unwrap_or_default();
    let input_tokens = v["usage"]["input_tokens"].as_u64();
    let output_tokens = v["usage"]["output_tokens"].as_u64();
    let cache_read = v["usage"]["cache_read_input_tokens"].as_u64().unwrap_or(0);
    let cache_creation = v["usage"]["cache_creation_input_tokens"]
        .as_u64()
        .unwrap_or(0);
    let model_returned = v["model"].as_str().unwrap_or(model).to_string();

    Ok(LlmResponse {
        reported_model: None,
        cli_cost_usd: None,
        elapsed_ms: Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)),
        text: raw_json,
        model: model_returned,
        backend: "anthropic/api/agentic".to_string(),
        cost_usd: None,
        input_tokens,
        output_tokens,
        cache_read_input_tokens: cache_read,
        cache_creation_input_tokens: cache_creation,
        or_cache_discount: None,
        truncated: false,
    })
}

/// Fallback for completers that don't support tool schemas: squash the message
/// history into a single text prompt.
fn messages_to_text_prompt(messages: &[Value]) -> String {
    messages
        .iter()
        .filter_map(|m| {
            let role = m["role"].as_str().unwrap_or("unknown");
            let content = m["content"].as_str().unwrap_or("");
            if content.is_empty() {
                None
            } else {
                Some(format!("[{role}]\n{content}"))
            }
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

// ─── response normalization ───────────────────────────────────────────────────

/// The normalized result of one provider response turn.
pub(crate) enum ParsedResponse {
    /// The model emitted a text completion with no further tool calls (final turn).
    FinalText(String),
    /// The model wants to call one or more tools.
    ToolCalls {
        /// The raw assistant message to append to conversation history.
        raw_assistant_msg: Value,
        /// Normalized tool invocations.
        calls: Vec<ToolInvocation>,
    },
}

/// Normalize a provider `LlmResponse` into either a final text or a list of tool calls.
///
/// Handles:
/// - **OpenAI/OpenRouter style**: `choices[0].message.tool_calls[]` with
///   `function.{name, arguments}` (arguments is a JSON string).
/// - **Anthropic style**: `content[]` blocks with `type: "tool_use"` carrying
///   `{id, name, input}` (input is already a JSON object).
/// - **Plain text**: `choices[0].message.content` (OpenAI) or `content[0].text` (Anthropic).
///
/// The `LlmResponse.text` field carries the raw JSON of the choice/message, as produced
/// by `call_openrouter_with_tools`. For non-tool fallback completers it is a plain string.
pub(crate) fn parse_response(resp: &LlmResponse) -> ParsedResponse {
    // First try: interpret `text` as a JSON object (the raw choice from our tool-aware call).
    if let Ok(choice) = serde_json::from_str::<Value>(&resp.text) {
        // ── OpenAI / OpenRouter format ────────────────────────────────────
        // shape: {message: {role, content, tool_calls: [{id, type, function: {name, arguments}}]}}
        if let Some(msg) = choice.get("message") {
            let tool_calls = msg["tool_calls"].as_array().cloned().unwrap_or_default();
            if !tool_calls.is_empty() {
                let calls: Vec<ToolInvocation> = tool_calls
                    .into_iter()
                    .filter_map(|tc| normalize_openai_tool_call(&tc))
                    .collect();
                if !calls.is_empty() {
                    // Reconstruct the assistant message for history.
                    let raw_msg = serde_json::json!({
                        "role": "assistant",
                        "content": msg["content"],
                        "tool_calls": msg["tool_calls"],
                    });
                    return ParsedResponse::ToolCalls {
                        raw_assistant_msg: raw_msg,
                        calls,
                    };
                }
            }
            // Plain text content (OpenAI shape, no tool calls).
            if let Some(text) = msg["content"].as_str() {
                return ParsedResponse::FinalText(text.to_string());
            }
        }

        // ── Anthropic format ──────────────────────────────────────────────
        // shape: {content: [{type: "text"|"tool_use", ...}], stop_reason: "tool_use"|"end_turn"}
        if let Some(blocks) = choice["content"].as_array() {
            let tool_use_blocks: Vec<ToolInvocation> = blocks
                .iter()
                .filter(|b| b["type"] == "tool_use")
                .filter_map(normalize_anthropic_tool_use)
                .collect();

            if !tool_use_blocks.is_empty() {
                let raw_msg = serde_json::json!({
                    "role": "assistant",
                    "content": choice["content"],
                });
                return ParsedResponse::ToolCalls {
                    raw_assistant_msg: raw_msg,
                    calls: tool_use_blocks,
                };
            }

            // Extract text from the first text block.
            let text = blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("");
            if !text.is_empty() {
                return ParsedResponse::FinalText(text);
            }
        }
    }

    // Fallback: the text field is a plain string (non-tool fallback completer path).
    ParsedResponse::FinalText(resp.text.clone())
}

/// Normalize an OpenAI-style `tool_calls` entry.
///
/// Shape: `{id: "...", type: "function", function: {name: "...", arguments: "<JSON string>"}}`
pub(super) fn normalize_openai_tool_call(tc: &Value) -> Option<ToolInvocation> {
    let id = tc["id"].as_str()?.to_string();
    let name = tc["function"]["name"].as_str()?.to_string();
    let args_str = tc["function"]["arguments"].as_str().unwrap_or("{}");
    let input =
        serde_json::from_str::<Value>(args_str).unwrap_or(Value::Object(Default::default()));
    Some(ToolInvocation { id, name, input })
}

/// Normalize an Anthropic `tool_use` content block.
///
/// Shape: `{type: "tool_use", id: "...", name: "...", input: {...}}`
pub(super) fn normalize_anthropic_tool_use(block: &Value) -> Option<ToolInvocation> {
    let id = block["id"].as_str()?.to_string();
    let name = block["name"].as_str()?.to_string();
    let input = block["input"].clone();
    Some(ToolInvocation { id, name, input })
}

/// The agent driver's HTTP client: a 600 s total and 10 s connect bound, so a stalled
/// connection ends as an error instead of hanging the run.
fn agent_http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .connect_timeout(std::time::Duration::from_secs(10))
            .build()
            .expect("failed to build the agent HTTP client")
    })
}

/// The most one finder call may take in all, from the request to the last byte of the reply. A
/// turn with long thinking and a large file can take close to ten minutes without streaming.
pub(crate) const FINDER_TOTAL_TIMEOUT: std::time::Duration =
    std::time::Duration::from_secs(30 * 60);
/// How long the finder waits to connect (the same as the agent driver's client).
pub(crate) const FINDER_CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
/// How often the finder's connections send a keep-alive probe, so a long silent wait for the
/// reply is not dropped by a middlebox.
const FINDER_TCP_KEEPALIVE: std::time::Duration = std::time::Duration::from_secs(30);

/// A client for the finder's calls with the given limits (a test passes short ones) and TCP
/// keep-alive.
pub(crate) fn build_finder_http_client(
    total: std::time::Duration,
    connect: std::time::Duration,
) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(total)
        .connect_timeout(connect)
        .tcp_keepalive(FINDER_TCP_KEEPALIVE)
        .build()
        .expect("failed to build the finder HTTP client")
}

/// The finder's own HTTP client ([`FINDER_TOTAL_TIMEOUT`], [`FINDER_CONNECT_TIMEOUT`]).
fn finder_http_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| build_finder_http_client(FINDER_TOTAL_TIMEOUT, FINDER_CONNECT_TIMEOUT))
}
