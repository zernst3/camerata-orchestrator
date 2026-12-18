use super::*;

// ════════════════════════════════════════════════════════════════════════════════════
// OPENROUTER COMPLETER
// ════════════════════════════════════════════════════════════════════════════════════
//
// Calls the OpenRouter chat-completions endpoint (`POST /api/v1/chat/completions`) with
// an OpenAI-compatible request/response shape. The key is read from the credential store
// at call time (not captured at construction). Prompt caching is NOT used on this path
// (OpenRouter does not expose Anthropic's caching protocol on top of its pass-through).
//
// Object-safe: satisfies the same `LlmPort` trait as `Llm`, so callers never need to
// know which backend they hold.

/// A `LlmPort` that routes bare-LLM calls through OpenRouter's chat-completions API.
///
/// Constructed via [`build_completer`] when the model registry reports `provider =
/// "openrouter"` for the requested model id. The API key is read from `api_key` (already
/// resolved from the credential store by the factory — no IO at call time).
///
/// Each HTTP call is preceded by `limiter.acquire("openrouter")` so concurrent audit
/// calls to OpenRouter free-tier models self-throttle to the configured RPM cap (default
/// 20 RPM) rather than generating 429s. The limiter is a shared [`Arc`] clone; all
/// `OpenRouterCompleter` instances across the process share one bucket.
pub struct OpenRouterCompleter {
    /// The resolved `OPENROUTER_API_KEY` value. Never empty (factory guarantees it).
    pub(super) api_key: String,
    /// Shared per-provider rate limiter. Awaited before every HTTP call.
    pub(super) limiter: std::sync::Arc<crate::rate_limit::ProviderRateLimiter>,
    /// Stable session id for this completer instance. Sent as `session_id` in the
    /// OpenRouter request body to activate sticky routing + caching from the first
    /// request. Derived from the UoW/run id where available; otherwise a per-instance
    /// random token. Identical across all calls made by this instance so the router
    /// routes them to the same backend slot and the KV cache stays warm.
    pub(super) session_id: String,
    /// THE TRUST GUARANTEE (see `crate::provider_policy`): the OpenRouter provider-safety
    /// policy in effect for every request this completer makes. Captured at construction
    /// time — a completer models one run/session, and the design's session-scoped
    /// safety-toggle semantics mean "the policy at the moment this run started" is the
    /// correct thing to hold, not something re-read per call.
    pub(super) policy: crate::provider_policy::ProviderPolicy,
    /// The shared model registry, used to resolve (and lazily fetch/cache) the live
    /// safe-provider set for whichever model this completer is asked to call. Cheap to
    /// clone (`Arc`-backed internally).
    pub(super) registry: crate::model_registry::ModelRegistry,
}

impl OpenRouterCompleter {
    /// Construct an `OpenRouterCompleter` for the agentic driver path.
    ///
    /// Used by `api_agent_driver::build_agent_driver` to wire the per-call rate limiter
    /// and key without going through `build_completer`. A stable `session_id` is
    /// generated here; callers with an existing run/UoW id can set it via
    /// [`Self::with_session_id`] to keep the cached prefix warm across retries.
    ///
    /// `pub` (not `pub(crate)`) since the extraction into `camerata-llm`: the
    /// `ApiAgentDriver` caller lives in `camerata-server`, one crate up.
    ///
    /// `policy` and `registry` thread the OpenRouter provider-safety enforcement (see
    /// `crate::provider_policy`) into every request this completer makes — callers
    /// resolve `policy` from the app's persisted settings (safe by default) before
    /// calling this, mirroring how `limiter` and `api_key` are already resolved upstream.
    pub fn for_agent(
        api_key: String,
        limiter: std::sync::Arc<crate::rate_limit::ProviderRateLimiter>,
        policy: crate::provider_policy::ProviderPolicy,
        registry: crate::model_registry::ModelRegistry,
    ) -> Self {
        Self {
            api_key,
            limiter,
            session_id: new_session_token(),
            policy,
            registry,
        }
    }

    /// Override the session id. Builder form; call after [`Self::for_agent`] when a
    /// stable per-run id (e.g. a UoW story id) is available. The id must be stable
    /// across the SAME run so OpenRouter keeps routing to the same backend slot; it
    /// MUST change between independent runs to avoid cross-run cache pollution.
    ///
    /// `pub` since the extraction into `camerata-llm`: called by the `ApiAgentDriver`
    /// in `camerata-server`.
    pub fn with_session_id(mut self, id: impl Into<String>) -> Self {
        let s = id.into();
        if !s.trim().is_empty() {
            self.session_id = s;
        }
        self
    }

    /// Expose the resolved API key for callers that need to post directly with tool
    /// schemas (the `ApiAgentDriver`'s agentic HTTP call, in `camerata-server`).
    pub fn api_key_for_agent(&self) -> String {
        self.api_key.clone()
    }

    /// Expose the session id so the `ApiAgentDriver` (in `camerata-server`) can embed it
    /// in direct HTTP calls that bypass the `LlmPort` trait (the tool-schema path).
    pub fn session_id_for_agent(&self) -> String {
        self.session_id.clone()
    }

    /// Expose the provider-safety policy so the `ApiAgentDriver` (in `camerata-server`)
    /// can reuse it when it builds the OpenRouter request body directly (the
    /// tool-schema path, which bypasses `LlmPort::complete`/`call_api_inner` — see
    /// `camerata_server::api_agent_driver::call_openrouter_with_tools`). This is the
    /// SAME policy value `call_api_inner` enforces, so the two OpenRouter request-body
    /// call sites can never disagree.
    pub fn policy_for_agent(&self) -> crate::provider_policy::ProviderPolicy {
        self.policy.clone()
    }

    /// Expose the model registry (for the live safe-provider lookup) to the
    /// `ApiAgentDriver`'s direct-HTTP tool-schema path, for the same reason as
    /// [`Self::policy_for_agent`].
    pub fn registry_for_agent(&self) -> crate::model_registry::ModelRegistry {
        self.registry.clone()
    }

    /// Call OpenRouter's `/api/v1/chat/completions` endpoint and return the completion.
    ///
    /// Awaits the per-provider rate limiter before issuing the HTTP request so concurrent
    /// callers self-throttle to the configured RPM cap (default 20 RPM for "openrouter").
    ///
    /// Caching controls (confirmed facts, verified against OpenRouter docs):
    /// - `session_id` in the request body → sticky routing to the same backend, which
    ///   makes the KV cache warm from the FIRST request (no cold-start per-call).
    /// - `cache_control: {type:"ephemeral"}` on the system message block → per-block
    ///   prompt-cache breakpoint for Anthropic-compatible models routed via OpenRouter.
    /// - `X-OpenRouter-Cache: true` header → response-level caching (full response
    ///   replay on identical requests). `cache_discount` in the response body tracks
    ///   savings (1.0 = fully cached; 0.0 = no discount).
    async fn call_api(&self, req: &LlmRequest, model: &str) -> anyhow::Result<LlmResponse> {
        self.call_api_inner(req, model, false).await
    }

    /// Internal call path, parameterised by `bust_cache`. When `bust_cache = true` the
    /// `X-OpenRouter-Cache-Clear: true` header is added alongside `X-OpenRouter-Cache:
    /// true` to force a fresh model call even when a cached response exists (use on a
    /// looping/stuck retry).
    async fn call_api_inner(
        &self,
        req: &LlmRequest,
        model: &str,
        bust_cache: bool,
    ) -> anyhow::Result<LlmResponse> {
        // Acquire a slot before hitting the wire. Unlimited providers (Anthropic, etc.)
        // return immediately; rate-limited ones park until a refill token is available.
        self.limiter.acquire("openrouter").await;

        // ── THE TRUST CORE: resolve the provider-safety constraint BEFORE building the
        // request body. `ensure_safe_providers_loaded` is a cache-hit no-op after the
        // first call for this model in this process; on a cache miss it fetches
        // OpenRouter's per-model /endpoints + the shared /all-providers data-policy
        // catalog. See `crate::provider_policy::provider_constraint_for_request` for the
        // exact fail-closed contract this enforces (never an unconstrained request while
        // safe_mode is on).
        let safe_providers = self
            .registry
            .ensure_safe_providers_loaded(Some(&self.api_key), model)
            .await;
        let provider_constraint = crate::provider_policy::provider_constraint_for_request(
            &self.policy,
            &safe_providers,
            model,
        )
        .map_err(|reason| {
            anyhow::anyhow!("OpenRouter provider-safety check refused this request: {reason}")
        })?;

        let body = build_openrouter_chat_body(model, req, &self.session_id, provider_constraint);

        let mut builder = shared_http_client()
            .post(crate::api_base::openrouter_url("/api/v1/chat/completions"))
            .header("Authorization", format!("Bearer {}", self.api_key))
            .header("Content-Type", "application/json")
            .header("HTTP-Referer", "https://camerata.ai")
            .header("X-Title", "Camerata")
            // Enable OpenRouter response-level caching. `cache_discount` in the response
            // body reports savings (0.0–1.0). This is in addition to per-block prompt caching.
            .header("X-OpenRouter-Cache", "true");
        if bust_cache {
            // Force a fresh model call — use on stuck-loop or bad-cached-response retries.
            builder = builder.header("X-OpenRouter-Cache-Clear", "true");
        }

        let (status, text) = send_openrouter(builder.json(&body)).await?;
        if !status.is_success() {
            anyhow::bail!("OpenRouter API HTTP {status}: {text}");
        }

        let v: serde_json::Value = serde_json::from_str(&text)
            .map_err(|e| anyhow::anyhow!("parse OpenRouter response JSON: {e}"))?;

        // OpenAI-compatible shape: choices[0].message.content
        let output = v["choices"]
            .as_array()
            .and_then(|choices| choices.first())
            .and_then(|choice| choice["message"]["content"].as_str())
            .unwrap_or_default()
            .to_string();

        // Usage (OpenAI-compatible: prompt_tokens / completion_tokens).
        let input_tokens = v["usage"]["prompt_tokens"].as_u64();
        let output_tokens = v["usage"]["completion_tokens"].as_u64();
        // The response may echo back the model id (useful for wildcard/routing models).
        let model_returned = v["model"].as_str().unwrap_or(model).to_string();
        // `cache_discount` (0.0–1.0): how much of the cost was covered by the OR cache.
        // Log it so we can track savings without requiring a separate metrics system.
        let or_cache_discount = v["cache_discount"].as_f64();
        if let Some(d) = or_cache_discount {
            if d > 0.0 {
                crate::print::errln!(
                    "[camerata-llm] OpenRouter cache_discount={d:.2} for session={} model={model_returned}",
                    self.session_id
                );
            }
        }

        // OpenAI-compatible stop signal: `finish_reason == "length"` is the output cap.
        let truncated = v["choices"]
            .as_array()
            .and_then(|choices| choices.first())
            .is_some_and(|choice| choice["finish_reason"].as_str() == Some("length"));
        Ok(LlmResponse {
            reported_model: None,
            cli_cost_usd: None,
            elapsed_ms: None,
            text: output,
            model: model_returned,
            backend: "openrouter/api".to_string(),
            cost_usd: None, // OpenRouter does not return a dollar figure in the response body.
            input_tokens,
            output_tokens,
            cache_read_input_tokens: 0,
            cache_creation_input_tokens: 0,
            or_cache_discount,
            truncated,
        })
    }
}

/// Stamp a finished backend call with how long it took. Called once where each backend call
/// returns (`Llm::complete`, `Llm::complete_streaming`, `OpenRouterCompleter::complete`), so
/// every response the engine meters carries `elapsed_ms`. A failed call has no response to stamp.
pub(super) fn stamp_elapsed(
    mut result: anyhow::Result<LlmResponse>,
    started: std::time::Instant,
) -> anyhow::Result<LlmResponse> {
    let elapsed = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    match &mut result {
        Ok(resp) => resp.elapsed_ms = Some(elapsed),
        // A failed call still waited: a typed transport failure carries how long.
        Err(e) => {
            if let Some(failure) = e.downcast_mut::<crate::failure::LlmCallFailure>() {
                failure.elapsed_ms = Some(elapsed);
            }
        }
    }
    result
}

#[async_trait::async_trait]
impl LlmPort for OpenRouterCompleter {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let model = if req.model.trim().is_empty() {
            return Err(anyhow::anyhow!(
                "OpenRouterCompleter requires an explicit model id in the request"
            ));
        } else {
            req.model.clone()
        };
        let started = std::time::Instant::now();
        stamp_elapsed(self.call_api(&req, &model).await, started)
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        // OpenRouter streaming is not implemented in this seam — fall back to a single
        // non-streaming call and deliver the full text as one delta. Streaming can be
        // added as a follow-up without changing the trait contract.
        let resp = self.complete(req).await?;
        on_delta(&resp.text);
        Ok(resp)
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// Build the exact JSON body posted to OpenRouter's `/api/v1/chat/completions`, given an
/// already-resolved `provider_constraint` (from
/// `crate::provider_policy::provider_constraint_for_request` — see the module docs for
/// the fail-closed contract that produces it). Pure and synchronous: no I/O, so this is
/// directly unit-testable without a mock HTTP server — see the `build_openrouter_chat_body`
/// tests below for the request-body assertions (safe/pinned/off/fail-closed all the way
/// through to the exact `provider` object, not just the sub-object).
pub(super) fn build_openrouter_chat_body(
    model: &str,
    req: &LlmRequest,
    session_id: &str,
    provider_constraint: Option<serde_json::Value>,
) -> serde_json::Value {
    // The model-input chokepoint: the prompt and the system prompt go out redacted.
    let req = crate::model_input::guarded(req);
    let req = &*req;
    // The system message gets a `cache_control` breakpoint so Anthropic-compatible
    // models behind OpenRouter cache the static prefix once and serve it cheaply on
    // subsequent calls within the same session.
    let mut messages: Vec<serde_json::Value> = Vec::new();
    if let Some(system) = &req.system {
        messages.push(serde_json::json!({
            "role": "system",
            "content": [{
                "type": "text",
                "text": system,
                "cache_control": {"type": "ephemeral", "ttl": "1h"}
            }]
        }));
    }
    messages.push(serde_json::json!({
        "role": "user",
        "content": req.prompt
    }));

    let mut body = serde_json::json!({
        "model": model,
        "max_tokens": req.max_tokens,
        "messages": messages,
        // Sticky routing: tells OpenRouter to route this session to the same backend
        // slot so the KV cache stays warm from request #1. Must be stable within a run
        // and distinct across independent runs.
        "session_id": session_id,
    });
    if let Some(constraint) = provider_constraint {
        body["provider"] = constraint;
    }
    body
}

/// Generate a stable per-instance session token. Combines timestamp nanoseconds +
/// a process-local counter for uniqueness within a process; cheap + collision-free.
pub(super) fn new_session_token() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("cam-{nanos:x}-{n:x}")
}
