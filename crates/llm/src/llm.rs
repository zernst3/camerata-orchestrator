//! The LLM provider seam: every AI step in Camerata (the brownfield audit, story
//! investigation, clarification authoring, routine-prompt authoring, the research
//! chat) calls a model through ONE vendor-agnostic type.
//!
//! **Agent-agnostic by design.** Camerata HAPPENS to ship with Anthropic wired, but the
//! end state is vendor-neutral: a user picks whatever model they want — Anthropic,
//! OpenAI, Google, others. The request/response shapes here ([`LlmRequest`] /
//! [`LlmResponse`]) are deliberately vendor-neutral; a new vendor is a new match arm in
//! [`Llm::complete`] plus its entries in [`crate::model_registry::CLAUDE_REGISTRY_MODELS`]
//! (see [`models`]), NOT a rewrite. Today only Anthropic is implemented; the other vendors
//! are reserved knobs that return a clear
//! "not wired yet" message pointing at the seam.
//!
//! Two axes:
//! - **Vendor** (`CAMERATA_LLM_VENDOR`, default `anthropic`) — which provider.
//! - **Transport** ([`Backend`]: `Cli` | `Api`) — for a vendor that offers both: `Cli` shells
//!   the vendor's CLI (the LOCAL path: a human's own login, no key); `Api` calls the vendor's
//!   HTTP API with a key (the metered, multi-party-safe path). Anthropic offers both; other
//!   vendors are API-only. Per `docs/design/2026-09-22_per-project-backend.md` this axis is
//!   NEVER read from an env var — every project-scoped call resolves it from
//!   `project.backend`, and the project-less chat assistant from `settings.chat_backend`,
//!   both via [`resolve_backend`], then builds the `Llm` explicitly with
//!   [`Llm::for_backend`] (or its ledger-attached sibling), passing the Anthropic key it
//!   resolved with [`crate::credentials::anthropic_api_key`] (credential store first, env
//!   fallback). [`Llm::from_env`] remains only as a keyless Cli-default construction
//!   convenience for hermetic tests and any caller that will never make an `api` call.
//!
//! A model is NEVER read from the environment. Every request names its model (the open
//! project's setting, a CLI flag, or the built-in [`DEFAULT_MODEL`] the caller resolved);
//! a request that names none is refused, not filled in.

use serde::{Deserialize, Serialize};

use crate::session_sink::{new_session_id, now_rfc3339};
pub use crate::session_sink::{ModelSession, SessionSink};

mod batch;
mod cli_run;
mod http;
mod openrouter;
mod pricing;
mod refusal;
pub use batch::*;
pub use cli_run::*;
pub use http::*;
pub use openrouter::*;
pub use pricing::*;
pub use refusal::*;

/// One model the UI offers, tagged with its vendor so the selector can group/extend.
/// `price_in` / `price_out` are USD per MILLION tokens (input / output), used by the UI's
/// pre-audit cost estimate. Approximate list pricing — enough to size a scan, not billing.
pub struct ModelInfo {
    pub vendor: &'static str,
    pub label: &'static str,
    pub id: &'static str,
    pub price_in: f64,
    pub price_out: f64,
}

/// The models the UI offers. Anthropic today; add a vendor's models here when its arm
/// is wired in [`Llm::complete`].
///
/// PRICING SOURCE OF TRUTH: derived from [`crate::model_registry::CLAUDE_REGISTRY_MODELS`]
/// (the same table `GET /api/models/registry` serves) rather than a second hardcoded price
/// list. A prior version of this function duplicated the prices as literals here, and they
/// drifted stale (Opus was listed at $15/$75 — a ~3x overcharge — while the registry had
/// already moved to the correct $5/$25); every dollar figure this file computes
/// (`compute_cost_usd`, and via it the "Actual cost" readout + the cumulative usage ledger)
/// was inflated as a result. Sourcing from the registry means a future price update only
/// has to happen in one place.
pub fn models() -> Vec<ModelInfo> {
    crate::model_registry::CLAUDE_REGISTRY_MODELS
        .iter()
        .map(|m| ModelInfo {
            vendor: "anthropic",
            label: m.display,
            id: m.id,
            price_in: m.price_in,
            price_out: m.price_out,
        })
        .collect()
}

/// The model vendors Camerata knows about. Only `Anthropic` is wired today; the rest are
/// reserved so the env knob + extension point are explicit (selecting them returns a
/// clear "not wired yet" message rather than silently falling back).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vendor {
    Anthropic,
    OpenAi,
    Google,
}

impl Vendor {
    /// Parse the `CAMERATA_LLM_VENDOR` value; unknown / empty -> Anthropic (the default).
    pub fn parse(s: Option<&str>) -> Self {
        match s.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
            Some("openai") => Vendor::OpenAi,
            Some("google" | "gemini") => Vendor::Google,
            _ => Vendor::Anthropic,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Vendor::Anthropic => "anthropic",
            Vendor::OpenAi => "openai",
            Vendor::Google => "google",
        }
    }
}

/// The default model when none is configured / requested. Capable by default; a project
/// or a call names another one explicitly (never the environment).
///
/// The const was RELOCATED to `camerata_api_types::project` (Phase A of the DTO
/// extraction; `camerata_app_core::project` re-exports it from there). Re-exported here
/// FROM API-TYPES DIRECTLY — not via app-core — so this crate stays below
/// `camerata-app-core` in the dependency graph (no cycle risk) while this module's own
/// uses and every `crate::llm::DEFAULT_MODEL` call site keep resolving unchanged.
pub use camerata_api_types::project::DEFAULT_MODEL;

/// The per-project / chat backend selection (`Cli` | `Api`). Relocated to
/// `camerata_api_types::project` (same relocation reasoning as [`DEFAULT_MODEL`] above) so
/// `camerata_app_core::project::Project.backend` and `camerata_server::settings::Settings.
/// chat_backend` share the exact same type as [`resolve_backend`] below. Re-exported here so
/// `crate::llm::ProjectBackend` keeps resolving for every existing/new call site.
pub use camerata_api_types::project::ProjectBackend;

/// The minimal completion seam the audit depends on.
///
/// The audit pipeline (`ai_audit` in `camerata-server`) used to take a concrete `&Llm`
/// everywhere.
/// That made the AI-failure path (every pass errored) impossible to exercise in a unit
/// test without a live model, so the load-bearing "surface that the AI review was skipped,
/// never a silent clean" behavior was untested. This trait is the seam: the audit holds a
/// `&dyn LlmPort` and a test can substitute a stub that always errors.
///
/// OBJECT-SAFE by construction (so the audit can pass `&dyn LlmPort` down through ~10
/// functions without monomorphizing each one): the streaming method takes the delta
/// callback as `&mut (dyn FnMut(&str) + Send)` rather than a generic `F: FnMut`, which is
/// what keeps the trait dyn-compatible. The two completion methods mirror [`Llm::complete`]
/// and [`Llm::complete_streaming`] exactly so the production type is a transparent
/// implementor (see `impl LlmPort for Llm`).
///
/// `as_any` is the escape hatch for the ONE place that needs concrete `Llm` capability:
/// the Message-Batches path ([`Llm::submit_batch`] et al.) is API-key-gated and is not part
/// of this minimal seam, so `audit_repo`'s batch branch downcasts back to `&Llm`. In
/// production the value is always a real `Llm`, so the downcast always succeeds and the
/// behavior is unchanged; a non-`Llm` stub (tests) drives only the non-batch paths.
// Written in the form `#[async_trait]` expands to, so implementations keep using the
// macro unchanged. Declaring it with the macro adds a bare `#[must_use]` to each method,
// which clippy (Rust 1.99+) reports as `double_must_use`: the boxed future is already
// `#[must_use]`.
pub trait LlmPort: Send + Sync {
    /// Run a completion. Mirrors [`Llm::complete`].
    fn complete<'life0, 'async_trait>(
        &'life0 self,
        req: LlmRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>,
    >
    where
        'life0: 'async_trait,
        Self: 'async_trait;

    /// Run a completion, streaming text deltas to `on_delta`. Mirrors
    /// [`Llm::complete_streaming`]; the callback is a `&mut dyn` so the trait stays
    /// object-safe.
    fn complete_streaming<'life0, 'life1, 'async_trait>(
        &'life0 self,
        req: LlmRequest,
        on_delta: &'life1 mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = anyhow::Result<LlmResponse>> + Send + 'async_trait>,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait;

    /// The caller turned down some or all of the reply to the request named by `request_key`
    /// (the digest the run store names a request by), for `reason`. `whole` is true when every
    /// entry of the reply was turned down. A completer that keeps its replies (the run store's
    /// journal) records the reason on that reply and, when `whole`, sets it aside so a resume
    /// asks again; a reply with an accepted entry in it stays good, so a resume replays what was
    /// accepted instead of paying for it twice. Every other completer ignores it.
    fn note_rejected_reply(&self, _request_key: &str, _reason: &str, _whole: bool) {}

    /// True when this completer will answer `req` from what a saved run already holds, so
    /// sending it costs nothing new and a spend limit has nothing to refuse. The run store's
    /// journal answers it from its stored replies; every other completer sends for real.
    fn replays(&self, _req: &LlmRequest) -> bool {
        false
    }

    /// Downcast hook for the concrete-only batch path. See the trait doc.
    fn as_any(&self) -> &dyn std::any::Any;
}

#[async_trait::async_trait]
impl LlmPort for Llm {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        // Delegate to the inherent method — same behavior, no wrapping.
        Llm::complete(self, req).await
    }

    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        // The inherent `complete_streaming` already takes `&mut (dyn FnMut(&str) + Send)`,
        // so this is a straight pass-through.
        Llm::complete_streaming(self, req, on_delta).await
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// An [`LlmPort`] that refuses every call with a fixed message. Used where a model seam must be
/// handed out but the backend setting forbids running it (the project is set to the API backend
/// and no key is configured): the step then fails LOUDLY with the reason, instead of silently
/// downgrading to the Claude Code subscription.
#[derive(Debug, Clone)]
pub struct RefusedLlm {
    message: String,
}

impl RefusedLlm {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

#[async_trait::async_trait]
impl LlmPort for RefusedLlm {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        Err(anyhow::anyhow!(self.message.clone()))
    }

    async fn complete_streaming(
        &self,
        _req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        Err(anyhow::anyhow!(self.message.clone()))
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// One completion request.
#[derive(Debug, Clone)]
pub struct LlmRequest {
    /// Model id (e.g. `claude-opus-5`). Empty -> the provider's default.
    pub model: String,
    /// Optional system prompt.
    pub system: Option<String>,
    /// The user prompt.
    pub prompt: String,
    /// Token ceiling for the response (API path; the CLI manages its own).
    pub max_tokens: u32,
    /// Prompt-caching breakpoints for the API path: ascending byte (UTF-8) offsets into
    /// `prompt`, each marking the END of one cacheable segment. The Anthropic API allows up
    /// to 4 `cache_control` breakpoints per request; this holds however many the caller
    /// wants (Camerata's audit pass uses up to 2 — see `ai_audit.rs`'s prompt builder).
    ///
    /// When non-empty, `complete_api` / `build_batch_item` / `count_tokens_body` split the
    /// user message into `breakpoints.len() + 1` content blocks — one per segment between
    /// consecutive offsets (and start/end) — and attach `cache_control: {type: ephemeral}`
    /// to every block EXCEPT the last (the varying suffix that must never be cached). E.g.
    /// two breakpoints `[a, b]` (`a < b < prompt.len()`) produce:
    ///   `[{text: prompt[..a], cache_control}, {text: prompt[a..b], cache_control}, {text: prompt[b..]}]`
    /// This lets an EARLIER, more-stable segment (e.g. a repo map shared across every chunk
    /// in a scan) cache-hit independently of a LATER, less-stable one (e.g. a chunk's code
    /// digest, stable only across that chunk's rule-batches) — ordering the prompt
    /// stable-content-first is what makes the earlier breakpoint reusable at all.
    ///
    /// Ignored by the CLI path (the CLI handles its own context management) and by
    /// non-Anthropic vendors (no-op until their caching protocol is wired).
    /// Min cacheable prefix: 1024 tokens (Sonnet/Opus) / 2048 tokens (Haiku). Our digests
    /// far exceed this, so a valid breakpoint always meets the floor.
    pub cache_breakpoints: Vec<usize>,
    /// Optional local repo clone the model may READ on demand (THE INVARIANT: every
    /// in-project agent gets on-demand full-repo read, not just a digest). On the CLI
    /// backend this swaps the hardened `--tools ""` lockdown for the READ-ONLY built-ins
    /// (Read/Grep/Glob/LS) and runs WITH this dir as cwd + `--add-dir`, so the model can
    /// scan any file. It stays NON-AGENTIC: slash-commands are still off and NO write/exec
    /// tool is offered, so this grants read only — it cannot mutate the repo. Ignored by the
    /// API backend (no filesystem) and by any call that leaves it `None` (e.g. the audit /
    /// decompose / escalation calls keep their full `--tools ""` lockdown unchanged).
    pub repo_read_dir: Option<std::path::PathBuf>,
    /// ADDITIONAL local repo clones the model may READ — the OTHER repos in the active
    /// project (a project has MULTIPLE repos). On the CLI backend each is emitted as its own
    /// read-only `--add-dir` on top of `repo_read_dir` (the cwd), so a project-level model
    /// (story-author / decompose / intake) can scan ACROSS all the project's repos, not just
    /// the primary. READ-ONLY and non-agentic — same posture as `repo_read_dir`. Empty by
    /// default; ignored on the API backend.
    pub repo_read_extra_dirs: Vec<std::path::PathBuf>,
    /// The Messages API `output_config.effort` (`low` | `medium` | `high` | ...). `None` = the
    /// field is not sent and the model uses its own default. Sent on the real-time API path
    /// only; the CLI backend and non-Anthropic vendors ignore it.
    pub effort: Option<String>,
    /// H5: the sampling temperature to ask for, or `None` for the provider's default. Sent ONLY
    /// to a model whose catalog shape accepts sampling parameters
    /// ([`crate::model_registry::accepts_sampling_params`]); the strict models never receive
    /// it (so it never trips `conform_messages_body`'s strip warning) and the one legacy model in
    /// the catalog, Haiku 4.5, does. Ignored by the CLI
    /// backend (`claude -p` has no temperature flag) and by OpenRouter.
    pub temperature: Option<f32>,
    /// A JSON Schema the reply must satisfy, sent as `output_config.format`
    /// (`{type: "json_schema", schema}`) on the Messages API to a model that accepts it
    /// ([`crate::model_registry::accepts_structured_output`]). The API then constrains decoding
    /// to the schema, so the reply's shape and field types cannot be wrong; the schema's
    /// limits (every object closed with `additionalProperties: false`, no length or range
    /// constraints, `minItems` of 0 or 1 only) are the API's. `None` = no schema: the reply is
    /// free text and the caller parses it tolerantly. The CLI backend, OpenRouter and a model
    /// without structured output ignore it, so a caller that sets one keeps its tolerant
    /// parser as the fallback. Part of the request's identity (the run store's request key),
    /// and the API caches a prompt per schema, so a stage that wants a cached prefix reused
    /// across requests keeps one schema for all of them.
    pub response_schema: Option<serde_json::Value>,
    /// A clean review room the CLI backend may also WRITE into, and only there (see
    /// [`RoomOutput`] and [`LlmRequest::with_room_output`]). `None` = today's read-only grant,
    /// byte for byte. Ignored by the API backend and by a request with no repo-read folder.
    pub room_output: Option<RoomOutput>,
    /// The prompt-cache time-to-live this request's cache marks ask for on the real-time API
    /// path. `None` = the transport's own choice ([`CacheTtl::from_env`]), byte for byte what it
    /// always was. A caller that must match the TTL of a Message Batch item (the batch runner's
    /// warm call) sets it with [`LlmRequest::with_cache_ttl`]. Not part of the request's
    /// identity: the run store's request key does not read it. Ignored by the CLI backend, by
    /// non-Anthropic vendors and by a request with no cache mark.
    pub cache_ttl: Option<CacheTtl>,
    /// What this request asks of the prompt cache as a whole (see [`PromptCache`]). Not part of
    /// the request's identity, like [`Self::cache_ttl`].
    pub prompt_cache: PromptCache,
}

/// What one request asks of the prompt cache. A caller that knows whether the same text will be
/// sent again decides; everyone else leaves it to the transport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PromptCache {
    /// As the transport always did it: on the API only the caller's
    /// [`LlmRequest::cache_breakpoints`] are marked; the command line marks what it marks.
    #[default]
    Transport,
    /// Nothing reads this text again, so nothing is written: no mark on the API, and caching
    /// turned off for the command line's call.
    Off,
    /// Keep the system prompt for this long, as a marked block of its own, and with it every
    /// segment [`LlmRequest::cache_breakpoints`] names. The command line marks its own blocks:
    /// the system prompt is one of them, and so is the prompt that changes each time, which it
    /// writes to the cache whether or not anything reads it.
    Keep(CacheTtl),
}

/// The one write a clean-room call may make: files under `<room_dir>/_camerata/out/`, nowhere
/// else. Used by the agent finder's command line transport.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RoomOutput {
    /// The room folder (absolute and resolved: a symlink in it would not match the rule).
    pub room_dir: std::path::PathBuf,
    /// The `claude` program to run instead of the one found on `PATH` (the desktop app ships a
    /// newer one than a terminal install). `None` = `claude` from `PATH`.
    pub program: Option<std::path::PathBuf>,
    /// The most turns the run may take (`--max-turns`). `None` = no turn limit is passed.
    pub max_turns: Option<usize>,
}

impl LlmRequest {
    /// A plain request with default token ceiling.
    pub fn new(prompt: impl Into<String>) -> Self {
        Self {
            model: String::new(),
            system: None,
            prompt: prompt.into(),
            max_tokens: 4096,
            cache_breakpoints: Vec::new(),
            repo_read_dir: None,
            repo_read_extra_dirs: Vec::new(),
            effort: None,
            temperature: None,
            response_schema: None,
            room_output: None,
            cache_ttl: None,
            prompt_cache: PromptCache::Transport,
        }
    }

    /// Say what this request asks of the prompt cache.
    #[must_use]
    pub fn with_prompt_cache(mut self, cache: PromptCache) -> Self {
        self.prompt_cache = cache;
        self
    }

    /// Ask for `ttl` on this request's cache marks instead of the transport's own choice.
    #[must_use]
    pub fn with_cache_ttl(mut self, ttl: CacheTtl) -> Self {
        self.cache_ttl = Some(ttl);
        self
    }

    /// Let the CLI-backend model write into `room_dir/_camerata/out/` and nowhere else, run
    /// `program` (when given) in place of `claude` from `PATH`, and run as a clean room: no
    /// instruction file is read, and no shell, web, task or agent tool is available. Needs
    /// repo read on `room_dir` ([`Self::with_repo_read`]); without it the option does nothing.
    /// The API backend ignores it.
    pub fn with_room_output(
        mut self,
        room_dir: impl Into<std::path::PathBuf>,
        program: Option<std::path::PathBuf>,
    ) -> Self {
        self.room_output = Some(RoomOutput {
            room_dir: room_dir.into(),
            program,
            max_turns: None,
        });
        self
    }

    /// Bound a clean-room call to `turns` turns (`--max-turns`). Does nothing on a request with
    /// no [`Self::with_room_output`].
    pub fn with_room_max_turns(mut self, turns: usize) -> Self {
        if let Some(room) = self.room_output.as_mut() {
            room.max_turns = Some(turns);
        }
        self
    }

    /// Ask for a reply that satisfies `schema` (see [`LlmRequest::response_schema`]).
    pub fn with_response_schema(mut self, schema: serde_json::Value) -> Self {
        self.response_schema = Some(schema);
        self
    }

    /// Whether this request goes to `model` with its schema on the wire: it has one and the
    /// model accepts structured output. False means the reply is free text parsed tolerantly.
    /// (The backend can still ignore it: see [`structured_output_used`].)
    pub fn sends_schema_to(&self, model: &str) -> bool {
        self.response_schema.is_some() && crate::model_registry::accepts_structured_output(model)
    }

    /// Ask for `output_config.effort = effort` (API path only; see [`LlmRequest::effort`]).
    pub fn with_effort(mut self, effort: impl Into<String>) -> Self {
        self.effort = Some(effort.into());
        self
    }

    /// Ask for sampling temperature `t` where the model accepts it (see [`Self::temperature`]).
    pub fn with_temperature(mut self, t: f32) -> Self {
        self.temperature = Some(t);
        self
    }

    /// The temperature to put on the wire for `model`: [`Self::temperature`] when the model
    /// accepts sampling parameters, else `None`.
    fn temperature_for(&self, model: &str) -> Option<f32> {
        self.temperature
            .filter(|_| crate::model_registry::accepts_sampling_params(model))
    }

    /// Grant the CLI-backend model ON-DEMAND READ access to a local repo clone: it runs with
    /// `dir` as cwd + `--add-dir` and the read-only built-ins (Read/Grep/Glob/LS) enabled, so
    /// it can scan any file rather than relying only on the inlined digest. READ-ONLY and
    /// non-agentic — no write/exec tool is offered, slash-commands stay off. No-op on the API
    /// backend (no filesystem). An empty path is treated as `None`.
    pub fn with_repo_read(mut self, dir: impl Into<std::path::PathBuf>) -> Self {
        let d = dir.into();
        self.repo_read_dir = if d.as_os_str().is_empty() {
            None
        } else {
            Some(d)
        };
        self
    }

    /// Grant the CLI-backend model ON-DEMAND READ across ALL the active project's repo clones
    /// (a project has MULTIPLE repos). The FIRST dir becomes the cwd + primary `--add-dir`
    /// (same as [`Self::with_repo_read`]); every other dir is added as its own read-only
    /// `--add-dir`. Use this for project-level models (story-author / decompose / intake) so
    /// they can scan across every repo. READ-ONLY and non-agentic. Empty input is a no-op
    /// (leaves the full `--tools ""` lockdown). No-op on the API backend (no filesystem).
    pub fn with_repo_read_dirs(
        mut self,
        dirs: impl IntoIterator<Item = std::path::PathBuf>,
    ) -> Self {
        let mut iter = dirs.into_iter().filter(|d| !d.as_os_str().is_empty());
        match iter.next() {
            Some(primary) => {
                self.repo_read_dir = Some(primary);
                self.repo_read_extra_dirs = iter.collect();
            }
            None => {
                self.repo_read_dir = None;
                self.repo_read_extra_dirs = Vec::new();
            }
        }
        self
    }

    pub fn with_system(mut self, system: impl Into<String>) -> Self {
        self.system = Some(system.into());
        self
    }

    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        self.model = model.into();
        self
    }

    pub fn with_max_tokens(mut self, n: u32) -> Self {
        self.max_tokens = n;
        self
    }

    /// Mark the first `prefix_len` bytes of the prompt as a SINGLE cacheable prefix (API
    /// path only) — a thin convenience wrapper over [`Self::with_cache_breakpoints`] for the
    /// common one-breakpoint case. The prefix is clamped to the prompt length automatically
    /// so the caller can pass an oversized value safely. `prefix_len = 0` is a no-op (leaves
    /// caching disabled).
    pub fn with_cache_prefix_len(self, prefix_len: usize) -> Self {
        self.with_cache_breakpoints(vec![prefix_len])
    }

    /// Mark `breakpoints` (byte offsets into `prompt`, need not be pre-sorted or
    /// deduplicated) as cache-control boundaries for the API path. Each offset is snapped
    /// down to the nearest UTF-8 character boundary and any offset that is `0` or
    /// `>= prompt.len()` is dropped (it would produce an empty content block, which the
    /// Anthropic API rejects). The surviving offsets are sorted ascending and deduplicated.
    /// Passing an empty slice (or one that fully degenerates after filtering) leaves caching
    /// disabled. See the field doc on [`LlmRequest::cache_breakpoints`] for the resulting
    /// content-block shape.
    pub fn with_cache_breakpoints(mut self, breakpoints: impl IntoIterator<Item = usize>) -> Self {
        let len = self.prompt.len();
        // Filter out-of-range offsets FIRST, before snapping: an offset >= len must be
        // dropped outright (it would produce an empty trailing block), not reinterpreted as
        // some other in-range position by the char-boundary snap below.
        let mut offsets: Vec<usize> = breakpoints
            .into_iter()
            .filter(|&b| b < len)
            .map(|b| {
                self.prompt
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
        self.cache_breakpoints = offsets;
        self
    }
}

/// A completion result.
///
/// Relocated to `camerata_api_types::llm` (Phase A of the DTO extraction) — a pure
/// serde-only wire body with no dependency on this module's transport code. Re-exported
/// so every existing `crate::llm::LlmResponse` call site keeps resolving unchanged.
pub use camerata_api_types::llm::LlmResponse;

/// Which backend a concrete [`Llm`] instance is wired to. Distinct from [`ProjectBackend`]:
/// this is the LOW-LEVEL transport a built `Llm` actually uses; `ProjectBackend` is the
/// SETTING (per-project or the global chat setting) that [`resolve_backend`] turns into one
/// of these (or a [`BackendResolution::Blocked`] refusal, when it can't).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Cli,
    Api,
}

/// The compliance-safety backend decision (`docs/design/2026-09-22_per-project-backend.md`).
///
/// The CLI-vs-API choice is an auth/billing/compliance axis, not a model-quality axis: the
/// CLI transport shells the operator's PERSONAL Claude Code subscription (personal account,
/// consumer terms), while the API transport is commercial/metered/single-party. There is no
/// silent fallback in either direction: an `Api` setting with no key never quietly downgrades
/// to the CLI (that would be a silent compliance downgrade for a client project) — it hard
/// blocks instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendResolution {
    /// `Api` selected, key present. The client-safe, metered chain.
    Api,
    /// `Cli` selected. The zero-setup subscription path — no key needed.
    Cli,
    /// `Api` selected, but no Anthropic key is configured. Hard stop — the caller must not
    /// start any model call. The deterministic floor (and any other non-AI work) may still
    /// run; only the AI step is skipped.
    Blocked { message: String },
}

/// Resolve the compliance-safety backend decision from a single [`ProjectBackend`] setting
/// (a project's `backend`, or the global chat assistant's `chat_backend` — both use this
/// exact same function) plus whether an Anthropic API key is present. The WHOLE resolution,
/// per `docs/design/2026-09-22_per-project-backend.md`:
///
/// | `backend` | key? | resolution |
/// |---|---|---|
/// | `Api` | yes | `Api` |
/// | `Api` | no  | `Blocked` |
/// | `Cli` | any | `Cli` |
///
/// No env reads, no cross-setting override, no CLI fallback: `backend` is the caller's
/// entire input, already resolved from `project.backend` or `settings.chat_backend`.
pub fn resolve_backend(backend: ProjectBackend, has_api_key: bool) -> BackendResolution {
    match backend {
        ProjectBackend::Cli => BackendResolution::Cli,
        ProjectBackend::Api if has_api_key => BackendResolution::Api,
        ProjectBackend::Api => BackendResolution::Blocked {
            message: "This project is set to the Anthropic API backend, but no API key is \
                      configured. Add an Anthropic API key (or switch the backend to Cli) to run."
                .to_string(),
        },
    }
}

/// The configured provider: a vendor + transport + model.
///
/// Optionally carries a process-global [`crate::usage_ledger::UsageLedger`] (set via
/// [`Llm::with_ledger`] / [`Llm::from_env_with_ledger`]). When present, EVERY completion
/// that flows through [`Llm::complete`] / [`Llm::complete_streaming`] folds its usage into
/// the ledger and clears/sets the rate-limit flag. This is the single chokepoint that lets
/// the cumulative cockpit usage meter see ALL model calls regardless of which feature made
/// them — observability only, no behavior change.
#[derive(Clone)]
pub struct Llm {
    vendor: Vendor,
    backend: Backend,
    api_key: Option<String>,
    /// Process-global cumulative usage meter, threaded so the chokepoint records every call.
    /// `None` in tests / standalone construction (recording is then simply skipped).
    ledger: Option<std::sync::Arc<crate::usage_ledger::UsageLedger>>,
    /// Collector for the Claude Code session every CLI spawn creates (see
    /// [`crate::session_sink`]). `None` = nobody is recording; the spawn is still tagged.
    sessions: Option<SessionSink>,
    /// Waits between retry attempts. `None` = real sleeping; tests inject a recording sleeper so
    /// the backoff schedule is asserted without waiting.
    sleeper: Option<std::sync::Arc<dyn crate::retry::Sleeper>>,
    /// The Messages endpoint to post to; `None` = the production endpoint. A test points it at
    /// a local mock server so the whole streamed path runs without a network.
    messages_url: Option<String>,
    /// Told while a turn streams, each time a content event arrives (#984); `None` = nobody
    /// watches. See [`crate::turn_progress`].
    turn_progress: Option<crate::turn_progress::TurnProgress>,
}

impl std::fmt::Debug for Llm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Llm")
            .field("vendor", &self.vendor)
            .field("backend", &self.backend)
            .field("api_key", &self.api_key.as_ref().map(|_| "<set>"))
            .field("ledger", &self.ledger.as_ref().map(|_| "<set>"))
            .finish()
    }
}

impl Llm {
    /// Build with an EXPLICIT [`Backend`] and an EXPLICIT Anthropic key. No env read for
    /// backend selection and NONE for the key: the caller resolves the key with
    /// [`crate::credentials::anthropic_api_key`] (credential store first, `ANTHROPIC_API_KEY`
    /// env only as the fallback) at the moment it builds the client, so a key saved or replaced
    /// in the app takes effect on the next call with no restart. Only the vendor
    /// (`CAMERATA_LLM_VENDOR`, default anthropic) still comes from env. The model never does:
    /// every request names its own (see [`Llm::complete`]).
    ///
    /// This is the constructor every project-scoped or chat-scoped call site uses
    /// (`docs/design/2026-09-22_per-project-backend.md`): the caller resolves `Cli`/`Api`
    /// itself — from `project.backend` or `settings.chat_backend` via [`resolve_backend`] —
    /// and passes the resolved [`Backend`] in here. No usage ledger attached (see
    /// [`Llm::for_backend_and_ledger`] for the cockpit's recording path).
    pub fn for_backend(backend: Backend, api_key: Option<String>) -> Self {
        let vendor = Vendor::parse(std::env::var("CAMERATA_LLM_VENDOR").ok().as_deref());
        let api_key = api_key.filter(|k| !k.trim().is_empty());
        Self {
            vendor,
            backend,
            api_key,
            ledger: None,
            sessions: None,
            sleeper: None,
            messages_url: None,
            turn_progress: None,
        }
    }

    /// Same as [`Llm::for_backend`] but with the process-global usage ledger
    /// attached, so every call this instance makes is recorded into the cumulative cockpit
    /// meter. This is the constructor every HTTP handler / feature uses, so ALL LLM call
    /// paths feed one ledger.
    pub fn for_backend_and_ledger(
        backend: Backend,
        api_key: Option<String>,
        ledger: std::sync::Arc<crate::usage_ledger::UsageLedger>,
    ) -> Self {
        Self::for_backend(backend, api_key).with_ledger(ledger)
    }

    /// Construction-only convenience for callers that have no credential store and never make
    /// an `api` call (hermetic tests, the `backend_label` probe, and the CLI-transport floor
    /// seam): builds with [`Backend::Cli`] and NO API key, reading no key and no backend-
    /// selecting env var. The `claude` CLI transport never uses an API key. Anything that may
    /// run on the `api` backend MUST use [`Llm::for_backend`] with a resolved key instead.
    pub fn from_env() -> Self {
        Self::for_backend(Backend::Cli, None)
    }

    /// Same as [`Llm::from_env`] but with the process-global usage ledger attached.
    pub fn from_env_with_ledger(ledger: std::sync::Arc<crate::usage_ledger::UsageLedger>) -> Self {
        Self::from_env().with_ledger(ledger)
    }

    /// Replace the sleeper retries wait with. Production sleeps for real; a test injects a
    /// recorder and never waits.
    pub fn with_sleeper(mut self, sleeper: std::sync::Arc<dyn crate::retry::Sleeper>) -> Self {
        self.sleeper = Some(sleeper);
        self
    }

    /// Post Messages calls to `url` instead of the production endpoint. For tests that run the
    /// streamed API leg against a local mock server; production never sets it.
    pub fn with_messages_url(mut self, url: impl Into<String>) -> Self {
        self.messages_url = Some(url.into());
        self
    }

    fn messages_url(&self) -> String {
        self.messages_url.clone().unwrap_or_else(messages_url)
    }

    fn sleeper(&self) -> &dyn crate::retry::Sleeper {
        match &self.sleeper {
            Some(s) => s.as_ref(),
            None => &crate::retry::ProcessSleeper,
        }
    }

    /// Attach (or replace) the process-global usage ledger on an existing instance.
    pub fn with_ledger(mut self, ledger: std::sync::Arc<crate::usage_ledger::UsageLedger>) -> Self {
        self.ledger = Some(ledger);
        self
    }

    /// Attach (or replace) the collector that records every Claude Code session this instance
    /// (and every clone of it) spawns. Used by the brownfield audit so source deletion can later
    /// remove exactly the session files that hold the client's prompts.
    pub fn with_session_sink(mut self, sink: SessionSink) -> Self {
        self.sessions = Some(sink);
        self
    }

    /// Tell `progress` while each call of this instance (and every clone of it) streams, every
    /// time a content event of the turn arrives, on both legs (#984). Keepalives never count.
    #[must_use]
    pub fn with_turn_progress(mut self, progress: crate::turn_progress::TurnProgress) -> Self {
        self.turn_progress = Some(progress);
        self
    }

    /// The watcher [`Self::with_turn_progress`] attached, if any.
    pub fn turn_progress(&self) -> Option<&crate::turn_progress::TurnProgress> {
        self.turn_progress.as_ref()
    }

    /// Fold one completed response into the ledger (the model id the response carries; every
    /// response names the model the request named when the provider did not echo one). No-op
    /// when no ledger is attached.
    fn ledger_record(&self, resp: &LlmResponse) {
        if let Some(l) = &self.ledger {
            l.record(resp.model.as_str(), resp);
        }
    }

    /// Note a failed call against the ledger's rate-limit detector. No-op without a ledger.
    fn ledger_note_failure(&self, detail: &str) {
        if let Some(l) = &self.ledger {
            l.note_failure(detail);
        }
    }

    /// Whether calls run through the vendor's command line program (and not over HTTP).
    pub fn runs_on_cli(&self) -> bool {
        self.backend == Backend::Cli
    }

    /// A short label for the active provider, e.g. `anthropic/cli` — shown honestly in
    /// the UI so the user knows which vendor + transport is serving.
    pub fn backend_label(&self) -> String {
        let t = match self.backend {
            Backend::Cli => "cli",
            Backend::Api => "api",
        };
        format!("{}/{t}", self.vendor.label())
    }

    /// The model a request runs on: the one it names. A request that names none is REFUSED,
    /// never filled in from the environment or a process default: the pre-flight prices, the
    /// ledger records and the spend limit checks the model the request names, so a model chosen
    /// here would be one none of them saw (a paid run stopped on 2026-10-29 because a stage sent
    /// no model and the transport filled in an unpriced id from a local `.env`). The call site
    /// that sent no model is the bug; the error says so.
    fn model_for(&self, req: &LlmRequest) -> anyhow::Result<String> {
        let model = req.model.trim();
        if model.is_empty() {
            anyhow::bail!(
                "this request names no model: every model call must carry the model the \
                 project's settings or the command's flags chose (a bug in the caller; no \
                 model is filled in from the environment)"
            );
        }
        Ok(req.model.clone())
    }

    /// Run a completion, STREAMING text deltas to `on_delta` as they arrive (so the UI can
    /// show the model producing output instead of a blank panel). Falls back to a single
    /// `on_delta(full_text)` for the API path / non-Anthropic vendors.
    pub async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn FnMut(&str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        let model = self.model_for(&req)?;
        let started = std::time::Instant::now();
        // CHOKEPOINT: every streaming call records into the cumulative ledger (success folds
        // usage + clears the rate-limit flag; failure runs the rate-limit detector). The `_`
        // arm delegates to `complete`, which records there — so guard against double-counting
        // by only recording the directly-served arms here.
        let result = match (self.vendor, self.backend) {
            (Vendor::Anthropic, Backend::Cli) => {
                let r = stamp_elapsed(
                    self.complete_cli_streaming(&req, &model, on_delta).await,
                    started,
                );
                if let Ok(resp) = &r {
                    self.ledger_record(resp);
                }
                r
            }
            (Vendor::Anthropic, Backend::Api) => {
                // Streamed end to end: each text delta reaches `on_delta` as it arrives, so the
                // listener is never handed the whole reply at once at the end.
                let r = stamp_elapsed(
                    self.complete_api_streaming(&self.messages_url(), &req, &model, on_delta)
                        .await,
                    started,
                );
                if let Ok(resp) = &r {
                    self.ledger_record(resp);
                }
                r
            }
            _ => {
                // Delegates to `complete`, which already records — do NOT record again here.
                let r = self.complete(req).await?;
                on_delta(&r.text);
                return Ok(r);
            }
        };
        if let Err(e) = &result {
            self.ledger_note_failure(&e.to_string());
        }
        result
    }

    /// Run a completion through the selected vendor + transport. Adding a vendor is a new
    /// match arm here plus its [`crate::model_registry::CLAUDE_REGISTRY_MODELS`] entries; the
    /// request/response shapes don't change.
    pub async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        let model = self.model_for(&req)?;
        let started = std::time::Instant::now();
        // CHOKEPOINT: fold every completion into the cumulative ledger. Success records usage
        // + clears the rate-limit flag; failure runs the provider-agnostic rate-limit detector.
        let result = match self.vendor {
            Vendor::Anthropic => match self.backend {
                // ONE CLI implementation. This arm used to call a separate
                // non-streaming `complete_cli` that waited on `.output()` under a single
                // FLAT `cli_overall_timeout()` window — so W6's heartbeat fix (which
                // replaced exactly that flat deadline) covered only the streaming callers,
                // and `complete` callers kept being killed mid-work and mislabeled
                // "(no output)". That silently darkened an entire 120-rule semantic audit
                // tier on a real scan whose CLI was healthy the whole time. There is no way
                // to heartbeat a `.output()` call — it blocks until process exit, so there
                // is no incremental signal to observe — so the non-streaming path is gone
                // and non-streaming callers come through the streaming reader with a
                // DISCARDING delta callback. Same request, same response shape, same
                // in-band failure policy (`cli_result_text`); one timeout implementation.
                Backend::Cli => {
                    self.complete_cli_streaming(&req, &model, &mut |_| {}).await
                }
                Backend::Api => self.complete_api(&req, &model).await,
            },
            Vendor::OpenAi | Vendor::Google => anyhow::bail!(
                "model vendor `{}` is not wired yet — the provider seam is ready (add an \
                 arm in llm.rs::complete + its model_registry entries). Set CAMERATA_LLM_VENDOR=anthropic \
                 to use the wired vendor.",
                self.vendor.label()
            ),
        };
        let result = stamp_elapsed(result, started);
        match &result {
            Ok(resp) => self.ledger_record(resp),
            Err(e) => self.ledger_note_failure(&e.to_string()),
        }
        result
    }
}

// ════════════════════════════════════════════════════════════════════════════════════
// PROVIDER-SELECTING FACTORY
// ════════════════════════════════════════════════════════════════════════════════════
//
// Given a model id, the registry's provider tag for it, and the credential store,
// return the right `Arc<dyn LlmPort>`. Callers that currently do `state.llm()` for a
// user-chosen model should use `build_completer` instead so OpenRouter-provider models
// are dispatched to `OpenRouterCompleter` rather than hitting the Anthropic "not wired
// yet" arm.

/// Build the right `Arc<dyn LlmPort>` for `model_id` based on what the registry says
/// its provider is.
///
/// - `"claude"` provider (or any unknown/unrecognised provider) → returns `Arc::new(llm)`,
///   the existing Anthropic `Llm` that was already built by the caller.
/// - `"openrouter"` provider → resolves `OPENROUTER_API_KEY` from `creds` and returns an
///   `Arc<OpenRouterCompleter>` that self-throttles via `limiter` before each HTTP call.
///   Returns an error when the key is not set.
///
/// `limiter` is a shared [`crate::rate_limit::ProviderRateLimiter`] (held in `AppState`).
/// Passing `Arc::new(ProviderRateLimiter::new())` in tests is fine; the default cap for
/// the `"openrouter"` bucket is 20 RPM.
///
/// This is intentionally a free function (not a method on `AppState`) so it can be
/// imported and tested without pulling in the full server state.
pub fn build_completer(
    model_id: &str,
    registry: &crate::model_registry::ModelRegistry,
    creds: &dyn crate::credentials::CredentialStore,
    llm: std::sync::Arc<Llm>,
    limiter: std::sync::Arc<crate::rate_limit::ProviderRateLimiter>,
    // The OpenRouter provider-safety policy (see `crate::provider_policy`) — resolve
    // from the app's persisted settings at the call site (e.g.
    // `state.settings().provider_policy()` in `camerata-server`) and pass it in here.
    // Ignored for the Claude path (Anthropic's API has no comparable per-request
    // provider-routing surface); required (not optional) because callers should always
    // have a real answer, even if it's just `ProviderPolicy::default()`.
    policy: &crate::provider_policy::ProviderPolicy,
) -> anyhow::Result<std::sync::Arc<dyn LlmPort>> {
    let provider = registry
        .all_entries()
        .into_iter()
        .find(|e| e.id == model_id)
        .map(|e| e.provider)
        .unwrap_or_else(|| "claude".to_string());

    match provider.as_str() {
        "openrouter" => {
            let key = crate::credentials::openrouter_api_key(creds).ok_or_else(|| {
                anyhow::anyhow!(
                    "model `{model_id}` is an OpenRouter model but no OpenRouter API key is \
                     configured; add it in the app (Settings, Credentials) or set \
                     OPENROUTER_API_KEY before using this model"
                )
            })?;
            Ok(std::sync::Arc::new(OpenRouterCompleter {
                api_key: key,
                limiter,
                session_id: new_session_token(),
                policy: policy.clone(),
                registry: registry.clone(),
            }))
        }
        // "claude" or any unrecognised provider: use the existing Anthropic Llm.
        _ => Ok(llm),
    }
}

// ════════════════════════════════════════════════════════════════════════════════════
// CHAIN FALLBACK
// ════════════════════════════════════════════════════════════════════════════════════
//
// `call_with_fallback` walks a model chain, trying each model in order. On a
// retryable error it advances to the next entry; on a fatal error it surfaces
// immediately; if every model fails the last error is returned.
//
// Retryable (advance to next model):
//   - 429 (rate limit) / 402 (quota) — model is temporarily unavailable
//   - 5xx — provider down
//   - Timeout / network errors (IO-level failures)
//
// Fatal (surface immediately, burn no more of the chain):
//   - 401 / 403 — auth error; fixing the key is required, not a different model
//
// Selective on 400 — only capability 400s advance the chain:
//   - "context length exceeded" → try a longer-context model further down the chain
//   - "tool use not supported" → try a tool-capable model
//   - Generic / other 400 → surface immediately (would fail identically on every model)

/// Sends one OpenRouter request and reads the whole body.
async fn send_openrouter(
    builder: reqwest::RequestBuilder,
) -> anyhow::Result<(reqwest::StatusCode, String)> {
    let resp = builder
        .send()
        .await
        .map_err(|e| anyhow::Error::new(e).context("OpenRouter API request failed"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| anyhow::Error::new(e).context("OpenRouter API response body failed"))?;
    Ok((status, text))
}

/// [`is_retryable_for_chain`] for an error that may carry the real HTTP status: a typed failure's
/// status decides auth (401, 403: never), quota and rate limit (402, 429) and 5xx (always), and
/// only an error without one is read by its text.
pub fn is_retryable_for_chain_error(e: &anyhow::Error, text: &str) -> bool {
    if let Some((status, _)) = crate::failure::call_failure_of(e).and_then(|f| f.http.as_ref()) {
        match *status {
            401 | 403 => return false,
            402 | 429 | 500..=599 => return true,
            _ => {}
        }
    }
    is_retryable_for_chain(text)
}

/// Classify an error string to decide whether to advance the fallback chain.
///
/// Returns `true` when the next model should be tried; `false` when the error
/// should be surfaced immediately (auth, generic bad-request, etc.).
pub fn is_retryable_for_chain(err_msg: &str) -> bool {
    let lower = err_msg.to_ascii_lowercase();
    // A status counts only as a whole number outside a URL, in the status position: a random
    // port, a request id or a byte count that holds "403" is not an auth error (#732, #684).
    let status = |code: &str| crate::failure::mentions_status(&lower, &[code]);
    // Never retry auth errors.
    if status("401")
        || status("403")
        || lower.contains("unauthorized")
        || lower.contains("forbidden")
    {
        return false;
    }
    // Rate limit / quota → retryable.
    if status("429") || lower.contains("rate limit") || lower.contains("rate_limit") {
        return true;
    }
    if status("402") || lower.contains("quota") || lower.contains("insufficient") {
        return true;
    }
    // 5xx → retryable (provider down).
    if status("500")
        || status("502")
        || status("503")
        || status("504")
        || lower.contains("internal server error")
        || lower.contains("bad gateway")
        || lower.contains("service unavailable")
    {
        return true;
    }
    // Network / timeout → retryable.
    if lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("connection")
        || lower.contains("network")
        || lower.contains("io error")
        || lower.contains("dns")
    {
        return true;
    }
    // Capability 400s → retryable (a longer-context or tool-capable model may work).
    if lower.contains("context_length_exceeded")
        || lower.contains("context length exceeded")
        || lower.contains("too long")
        || lower.contains("maximum context")
        || lower.contains("tool use not supported")
        || lower.contains("tools not supported")
        || lower.contains("tool_use_not_supported")
    {
        return true;
    }
    // All other errors (including generic 400): surface immediately.
    false
}

/// Try each model in `chain` in order, returning the first success.
///
/// For each model: builds the right `LlmPort` via `build_completer`, then calls
/// `complete`. On a retryable error (see [`is_retryable_for_chain`]) the next model
/// is tried. On a fatal error the chain is stopped and the error surfaced. If every
/// model in the chain fails, the last error is returned.
///
/// `base_req` is cloned per attempt and `.with_model(model_id)` applied so each call
/// targets the correct model. The rest of the request (prompt, system, tokens) is
/// unchanged.
pub async fn call_with_fallback(
    chain: &[String],
    registry: &crate::model_registry::ModelRegistry,
    creds: &dyn crate::credentials::CredentialStore,
    llm: std::sync::Arc<Llm>,
    limiter: std::sync::Arc<crate::rate_limit::ProviderRateLimiter>,
    policy: &crate::provider_policy::ProviderPolicy,
    base_req: LlmRequest,
) -> anyhow::Result<LlmResponse> {
    if chain.is_empty() {
        anyhow::bail!("call_with_fallback: model chain is empty");
    }
    let mut last_err = anyhow::anyhow!("call_with_fallback: no models tried");
    for model_id in chain {
        let completer = build_completer(
            model_id,
            registry,
            creds,
            llm.clone(),
            limiter.clone(),
            policy,
        )?;
        let req = base_req.clone().with_model(model_id);
        match completer.complete(req).await {
            Ok(resp) => return Ok(resp),
            Err(e) => {
                // The whole chain: a typed transport error's cause ("operation timed out") is
                // in its source, not in the outer context.
                let msg = format!("{e:#}");
                if is_retryable_for_chain_error(&e, &msg) {
                    last_err = anyhow::anyhow!(
                        "model `{model_id}` retryable error (advancing chain): {msg}"
                    );
                    continue;
                } else {
                    // Fatal — surface immediately without trying remaining models.
                    return Err(anyhow::anyhow!(
                        "model `{model_id}` fatal error (chain stopped): {msg}"
                    ));
                }
            }
        }
    }
    Err(last_err)
}

#[cfg(test)]
mod temperature_tests;

// The model-input chokepoint: every wire builder redacts what it is about to send.
#[cfg(test)]
mod cli_isolation_tests;
#[cfg(test)]
mod cli_pricing_tests;
#[cfg(test)]
mod cli_stdin_tests;
#[cfg(test)]
mod cli_system_prompt_tests;
#[cfg(test)]
mod model_input_tests;
#[cfg(test)]
mod prompt_cache_tests;
#[cfg(test)]
mod room_output_tests;

// The streamed API leg against a local mock server: SSE folding, salvage, cut-off at the cap.
#[cfg(test)]
mod stream_tests;
// A billed refusal reaches the usage ledger through complete and complete_streaming.
#[cfg(test)]
mod refusal_ledger_tests;
// A turn that streams tells its watcher while it runs, on both legs (#984).
#[cfg(test)]
mod turn_progress_tests;

#[cfg(test)]
mod part_a_tests;
#[cfg(test)]
mod part_b_tests;
#[cfg(test)]
mod part_c_tests;

/// The OpenRouter post keeps the typed `reqwest` timeout, so a stalled provider classifies as a
/// retryable transport failure (reqwest's `Display` omits its source, so flattening to text
/// loses the "timed out").
#[cfg(test)]
mod openrouter_timeout_tests;
// A status code in error text counts only as a whole number outside a URL (#732).
#[cfg(test)]
mod status_code_tests;
