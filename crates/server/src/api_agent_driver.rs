//! Native, provider-agnostic `ApiAgentDriver`.
//!
//! Build 3b: the agentic tool-use loop running IN-PROCESS against any provider's
//! chat-completions API (OpenRouter or Anthropic). Tool calls are executed directly
//! through the gateway library functions — the same `evaluate_call` + `arm_*` rule
//! arms that back the MCP gateway — so Layer-1 invariants are enforced identically
//! regardless of which driver (CLI or API) runs the agent loop.
//!
//! # Why it lives in `camerata-server`
//!
//! `camerata-agent` does NOT depend on `camerata-server`. The `LlmPort` trait +
//! `OpenRouterCompleter` live in `camerata-server`. The gateway library lives in
//! `camerata-gateway`. `camerata-server` already depends on both, so `ApiAgentDriver`
//! placed here avoids a dependency cycle. The `AgentDriver` trait (from
//! `camerata-core`) is the seam; both `ClaudeCliDriver` (in `camerata-agent`) and
//! this type implement it.
//!
//! # Layer-1 invariants enforced here
//!
//! 1. **`gated_write` is the ONLY write path.** No shell, no `Write`/`Edit`/`Bash`
//!    built-ins are exposed. All filesystem mutations go through `evaluate_call` first;
//!    a deny stops the write and records a denial in the outcome.
//! 2. **`delegate` / `fan_out` are orchestrator-only.** The non-orchestrator `ApiAgentDriver`
//!    never exposes them in its tool schemas. Callers must set `orchestrator = true`
//!    explicitly to get those tools, and even then the gateway's own registration is the
//!    final arbiter.
//! 3. **`shell` / `Task` are never exposed.** The tool schema list is an explicit allowlist;
//!    any tool not in it is not callable.
//! 4. **Worktree jail for writes.** `gated_write` paths that escape the worktree (via the
//!    existing gateway rules: `SEC-NO-PATH-ESCAPE-1` + the symlink-resolving worktree prefix
//!    check) are denied before the file is written.
//! 5. **Read jail for reads.** `Read`, `Glob`, `Grep` and `LS` may read only the worktree and
//!    the read folders the run declared. Symlinks are resolved before the check, and a root
//!    that would open (nearly) everything (empty, relative, the filesystem root) is dropped,
//!    so with no usable root every read is refused.
//! 6. **Every read is logged.** Each read tool call lands in the run's [`ReadLog`] (shared with
//!    the lead and its children) and, when wired, the governance log, with whether the jail
//!    allowed it.
//! 7. **Spend limit.** A run given a [`SpendMeter`] with a limit sends no request that could
//!    pass it; the meter is shared by handle with children, and admission reserves each
//!    request's ceiling atomically so concurrent children cannot overshoot together.
//!
//! # Tool-call normalization
//!
//! The driver normalizes BOTH formats into the one internal `ToolInvocation` type:
//! - **OpenAI / OpenRouter style** (`choices[0].message.tool_calls[]`): each item has
//!   `id`, `type: "function"`, `function: {name, arguments}` where `arguments` is a
//!   JSON string.
//! - **Anthropic style** (`content[]` blocks of `type: "tool_use"`): each item has
//!   `id`, `name`, `input` (already a JSON object, not a string).
//!
//! After normalization, both become `ToolInvocation { id, name, input }`.
//!
//! # Event parity
//!
//! The driver emits `GateEvent`s to the `RunStore` on every tool call attempt (allow /
//! deny) and on loop milestones, matching the events the CLI driver emits via the
//! gateway JSONL sink. Per-turn is fine for v1; token-level streaming is a
//! `TODO(provider-agnostic-followup)`.
//!
//! # Read tools
//!
//! `Read`, `Glob`, `Grep`, `LS` are executed in-process directly on the filesystem, inside
//! the read jail (invariant 5) and the read log (invariant 6). They carry no write authority,
//! so they need no gate evaluation. The results are fed back to the model as tool-result
//! messages.
//!
//! # Iteration cap
//!
//! The loop is capped at the Agent turns limit (#673,
//! `camerata_api_types::limits::LimitKey::AgentTurns`) to bound runaway agents: the project's
//! setting, read at the run start and handed over in the run's [`DriverControls`], which only
//! [`DriverControls::for_run`] builds from the run's `Limits`. The registry's default is only for
//! a driver no run built ([`DriverControls::without_a_run`]). A malformed
//! tool-call or a repeating loop that never emits a final text response will be
//! terminated and the partial result (or an `INCOMPLETE` marker) returned.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use async_trait::async_trait;
use camerata_agent::HeartbeatFn;
use camerata_core::{AgentDriver, AgentOutcome, Decision, Role, RuleId, ToolCall};
use camerata_gateway::evaluate_call;
use serde_json::Value;

use crate::llm::{LlmPort, LlmRequest, LlmResponse};

mod anthropic_wire;
mod jail;
mod spend;
mod tool_feedback;
mod tools;

// The moved items keep their old paths: `pub` items are re-exported by name, and the globs
// re-export each `pub(crate)` item at `pub(crate)` and bring the `pub(super)` ones into this
// module, so the children reach one another through their `use super::*;`.
pub(crate) use anthropic_wire::*;
use jail::*;
pub(crate) use spend::*;
pub use spend::{SpendMeter, SpendReservation, TurnCost};
pub(crate) use tool_feedback::*;
use tools::*;

// ─── constants ────────────────────────────────────────────────────────────────

/// Maximum bytes a single `gated_write` content field may carry. A safety guard
/// against accidentally large writes; 2 MiB covers any realistic source file.
const MAX_WRITE_BYTES: usize = 2 * 1024 * 1024;

/// Maximum output from a read-tool execution returned to the model per call.
/// Truncated beyond this to avoid blowing up the context window.
const MAX_READ_OUTPUT_BYTES: usize = 64 * 1024; // 64 KiB

// ─── tool names (must agree with camerata-agent constants) ───────────────────

const GATED_WRITE: &str = "gated_write";
const TOOL_READ: &str = "Read";
const TOOL_GLOB: &str = "Glob";
const TOOL_GREP: &str = "Grep";
const TOOL_LS: &str = "LS";
const TOOL_DELEGATE: &str = "delegate";
const TOOL_FAN_OUT: &str = "fan_out";

/// Anthropic Messages API version header value, shared with `llm.rs::complete_api`.
const ANTHROPIC_VERSION: &str = "2023-06-01";

// ─── provider wire shape ─────────────────────────────────────────────────────

/// The HTTP wire shape the `ApiAgentDriver` speaks. Decides the request URL + headers,
/// the tool-schema format, the tool-result message format, and which normalizer branch
/// the response is parsed by.
///
/// Both shapes route every tool call through the SAME `GovernanceGateway`
/// (`evaluate_call`) — this enum only chooses the transport, never the gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiShape {
    /// OpenAI-compatible chat-completions shape (OpenRouter):
    /// `messages` + OpenAI `tools` (`[{type:"function", function:{...}}]`),
    /// `Authorization: Bearer`, tool results appended as `{role:"tool", tool_call_id, content}`.
    OpenRouter,
    /// Anthropic Messages API shape:
    /// top-level `system` + Anthropic `tools` (`[{name, description, input_schema}]`),
    /// `x-api-key` + `anthropic-version` headers, tool results appended as a user message
    /// `{role:"user", content:[{type:"tool_result", tool_use_id, content}]}`.
    Anthropic,
}

// ─── normalized tool invocation ──────────────────────────────────────────────

/// One tool call the model has requested, normalized out of provider-specific shapes.
#[derive(Debug, Clone)]
pub(crate) struct ToolInvocation {
    /// Provider-assigned call id (used to build the tool-result message).
    pub(crate) id: String,
    /// Tool name as the model emitted it.
    pub(crate) name: String,
    /// Parsed JSON input (Anthropic sends this as an object; OpenAI as a string we parse).
    pub(crate) input: Value,
}

// ─── read log + driver controls ───────────────────────────────────────────────

/// One read tool call: which tool, what path (relative to the jail when it was allowed, as
/// asked when it was refused), how many bytes went back to the model, and whether it was allowed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadLogEntry {
    /// The agent that read: `agent` for the run's own driver, `delegate-child` for a child.
    pub agent: String,
    pub tool: String,
    pub path: String,
    pub bytes: usize,
    pub allowed: bool,
}

/// The reads of one run, shared by handle: a clone writes into the same list, so a child agent
/// or a lead given the run's handle logs into the parent run's log.
#[derive(Debug, Clone, Default)]
pub struct ReadLog(Arc<std::sync::Mutex<Vec<ReadLogEntry>>>);

impl ReadLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn record(&self, entry: ReadLogEntry) {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push(entry);
    }

    /// A copy of every read logged so far, in order.
    pub fn entries(&self) -> Vec<ReadLogEntry> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// True when both handles write into the same list.
    pub fn same_log(&self, other: &ReadLog) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What a run hands to every driver it builds so they act as one run: the shared read log, the
/// declared read folders, the governance trail and the limits the run read at its start.
///
/// There is no `Default`: the limits come from [`DriverControls::for_run`], which takes the run's
/// `Limits`, or from [`DriverControls::without_a_run`] at the reviewed sites that build a driver
/// outside any run (#673).
#[derive(Clone)]
pub struct DriverControls {
    /// The run's read log. `None` = the driver keeps a log of its own.
    pub read_log: Option<ReadLog>,
    /// Folders the read tools may read besides the worktree (declared sibling repos).
    pub read_roots: Vec<PathBuf>,
    /// The governance trail and the run id every event is tagged with.
    pub governance: Option<(Arc<camerata_persistence::GovernanceLog>, String)>,
    /// Name for the read log's `agent` column. `None` = `agent`.
    pub agent_label: Option<String>,
    /// The run's spend meter. `None` = the driver has a meter of its own with no limit.
    pub spend: Option<SpendMeter>,
    /// The Agent turns, CLI turns and CLI time the run read at its start (#673).
    agent_limits: camerata_api_types::limits::AgentLimits,
}

impl DriverControls {
    /// The controls of a run that read `limits` from its project at its start: every driver the
    /// run builds stops at those limits. The other controls start empty.
    pub fn for_run(limits: &camerata_api_types::limits::Limits) -> Self {
        Self {
            read_log: None,
            read_roots: Vec::new(),
            governance: None,
            agent_label: None,
            spend: None,
            agent_limits: limits.agent_limits(),
        }
    }

    /// The controls of a driver built outside any run (a factory before a run hands it its
    /// controls, the no-run builder): the registry's limits. A run never uses this.
    #[allow(clippy::disallowed_methods)] // Reviewed: no project, so no saved limits (#673).
    pub fn without_a_run() -> Self {
        Self::for_run(&camerata_api_types::limits::Limits::defaults())
    }

    /// The limits every driver built with these controls stops at.
    pub fn agent_limits(&self) -> camerata_api_types::limits::AgentLimits {
        self.agent_limits
    }
}

/// Apply a run's controls to a driver.
fn apply_controls(mut driver: ApiAgentDriver, controls: &DriverControls) -> ApiAgentDriver {
    if let Some(log) = &controls.read_log {
        driver = driver.with_read_log(log.clone());
    }
    if !controls.read_roots.is_empty() {
        driver = driver.with_read_roots(controls.read_roots.clone());
    }
    if let Some((log, run_id)) = &controls.governance {
        driver = driver.with_governance(log.clone(), run_id.clone());
    }
    if let Some(label) = &controls.agent_label {
        driver = driver.with_agent_label(label.clone());
    }
    if let Some(meter) = &controls.spend {
        driver = driver.with_spend_meter(meter.clone());
    }
    driver.max_turns = controls.agent_limits.agent_turns().max(1);
    #[cfg(test)]
    built_spy::record(&driver);
    driver
}

/// The controls the lead gets: the run's, with the lead named in the read log.
fn lead_controls(run: &DriverControls) -> DriverControls {
    DriverControls {
        agent_label: Some("lead".to_string()),
        ..run.clone()
    }
}

/// The controls a child agent gets from its parent's: the same read log, read folders and
/// governance trail, so what a child reads lands in the parent run's record.
fn child_controls_from(parent: &DriverControls) -> DriverControls {
    DriverControls {
        agent_label: Some("delegate-child".to_string()),
        ..parent.clone()
    }
}

// ─── ApiAgentDriver ──────────────────────────────────────────────────────────

/// A native, provider-agnostic agentic driver.
///
/// Owns the multi-turn tool-use loop: call the provider → parse tool-calls →
/// execute each through the gateway library → feed results back → repeat.
///
/// Constructed by [`ApiAgentDriver::new`]. Use [`ApiAgentDriver::as_orchestrator`] and
/// the other `with_*` builders to configure it before calling `run`. The worktree is a
/// constructor argument, so a driver that can write cannot exist without one.
#[derive(Clone)]
pub struct ApiAgentDriver {
    /// The `LlmPort` that makes the provider API calls.
    completer: Arc<dyn LlmPort>,
    /// Model id to request (empty = completer's default).
    pub model: String,
    /// The worktree the agent's writes are jailed to. Enforced by the gateway rules
    /// (`SEC-NO-PATH-ESCAPE-1` + worktree-prefix check below) on every `gated_write`, and the
    /// first place the read tools may read. Private so nothing swaps it after construction.
    worktree: PathBuf,
    /// When `true`, `delegate` and `fan_out` tool schemas are included in the API request.
    /// Default `false`: workers never get these, enforcing depth-1.
    pub orchestrator: bool,
    /// The rule subset to evaluate writes against. Populated from the governed role at run time.
    /// Set by [`ApiAgentDriver::with_rule_subset`]; empty = no rules enforced (insecure, tests only).
    rule_subset: Vec<RuleId>,
    /// Stable OpenRouter session id for this driver instance. Passed as `session_id` in
    /// every request to activate sticky routing + KV-cache warmth from request #1. Must
    /// be stable within a run (so the cache stays warm across multi-turn loops) and
    /// distinct between independent runs (to avoid cross-run cache pollution). Derived
    /// from the `OpenRouterCompleter`'s session id at construction time; falls back to a
    /// fresh token for non-OR completers (no-op for them).
    session_id: String,
    /// When `true`, the NEXT provider call sends `X-OpenRouter-Cache-Clear: true` to force
    /// a fresh model response even when a cached response exists. Reset to `false` after
    /// each use. Set this on a stuck-loop retry via [`Self::bust_cache_on_next_call`].
    bust_cache: bool,
    /// Orchestrator-mode config carrying the per-model [`ServerChildDriverFactory`] (via
    /// [`camerata_gateway::delegate::OrchestratorConfig::child_driver_factory`]). When
    /// `Some` (set only on an orchestrator-mode driver via
    /// [`Self::with_orchestrator_config`]) the native `delegate`/`fan_out` tool arms
    /// dispatch through the gated `run_delegated`/`run_fan_out` primitives — each child
    /// resolved per-model via the factory. When `None` (every worker, and any orchestrator
    /// not yet given a config) those arms return an honest "not configured" message and
    /// NEVER spawn — the gate is never reimplemented here.
    orchestrator_config: Option<camerata_gateway::delegate::OrchestratorConfig>,
    /// The provider wire shape for the agentic HTTP request side. Default
    /// [`ApiShape::OpenRouter`] (back-compat: every existing construction stays OpenRouter).
    /// Set to [`ApiShape::Anthropic`] via [`Self::with_shape`] for the Anthropic Messages
    /// API path. The shape decides URL + headers + tool-schema format + tool-result format +
    /// normalizer branch. It does NOT change the gate.
    shape: ApiShape,
    /// The Anthropic API key, used ONLY when `shape == ApiShape::Anthropic`. Resolved from
    /// `credentials::anthropic_api_key` (store first, env fallback) at build time.
    /// `None` on the OpenRouter path (the OpenRouter key is read off the completer instead).
    anthropic_api_key: Option<String>,
    /// LIFECYCLE-7 liveness heartbeat. Fired once per agentic loop iteration so a healthy,
    /// long-running API-driven run keeps `last_activity_ms` fresh and does NOT read as stalled.
    /// The CLI path fires its heartbeat per output line via `ClaudeCliDriver::with_on_activity`;
    /// the API loop has no line stream, so it beats per turn instead. `None` = no heartbeat
    /// (tests / callers that don't wire one).
    on_activity: Option<HeartbeatFn>,
    /// Phase H2: the audit-trail governance log this driver's tool calls are recorded into,
    /// paired with the run id every recorded event is tagged with. `None` = no governance
    /// trail (tests, or a caller that hasn't wired one) — every record site is a no-op then,
    /// same fail-soft posture as [`crate::AppState::record_governance`]. Set together via
    /// [`Self::with_governance`] (a bare log with no run id is useless — every row needs one).
    governance_log: Option<Arc<camerata_persistence::GovernanceLog>>,
    /// The run id every governance event this driver records is tagged with. `None` unless
    /// [`Self::with_governance`] was called.
    run_id: Option<String>,
    /// Extra folders the read tools may read besides the worktree (declared sibling repos).
    read_roots: Vec<PathBuf>,
    /// Every read tool call this driver makes (and, by shared handle, its children's).
    read_log: ReadLog,
    /// Who the read log names as the reader.
    agent_label: String,
    /// What this driver has spent on model calls, and the limit it stops at.
    spend: SpendMeter,
    /// The most agentic loop turns before the driver declares INCOMPLETE and surfaces the
    /// partial result: the Agent turns limit (#673).
    max_turns: usize,
}

impl ApiAgentDriver {
    /// Build a new driver backed by `completer` using `model`.
    ///
    /// If `completer` is an [`crate::llm::OpenRouterCompleter`], its `session_id` is
    /// inherited here so every direct HTTP call (the tool-schema path) uses the same
    /// session id as bare-LLM calls made through the `LlmPort` trait.
    pub fn new(
        completer: Arc<dyn LlmPort>,
        model: impl Into<String>,
        worktree: impl Into<PathBuf>,
    ) -> Self {
        // Inherit the session id from an OpenRouterCompleter when available; fall back to
        // a stable per-instance token for other completer types (no-op for them).
        let session_id = completer
            .as_any()
            .downcast_ref::<crate::llm::OpenRouterCompleter>()
            .map(|or| or.session_id_for_agent())
            .unwrap_or_else(|| {
                use std::sync::atomic::{AtomicU64, Ordering};
                static COUNTER: AtomicU64 = AtomicU64::new(0);
                let n = COUNTER.fetch_add(1, Ordering::Relaxed);
                let nanos = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0);
                format!("cam-drv-{nanos:x}-{n:x}")
            });
        Self {
            completer,
            model: model.into(),
            worktree: worktree.into(),
            orchestrator: false,
            rule_subset: Vec::new(),
            session_id,
            bust_cache: false,
            orchestrator_config: None,
            shape: ApiShape::OpenRouter,
            anthropic_api_key: None,
            on_activity: None,
            governance_log: None,
            run_id: None,
            read_roots: Vec::new(),
            read_log: ReadLog::new(),
            agent_label: "agent".to_string(),
            spend: SpendMeter::unlimited(),
            // A run's limits replace this through `apply_controls`.
            max_turns: DriverControls::without_a_run().agent_limits().agent_turns(),
        }
    }

    /// The most agentic loop turns this driver takes.
    pub fn max_turns(&self) -> usize {
        self.max_turns
    }

    /// Stop the run once it has spent `usd` dollars (builder form). A figure that is not a
    /// positive dollar amount makes the run refuse to start rather than run unlimited.
    pub fn with_spend_limit(mut self, usd: f64) -> Self {
        self.spend = SpendMeter::with_limit(usd).unwrap_or_else(|why| {
            SpendMeter::from_inner(None, Some(format!("{why}; nothing was sent")))
        });
        self
    }

    /// Spend against the run's shared meter (builder form), so a child counts against its
    /// parent's limit.
    pub fn with_spend_meter(mut self, meter: SpendMeter) -> Self {
        self.spend = meter;
        self
    }

    /// The handle to this driver's spend meter.
    pub fn spend_meter(&self) -> SpendMeter {
        self.spend.clone()
    }

    /// Log reads into `log` (the run's shared handle) instead of a log of this driver's own.
    pub fn with_read_log(mut self, log: ReadLog) -> Self {
        self.read_log = log;
        self
    }

    /// The handle to this driver's read log.
    pub fn read_log(&self) -> ReadLog {
        self.read_log.clone()
    }

    /// Name this driver in the read log (`delegate-child` for a child).
    pub fn with_agent_label(mut self, label: impl Into<String>) -> Self {
        self.agent_label = label.into();
        self
    }

    /// Wire the LIFECYCLE-7 liveness heartbeat. Builder form. The callback fires once per
    /// agentic loop iteration (each provider turn), keeping `last_activity_ms` fresh so a
    /// healthy long API-driven run is never reported stalled. No-op when never set.
    pub fn with_on_activity(mut self, cb: HeartbeatFn) -> Self {
        self.on_activity = Some(cb);
        self
    }

    /// Set the provider wire shape (URL + headers + tool-schema + tool-result + normalizer
    /// branch). Builder form. Default is [`ApiShape::OpenRouter`]; use
    /// [`ApiShape::Anthropic`] for the Anthropic Messages API path.
    ///
    /// This is transport-only: the same `evaluate_call` gate runs on every tool call
    /// regardless of shape. Switching to Anthropic does NOT expose any new tool, does NOT
    /// loosen the worktree jail, and does NOT enable delegate/fan_out (those still require
    /// `as_orchestrator(true)` + an attached config).
    pub fn with_shape(mut self, shape: ApiShape) -> Self {
        self.shape = shape;
        self
    }

    /// Attach the Anthropic API key for the Anthropic shape. Builder form. No-op on the
    /// OpenRouter path (which reads its key off the completer). Mirrors `llm.rs`'s use of
    /// `ANTHROPIC_API_KEY`.
    pub fn with_anthropic_api_key(mut self, key: impl Into<String>) -> Self {
        let k = key.into();
        if !k.trim().is_empty() {
            self.anthropic_api_key = Some(k);
        }
        self
    }

    /// Attach an orchestrator-mode [`camerata_gateway::delegate::OrchestratorConfig`] (which
    /// carries the per-model [`ServerChildDriverFactory`]) so the native `delegate`/`fan_out`
    /// arms dispatch through the gated `run_delegated`/`run_fan_out` primitives. Builder form.
    ///
    /// Only meaningful together with `as_orchestrator(true)`. Setting it does NOT loosen the
    /// gate: children are still built by the factory as gated_write-only, jailed, depth-1
    /// workers; this driver only ROUTES to the existing gated primitive, never reimplements it.
    pub fn with_orchestrator_config(
        mut self,
        config: camerata_gateway::delegate::OrchestratorConfig,
    ) -> Self {
        self.orchestrator_config = Some(config);
        self
    }

    /// Request that the next provider call clears the OpenRouter response cache.
    ///
    /// Sets the internal `bust_cache` flag, which causes `call_openrouter_with_tools`
    /// to include `X-OpenRouter-Cache-Clear: true` on the immediate next call only
    /// (the flag is reset after each use inside the loop). Use this when the loop
    /// detects a bad or repeating cached response and needs a fresh model completion.
    ///
    /// No-op for non-OpenRouter completers.
    pub fn bust_cache_on_next_call(&mut self) {
        self.bust_cache = true;
    }

    /// Set the rule subset to enforce on `gated_write` calls. Should be the role's
    /// `rule_subset` plus the gateway-enforced gate rules (same as the CLI path via
    /// `governed_role`). Builder form.
    pub fn with_rule_subset(mut self, rules: Vec<RuleId>) -> Self {
        self.rule_subset = rules;
        self
    }

    /// Declare extra folders the read tools may read (sibling repos), beside the worktree.
    pub fn with_read_roots(mut self, roots: Vec<PathBuf>) -> Self {
        self.read_roots = roots;
        self
    }

    /// Mark this driver as orchestrator-mode (includes `delegate` + `fan_out` in the
    /// tool schema). Builder form. Only the lead / strongest stage should set this.
    pub fn as_orchestrator(mut self, orchestrator: bool) -> Self {
        self.orchestrator = orchestrator;
        self
    }

    /// Override the model id. Builder form.
    pub fn with_model(mut self, model: impl Into<String>) -> Self {
        let m = model.into();
        if !m.trim().is_empty() {
            self.model = m;
        }
        self
    }

    /// Wire the Phase H2 governance-event audit trail: every `gated_write` deny/allow and
    /// every agentic step this driver executes is recorded into `log` under `run_id`. Builder
    /// form. Fail-soft by construction (mirrors [`crate::AppState::record_governance`]): a
    /// write error is `tracing::warn!`-logged and swallowed, never surfaced to the caller.
    /// Not called ⇒ `governance_log` stays `None` and every record site is a no-op — the
    /// default for tests and any driver built without an `AppState` in scope.
    pub fn with_governance(
        mut self,
        log: Arc<camerata_persistence::GovernanceLog>,
        run_id: impl Into<String>,
    ) -> Self {
        self.governance_log = Some(log);
        self.run_id = Some(run_id.into());
        self
    }
}

// ─── AgentDriver impl ────────────────────────────────────────────────────────

#[async_trait]
impl AgentDriver for ApiAgentDriver {
    /// Run the agentic tool-use loop for `role` + `task`.
    ///
    /// Returns [`AgentOutcome`] with the final result text, token cost estimate, and
    /// any gate denials recorded during the run.
    async fn run(&self, role: &Role, task: &str) -> anyhow::Result<AgentOutcome> {
        run_loop(self, role, task).await
    }
}

// ─── Anthropic-shape routing helpers ───────────────────────────────────────────

/// A no-op `LlmPort` used as the placeholder completer for an Anthropic-shape
/// `ApiAgentDriver`. The Anthropic path makes its HTTP call directly in
/// `call_anthropic_with_tools` (using the key carried on the driver), so this completer's
/// `complete` is only ever reached on the schema-less fallback — which the Anthropic path
/// only takes when NO key is attached. With a key attached it is never called; we still
/// give it an honest implementation so any unexpected use fails loudly rather than silently.
struct AnthropicNoopCompleter;

#[async_trait]
impl LlmPort for AnthropicNoopCompleter {
    async fn complete(&self, _req: LlmRequest) -> anyhow::Result<LlmResponse> {
        anyhow::bail!(
            "AnthropicNoopCompleter::complete reached — the Anthropic ApiAgentDriver should \
             make its call via call_anthropic_with_tools, not the LlmPort trait"
        )
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        _on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.complete(req).await
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

/// The refusal for an in-process loop asked for without a worktree: it offers a write tool, and
/// with no worktree the write would go to whatever path the model named.
fn no_worktree_refusal(model_id: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "the in-process agent loop for `{model_id}` writes files, so it needs a worktree to \
         keep those writes inside; none was given. Nothing was started."
    )
}

/// Resolve the compliance-safety [`crate::llm::BackendResolution`] for the `claude` provider
/// (`docs/design/2026-09-22_per-project-backend.md`), given the caller-supplied project (or
/// chat) [`crate::llm::ProjectBackend`] setting. No env read at all — the setting is the
/// caller's entire input, already resolved from `project.backend` by the gov-dev agent driver
/// factories below.
///
/// ONE credential read: the key is resolved once and that same value both decides the
/// resolution and is returned for the `Api` arm (`Ok(Some(key))`), so no path reads the
/// keychain twice. `Ok(None)` is the `Cli` resolution; `Err` is `Blocked`.
fn resolve_claude_backend(
    creds: &dyn crate::credentials::CredentialStore,
    backend: crate::llm::ProjectBackend,
) -> anyhow::Result<Option<String>> {
    let key = crate::credentials::anthropic_api_key(creds);
    match crate::llm::resolve_backend(backend, key.is_some()) {
        crate::llm::BackendResolution::Blocked { message } => anyhow::bail!(message),
        crate::llm::BackendResolution::Api => Ok(key),
        crate::llm::BackendResolution::Cli => Ok(None),
    }
}

/// Build a `claude`-provider driver: an Anthropic-shape [`ApiAgentDriver`] when the resolved
/// backend is `Api` (and a key is present), else the [`ClaudeCliDriver`].
///
/// Shared by [`build_agent_driver`], [`ServerChildDriverFactory`], and
/// [`ServerOrchestratorDriverFactory`] so a Claude tier honors the same per-model provider
/// coupling everywhere: under `Api` it uses the Anthropic API agent; under `Cli` it uses the
/// CLI. Either way the result is gated identically (same `evaluate_call`, same worktree jail,
/// same orchestrator gating).
///
/// The compliance-safety gate (`docs/design/2026-09-22_per-project-backend.md`): `backend` is
/// the calling PROJECT's (or, for a project-less caller, the chat) backend setting. Resolved
/// via [`resolve_claude_backend`] BEFORE any driver is built:
/// - `Blocked` -> refuse to build ANYTHING; returns `Err` (the caller must not start the run).
/// - `Api` / `Cli` -> proceeds normally.
// too_many_arguments: a flat construction helper shared by three driver factories; every
// parameter is an independent knob, and a params struct would only mirror these fields.
#[allow(clippy::too_many_arguments)]
fn build_claude_driver(
    model_id: &str,
    // ROUTES-9: credential store, consulted store-first (env fallback) for the Anthropic key
    // instead of a per-request env `set_var`.
    creds: &dyn crate::credentials::CredentialStore,
    mcp_config_path: &str,
    rule_subset: Vec<RuleId>,
    worktree: Option<PathBuf>,
    orchestrator: bool,
    // Opt this CLI agent into the READ-CLASS `raise_escalation` gateway tool. Only meaningful on
    // the CLI path (the gateway MCP provides the tool); ignored by the Anthropic-API shape.
    escalation: bool,
    // LIFECYCLE-7 liveness heartbeat. Wired onto whichever concrete driver is built (CLI: per
    // output line; Anthropic API: per loop turn) so a healthy long run stays fresh.
    on_activity: Option<HeartbeatFn>,
    // Phase H2: the governance-event audit trail + this run's id, threaded onto the ApiAgentDriver
    // path only (the CLI path's own gate denials are recorded at the MCP boundary, Phase T — see
    // the module-level Phase H2 note). `None` for callers with no governance log wired (tests) or
    // for a caller that intentionally skips this instrumentation (delegated/fanned-out children).
    governance: Option<(Arc<camerata_persistence::GovernanceLog>, String)>,
    // The calling project's (or chat's) resolved backend setting. See the fn doc.
    backend: crate::llm::ProjectBackend,
    // The run's shared read log, declared read folders and governance trail.
    controls: &DriverControls,
) -> anyhow::Result<Arc<dyn AgentDriver>> {
    let key = resolve_claude_backend(creds, backend)?;
    if let Some(key) = key {
        // Anthropic Messages API agent. Same gate surface as every other ApiAgentDriver:
        // gated_write-only, worktree-jailed, delegate/fan_out only when orchestrator=true.
        // The loop offers `gated_write`; it cannot exist without a worktree to jail it to.
        let worktree = worktree.ok_or_else(|| no_worktree_refusal(model_id))?;
        let mut driver = ApiAgentDriver::new(Arc::new(AnthropicNoopCompleter), model_id, worktree)
            .with_rule_subset(rule_subset)
            .as_orchestrator(orchestrator)
            .with_shape(ApiShape::Anthropic)
            .with_anthropic_api_key(key);
        if let Some(cb) = on_activity {
            driver = driver.with_on_activity(cb);
        }
        if let Some((log, run_id)) = governance {
            driver = driver.with_governance(log, run_id);
        }
        Ok(Arc::new(apply_controls(driver, controls)))
    } else {
        let mut cli_driver = camerata_agent::ClaudeCliDriver::new(mcp_config_path)
            .as_orchestrator(orchestrator)
            .with_escalation(escalation);
        if !model_id.trim().is_empty() {
            cli_driver = cli_driver.with_model(model_id);
        }
        if let Some(wt) = worktree {
            cli_driver = cli_driver.with_worktree(wt);
        }
        if let Some(cb) = on_activity {
            cli_driver = cli_driver.with_on_activity(cb);
        }
        // The run's CLI turns and CLI time (#673).
        let cli_driver = cli_driver.with_agent_limits(controls.agent_limits());
        #[cfg(test)]
        built_spy::record_cli(&cli_driver, controls);
        Ok(Arc::new(cli_driver))
    }
}

// ─── driver selection factory ─────────────────────────────────────────────────

/// Select the right `Arc<dyn AgentDriver>` for `model_id` based on its provider.
///
/// - **`"claude"` provider (or unknown):** returns a `ClaudeCliDriver` (the Claude
///   subscription path — uses the local `claude` CLI, no per-token cost), OR — when the
///   resolved `backend` is `Api` and `ANTHROPIC_API_KEY` is set — an `ApiAgentDriver` in
///   [`ApiShape::Anthropic`] that drives the same in-process gateway over the Anthropic
///   Messages API.
/// - **`"openrouter"` provider:** returns an `ApiAgentDriver` backed by the
///   `OpenRouterCompleter` (the native, provider-agnostic loop, in-process gateway).
///
/// `run_session_id` is an optional stable id for this run (e.g. the UoW story id or a
/// run id string). When `Some`, it is set on the `OpenRouterCompleter` so every request
/// in this run shares the same OpenRouter session id, keeping the KV cache warm across
/// all multi-turn loop iterations. When `None` a per-instance token is generated.
///
/// This is the run-orchestration seam where driver selection happens, keeping the
/// choice out of every individual caller (dev_implement_run, etc.).
///
/// # Panics / errors
///
/// Returns `Err` when an OpenRouter driver is requested but the credential store
/// does not have the `OPENROUTER_API_KEY`.
#[allow(clippy::too_many_arguments)]
pub fn build_agent_driver(
    model_id: &str,
    registry: &crate::model_registry::ModelRegistry,
    policy: &crate::provider_policy::ProviderPolicy,
    creds: &dyn crate::credentials::CredentialStore,
    mcp_config_path: &str,
    rule_subset: Vec<RuleId>,
    worktree: Option<PathBuf>,
    orchestrator: bool,
    limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
    run_session_id: Option<&str>,
    escalation: bool,
    on_activity: Option<HeartbeatFn>,
    governance: Option<(Arc<camerata_persistence::GovernanceLog>, String)>,
    backend: crate::llm::ProjectBackend,
) -> anyhow::Result<Arc<dyn AgentDriver>> {
    build_agent_driver_with(
        model_id,
        registry,
        policy,
        creds,
        mcp_config_path,
        rule_subset,
        worktree,
        orchestrator,
        limiter,
        run_session_id,
        escalation,
        on_activity,
        governance,
        backend,
        &DriverControls::without_a_run(),
    )
}

/// [`build_agent_driver`] with the run's shared [`DriverControls`] (read log, declared read
/// folders): the entry point a run uses so every driver it builds acts as one run.
#[allow(clippy::too_many_arguments)]
pub fn build_agent_driver_with(
    model_id: &str,
    registry: &crate::model_registry::ModelRegistry,
    // THE TRUST CORE: the OpenRouter provider-safety policy (see
    // `crate::provider_policy`) — resolve from `state.settings().provider_policy()` at
    // the call site (safe by default) and pass it in. Threaded through to the
    // `OpenRouterCompleter` this builds, which enforces it on every request the driver
    // makes (both the bare-LLM and the tool-schema call sites). Ignored for the Claude
    // CLI/Anthropic-API path.
    policy: &crate::provider_policy::ProviderPolicy,
    creds: &dyn crate::credentials::CredentialStore,
    mcp_config_path: &str,
    rule_subset: Vec<RuleId>,
    worktree: Option<PathBuf>,
    orchestrator: bool,
    limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
    run_session_id: Option<&str>,
    // Opt the agent into the READ-CLASS `raise_escalation` gateway tool (CLI path only). `false`
    // for every caller except a governed dev run, which lets the agent self-escalate on rule
    // conditions. Adds no write path; the gate posture is unchanged.
    escalation: bool,
    // LIFECYCLE-7 liveness heartbeat. Threaded onto the concrete driver (CLI, Anthropic API, or
    // OpenRouter) so a healthy long run keeps `last_activity_ms` fresh and is not reported
    // stalled. `None` for callers that don't wire one (tests / non-supervised builds). Runners
    // pass `Arc::new(move || runs.touch_activity(&run_id, None))`, mirroring
    // investigation_run / update_branch_run.
    on_activity: Option<HeartbeatFn>,
    // Phase H2: the governance-event audit trail + this run's id, so the built driver records
    // `agent_step` / `gate_allow` / `gate_deny` events as it executes tool calls. `None` for
    // callers with no log wired (tests) or that intentionally skip it (delegated children —
    // see `ServerChildDriverFactory::build_child`). Only takes effect on the `ApiAgentDriver`
    // path (OpenRouter, or Anthropic-API-backend); the CLI path ignores it (see
    // `build_claude_driver`).
    governance: Option<(Arc<camerata_persistence::GovernanceLog>, String)>,
    // The compliance-safety gate (`docs/design/2026-09-22_per-project-backend.md`): the
    // calling project's (or, for a project-less caller, the chat's) resolved backend setting.
    // Only meaningful on the `claude` provider path (`build_claude_driver` enforces it);
    // ignored for `openrouter`, which has its own independent key-presence-or-error gate
    // above and no CLI transport to guard against.
    backend: crate::llm::ProjectBackend,
    controls: &DriverControls,
) -> anyhow::Result<Arc<dyn AgentDriver>> {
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

            let mut or_completer = crate::llm::OpenRouterCompleter::for_agent(
                key,
                limiter,
                policy.clone(),
                registry.clone(),
            );
            if let Some(sid) = run_session_id {
                or_completer = or_completer.with_session_id(sid);
            }
            let completer = Arc::new(or_completer);
            let worktree = worktree.ok_or_else(|| no_worktree_refusal(model_id))?;
            let mut driver = ApiAgentDriver::new(completer, model_id, worktree)
                .with_rule_subset(rule_subset)
                .as_orchestrator(orchestrator);
            if let Some(cb) = on_activity {
                driver = driver.with_on_activity(cb);
            }
            if let Some((log, run_id)) = governance {
                driver = driver.with_governance(log, run_id);
            }
            Ok(Arc::new(apply_controls(driver, controls)))
        }
        // "claude" or any unrecognised provider: CLI by default, or the Anthropic Messages
        // API agent when the resolved backend is `Api` and an Anthropic API key is configured.
        // `build_claude_driver` returns a `Result` (`Blocked` refuses to build anything), so
        // this arm doesn't wrap it in an extra `Ok(...)`.
        _ => build_claude_driver(
            model_id,
            creds,
            mcp_config_path,
            rule_subset,
            worktree,
            orchestrator,
            escalation,
            on_activity,
            governance,
            backend,
            controls,
        ),
    }
}

// ─── per-model child driver factory (provider coupling) ────────────────────────

/// Server-side [`camerata_gateway::delegate::ChildDriverFactory`] backed by
/// [`build_agent_driver`].
///
/// This is the seam that fixes per-model provider coupling for delegated / fanned-out
/// children: `run_delegated`/`run_fan_out` (in the gateway lib) ask this factory to build
/// each child for ITS tier's model, and the factory routes the model to its OWN provider
/// (Claude CLI, Anthropic API, or OpenRouter) via [`build_agent_driver`] — the child does
/// NOT inherit the parent orchestrator's provider.
///
/// # Gate contract (held for BOTH driver kinds)
///
/// Every child this returns is built as a WORKER (`orchestrator = false`) jailed to the
/// child `worktree`:
/// - **CLI child** (`claude` provider): [`build_agent_driver`] returns a `ClaudeCliDriver`
///   whose `--allowedTools` is `gated_write` + read-only tools (NO `delegate`/`fan_out`,
///   since `orchestrator = false`) and whose `--disallowedTools` is
///   `Task`/`Bash`/`Write`/`Edit`/`MultiEdit`/`NotebookEdit`. Its session mcp-config is the
///   ordinary [`camerata_agent::prepare_session`] config (NO `CAMERATA_DELEGATE_ENABLED`),
///   so its gateway never registers `delegate`/`fan_out` and its writes are jailed to the
///   worktree.
/// - **API child** (`openrouter` provider): [`build_agent_driver`] returns an
///   [`ApiAgentDriver`] with `orchestrator = false`, so [`build_tool_schemas`] omits
///   `delegate`/`fan_out`, the only mutation tool is `gated_write` (evaluated through the
///   same `evaluate_call` gate), and the worktree jail is enforced in
///   [`execute_gated_write`] + [`assert_in_worktree`].
///
/// Either way the child is **gated_write-only, worktree-jailed, depth-1 / non-orchestrator**
/// — identical to the legacy hard-coded CLI child, just on the correct provider.
pub struct ServerChildDriverFactory {
    registry: crate::model_registry::ModelRegistry,
    /// The OpenRouter provider-safety policy every OpenRouter-provider child inherits
    /// from the parent run (see `crate::provider_policy`) — children never get their own
    /// independent safety posture.
    policy: crate::provider_policy::ProviderPolicy,
    creds: Arc<dyn crate::credentials::CredentialStore>,
    limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
    /// Located `camerata-gateway` binary, used to wire each CLI child's own gated gateway.
    gateway_bin: PathBuf,
    /// The orchestrator's active rule subset; every child is born under the SAME subset
    /// (so the child's session rules + the gate evaluation match the gateway's `child_role`).
    rule_subset: Vec<RuleId>,
    /// Stable per-run session id (OpenRouter sticky routing / KV-cache warmth). Optional.
    run_session_id: Option<String>,
    /// LIFECYCLE-10: the run's OWN gate-events sink, threaded per-spawn into each delegate
    /// child's gateway mcp-config env (never the shared parent process env). `None` = no
    /// live gate-events capture for children.
    gate_events_file: Option<PathBuf>,
    /// The compliance-safety gate: the PARENT run's project backend setting, inherited by
    /// every delegated/fanned-out child (a child never gets its own, independent backend
    /// choice — same principle as `policy` above for the OpenRouter safety policy). See
    /// `docs/design/2026-09-22_per-project-backend.md`.
    backend: crate::llm::ProjectBackend,
    /// The run's shared read log, read folders and governance trail, handed to every child.
    controls: DriverControls,
}

impl ServerChildDriverFactory {
    /// Build the factory with the provider-dispatch context the children need.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        registry: crate::model_registry::ModelRegistry,
        policy: crate::provider_policy::ProviderPolicy,
        creds: Arc<dyn crate::credentials::CredentialStore>,
        limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
        gateway_bin: PathBuf,
        rule_subset: Vec<RuleId>,
        run_session_id: Option<String>,
        gate_events_file: Option<PathBuf>,
        backend: crate::llm::ProjectBackend,
    ) -> Self {
        Self {
            registry,
            policy,
            creds,
            limiter,
            gateway_bin,
            rule_subset,
            run_session_id,
            gate_events_file,
            backend,
            controls: DriverControls::without_a_run(),
        }
    }

    /// Give every child the run's [`DriverControls`] (builder form): a child's reads then land in
    /// the parent run's read log and governance trail.
    pub fn with_controls(mut self, controls: DriverControls) -> Self {
        self.controls = controls;
        self
    }
}

/// A child driver that keeps its gated CLI session alive.
///
/// [`build_agent_driver`]'s CLI path needs a per-child gated session (rules + mcp-config)
/// on disk; that session lives in a [`tempfile::TempDir`] that must outlive the driver. We
/// wrap the inner `Arc<dyn AgentDriver>` together with the [`camerata_agent::SessionSpawn`]
/// so the `_dir` TempDir is dropped (and cleaned up) only when this child driver is. For
/// API children the spawn is still held (harmless) so the one wrapper type covers both.
struct SessionBoundChildDriver {
    inner: Arc<dyn AgentDriver>,
    // Held purely for its RAII `_dir`: dropping this removes the child's session dir.
    _session: camerata_agent::SessionSpawn,
}

#[async_trait]
impl AgentDriver for SessionBoundChildDriver {
    async fn run(&self, role: &Role, task: &str) -> anyhow::Result<AgentOutcome> {
        self.inner.run(role, task).await
    }
}

impl camerata_gateway::delegate::ChildDriverFactory for ServerChildDriverFactory {
    fn build_child(
        &self,
        model: &str,
        worktree: &Path,
        read_dirs: &[PathBuf],
    ) -> std::io::Result<Box<dyn AgentDriver>> {
        // The child runs under the orchestrator's own rule subset, jailed to `worktree`.
        // The name is provenance only; the tool surface is decided by orchestrator=false.
        let child_role = Role {
            name: "delegate-child".to_string(),
            rule_subset: self.rule_subset.clone(),
            allowed_paths: vec![worktree.display().to_string()],
        };

        // Build the gated, NON-orchestrator CLI session (rules + mcp-config WITHOUT the
        // delegate env). Even when the model resolves to the API provider we still create
        // this so the wrapper holds a uniform RAII handle; `build_agent_driver`'s API path
        // ignores the mcp-config path. `prepare_session` jails writes to `worktree`.
        let spawn = camerata_agent::prepare_session(
            &self.gateway_bin,
            &child_role,
            Some(worktree),
            read_dirs,
            self.gate_events_file.as_deref(),
        )
        .map_err(|e| std::io::Error::other(format!("prepare child session: {e}")))?;
        let mcp_config_path = spawn.mcp_config.display().to_string();

        // Route the model to its OWN provider; build a WORKER (orchestrator = false),
        // jailed to `worktree`, under the orchestrator's rule subset.
        let child_controls = child_controls_from(&self.controls);
        let inner = build_agent_driver_with(
            model,
            &self.registry,
            &self.policy,
            self.creds.as_ref(),
            &mcp_config_path,
            self.rule_subset.clone(),
            Some(worktree.to_path_buf()),
            false, // depth-1 worker: NEVER an orchestrator
            self.limiter.clone(),
            self.run_session_id.as_deref(),
            false, // workers do not self-escalate (the governed dev-implement agent does)
            None,  // child driver: heartbeat is owned by the parent run's supervised path
            // Governance: a child's trail comes from the run's `DriverControls` (applied below),
            // so its reads and writes are recorded under the parent run's id.
            None,
            // Children inherit the parent run's project backend setting.
            self.backend,
            // And the parent run's read log, read folders and governance trail.
            &child_controls,
        )
        .map_err(|e| std::io::Error::other(format!("build child driver for `{model}`: {e}")))?;

        Ok(Box::new(SessionBoundChildDriver {
            inner,
            _session: spawn,
        }))
    }
}

// ─── per-model LEAD/orchestrator driver factory (provider coupling) ─────────────

/// Server-side [`camerata_fleet::orchestrator::OrchestratorDriverFactory`] that builds the
/// LEAD/orchestrator stage on the STRONGEST model's OWN provider.
///
/// This is the orchestrator analogue of [`ServerChildDriverFactory`]: where that seam fixes
/// per-model provider coupling for delegated/fanned-out CHILDREN, this one fixes it for the
/// LEAD itself. The fleet's tiered build calls [`Self::build_lead`] for the single lead
/// stage; this routes the strongest model to its provider:
///
/// - **Claude strongest** (`claude` provider): a [`camerata_agent::ClaudeCliDriver`] in
///   orchestrator mode, using the lead session's orchestrator mcp-config (delegate ON, the
///   per-tier models, depth=0, the worktree jail). Identical to the current CLI path.
/// - **OpenRouter strongest** (`openrouter` provider): an [`ApiAgentDriver`] with
///   `as_orchestrator(true)` + [`ApiAgentDriver::with_orchestrator_config`], where the
///   attached [`camerata_gateway::delegate::OrchestratorConfig`] carries a
///   [`ServerChildDriverFactory`]. So the native lead's `delegate`/`fan_out` resolve each
///   child per-model + gated, through the SAME gated `run_delegated`/`run_fan_out`
///   primitives.
///
/// # Gate contract (held for BOTH provider paths)
///
/// - The lead is the ONLY stage this factory is ever called for, so only the lead can carry
///   `delegate`/`fan_out`. The factory NEVER builds a non-lead/worker driver in orchestrator
///   mode.
/// - The native lead's children are built by the embedded [`ServerChildDriverFactory`],
///   which makes every child gated_write-only, worktree-jailed, depth-1, non-orchestrator —
///   the exact same contract as the CLI delegate path. The depth guard (`depth=0`,
///   `max_depth=1`) lives in the gated primitive; this factory only supplies the config.
pub struct ServerOrchestratorDriverFactory {
    registry: crate::model_registry::ModelRegistry,
    /// The OpenRouter provider-safety policy (see `crate::provider_policy`) the lead —
    /// and every child the embedded [`ServerChildDriverFactory`] builds — inherits.
    policy: crate::provider_policy::ProviderPolicy,
    creds: Arc<dyn crate::credentials::CredentialStore>,
    limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
    /// Located `camerata-gateway` binary (each native child wires its own gated gateway).
    gateway_bin: PathBuf,
    /// Stable per-run session id (OpenRouter sticky routing / KV-cache warmth). Optional.
    run_session_id: Option<String>,
    /// LIFECYCLE-10: the run's OWN gate-events sink, threaded per-spawn into the lead's and
    /// its delegate children's gateway mcp-config env (never the shared parent process env).
    gate_events_file: Option<PathBuf>,
    /// The compliance-safety gate: this run's project backend setting, applied to the lead's
    /// own claude-provider routing AND inherited by every embedded
    /// [`ServerChildDriverFactory`] this builds for delegated/fanned-out children. See
    /// `docs/design/2026-09-22_per-project-backend.md`.
    backend: crate::llm::ProjectBackend,
    /// The run's shared read log, read folders and governance trail: applied to the lead and
    /// handed to every child its embedded [`ServerChildDriverFactory`] builds.
    controls: DriverControls,
}

impl ServerOrchestratorDriverFactory {
    /// Build the factory with the provider-dispatch context the lead (and its children) need.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        registry: crate::model_registry::ModelRegistry,
        policy: crate::provider_policy::ProviderPolicy,
        creds: Arc<dyn crate::credentials::CredentialStore>,
        limiter: Arc<crate::rate_limit::ProviderRateLimiter>,
        gateway_bin: PathBuf,
        run_session_id: Option<String>,
        gate_events_file: Option<PathBuf>,
        backend: crate::llm::ProjectBackend,
    ) -> Self {
        Self {
            registry,
            policy,
            creds,
            limiter,
            gateway_bin,
            run_session_id,
            gate_events_file,
            backend,
            controls: DriverControls::without_a_run(),
        }
    }

    /// Give the lead and every child the run's [`DriverControls`] (builder form).
    pub fn with_controls(mut self, controls: DriverControls) -> Self {
        self.controls = controls;
        self
    }

    /// The factory the lead's delegate/fan_out children are built by: the same provider context
    /// as the lead, under `rule_subset`, and the run's own [`DriverControls`], so a child shares
    /// the lead's read log, spend meter and governance trail.
    fn child_factory(&self, rule_subset: Vec<RuleId>) -> ServerChildDriverFactory {
        ServerChildDriverFactory::new(
            self.registry.clone(),
            self.policy.clone(),
            self.creds.clone(),
            self.limiter.clone(),
            self.gateway_bin.clone(),
            rule_subset,
            self.run_session_id.clone(),
            self.gate_events_file.clone(),
            self.backend,
        )
        .with_controls(self.controls.clone())
    }

    /// Resolve a model id's provider, defaulting to `"claude"` for unknown ids (mirrors
    /// [`build_agent_driver`]).
    fn provider_of(&self, model_id: &str) -> String {
        self.registry
            .all_entries()
            .into_iter()
            .find(|e| e.id == model_id)
            .map(|e| e.provider)
            .unwrap_or_else(|| "claude".to_string())
    }

    /// Build the per-tier [`camerata_gateway::delegate::DelegateModels`] the native lead's
    /// delegate/fan_out children resolve through. Mirrors the CLI path's
    /// [`camerata_fleet::orchestrator::delegate_models_json`] vision gating: the vision key is
    /// populated ONLY when the band is enabled AND a non-empty primary model exists.
    fn delegate_models(
        tier_map: &camerata_fleet::tier::TierMap,
        vision_enabled: bool,
    ) -> camerata_gateway::delegate::DelegateModels {
        use camerata_fleet::tier::CapabilityBand;
        let vision = if vision_enabled {
            tier_map
                .vision
                .first()
                .filter(|m| !m.trim().is_empty())
                .cloned()
                .unwrap_or_default()
        } else {
            String::new()
        };
        camerata_gateway::delegate::DelegateModels {
            fast: tier_map.model_for(CapabilityBand::Fast).to_string(),
            balanced: tier_map.model_for(CapabilityBand::Balanced).to_string(),
            strongest: tier_map.model_for(CapabilityBand::Strongest).to_string(),
            vision,
        }
    }
}

impl camerata_fleet::orchestrator::OrchestratorDriverFactory for ServerOrchestratorDriverFactory {
    fn build_lead(
        &self,
        ctx: &camerata_fleet::orchestrator::LeadBuildContext<'_>,
    ) -> anyhow::Result<Box<dyn AgentDriver>> {
        match self.provider_of(ctx.strongest_model).as_str() {
            "openrouter" => {
                // Native orchestrator: an ApiAgentDriver in orchestrator mode whose
                // delegate/fan_out resolve children per-model + gated via a
                // ServerChildDriverFactory. The lead runs under the SAME rule subset its
                // children inherit (the orchestrator session's role subset).
                let rule_subset = ctx.session.role_rule_subset.clone();

                let key = crate::credentials::openrouter_api_key(self.creds.as_ref()).ok_or_else(
                    || {
                        anyhow::anyhow!(
                            "lead model `{}` is an OpenRouter model but no OpenRouter API key is \
                             configured; add it in the app (Settings, Credentials) or set \
                             OPENROUTER_API_KEY before using this model",
                            ctx.strongest_model
                        )
                    },
                )?;

                let mut or_completer = crate::llm::OpenRouterCompleter::for_agent(
                    key,
                    self.limiter.clone(),
                    self.policy.clone(),
                    self.registry.clone(),
                );
                if let Some(sid) = self.run_session_id.as_deref() {
                    or_completer = or_completer.with_session_id(sid);
                }
                let completer = Arc::new(or_completer);

                let child_factory = self.child_factory(rule_subset.clone());

                let orch_config = camerata_gateway::delegate::OrchestratorConfig {
                    models: Self::delegate_models(ctx.tier_map, ctx.vision_enabled),
                    worktree_root: ctx.worktree.to_path_buf(),
                    gateway_bin: self.gateway_bin.clone(),
                    depth: 0,
                    max_depth: 1,
                    child_driver_factory: Some(Arc::new(child_factory)),
                };

                let driver =
                    ApiAgentDriver::new(completer, ctx.strongest_model, ctx.worktree.to_path_buf())
                        .with_rule_subset(rule_subset)
                        // ORCHESTRATOR-ONLY: only the lead is ever built here.
                        .as_orchestrator(true)
                        .with_orchestrator_config(orch_config);
                let driver = apply_controls(driver, &lead_controls(&self.controls));
                Ok(Box::new(driver))
            }
            // "claude" or any unrecognised provider: the Anthropic Messages API native
            // orchestrator when the resolution says `Api`, else the CLI orchestrator path.
            // Either way the lead is the ONLY stage this factory builds, so only the lead can
            // carry delegate/fan_out; its children are built per-model + gated by the embedded
            // ServerChildDriverFactory.
            //
            // The compliance-safety gate (`docs/design/2026-09-22_per-project-backend.md`):
            // resolved from THIS run's project backend setting BEFORE any driver is built.
            // `Blocked` refuses to build the lead at all (propagates as `Err`, so the run
            // never starts).
            _ => {
                let key = resolve_claude_backend(self.creds.as_ref(), self.backend)?;
                if let Some(key) = key {
                    // Native Anthropic-shape orchestrator. Mirrors the OpenRouter arm: a
                    // ServerChildDriverFactory resolves each delegate/fan_out child to ITS
                    // model's provider (CLI / Anthropic API / OpenRouter), gated.
                    let rule_subset = ctx.session.role_rule_subset.clone();

                    let child_factory = self.child_factory(rule_subset.clone());

                    let orch_config = camerata_gateway::delegate::OrchestratorConfig {
                        models: Self::delegate_models(ctx.tier_map, ctx.vision_enabled),
                        worktree_root: ctx.worktree.to_path_buf(),
                        gateway_bin: self.gateway_bin.clone(),
                        depth: 0,
                        max_depth: 1,
                        child_driver_factory: Some(Arc::new(child_factory)),
                    };

                    let driver = ApiAgentDriver::new(
                        Arc::new(AnthropicNoopCompleter),
                        ctx.strongest_model,
                        ctx.worktree.to_path_buf(),
                    )
                    .with_rule_subset(rule_subset)
                    .with_shape(ApiShape::Anthropic)
                    .with_anthropic_api_key(key)
                    // ORCHESTRATOR-ONLY: only the lead is ever built here.
                    .as_orchestrator(true)
                    .with_orchestrator_config(orch_config);
                    let driver = apply_controls(driver, &lead_controls(&self.controls));
                    return Ok(Box::new(driver));
                }

                let mut cli_driver = camerata_agent::ClaudeCliDriver::new(
                    ctx.session.mcp_config.display().to_string(),
                )
                .with_worktree(ctx.worktree)
                // ORCHESTRATOR-ONLY: delegate/fan_out in --allowedTools, delegate
                // env in the session mcp-config (delegate ON).
                .as_orchestrator(true);
                if !ctx.strongest_model.trim().is_empty() {
                    cli_driver = cli_driver.with_model(ctx.strongest_model);
                }
                if let Some(cb) = ctx.on_activity.clone() {
                    cli_driver = cli_driver.with_on_activity(cb);
                }
                // The run's CLI turns and CLI time (#673).
                let cli_driver = cli_driver.with_agent_limits(self.controls.agent_limits());
                #[cfg(test)]
                built_spy::record_cli(&cli_driver, &lead_controls(&self.controls));
                Ok(Box::new(cli_driver))
            }
        }
    }
}

#[cfg(test)]
mod part_a_tests;
#[cfg(test)]
mod part_b_tests;

#[cfg(test)]
mod agent_turns_tests;
#[cfg(test)]
mod built_spy;
#[cfg(test)]
mod five_six_tests;
#[cfg(test)]
mod greenfield_controls_tests;
#[cfg(test)]
mod key_context_tests;
#[cfg(test)]
mod model_input_tests;
#[cfg(test)]
mod read_jail_tests;
#[cfg(test)]
mod read_log_tests;
#[cfg(test)]
mod spend_limit_tests;
#[cfg(test)]
mod system_prompt_tests;
#[cfg(test)]
mod tool_list_tests;
#[cfg(test)]
mod truncate_tests;
#[cfg(test)]
mod write_jail_tests;
