//! Model registry: discovery, caching, and the enriched `/api/models/registry` endpoint.
//!
//! Two sources:
//!
//! 1. **Claude (subscription/CLI)** — a curated static list (`CLAUDE_REGISTRY_MODELS`). The
//!    Claude Code CLI has no list-models API, so the list is data, not discovered. Each entry
//!    carries a `weight` (relative subscription-quota cost: Opus heavy, Sonnet mid, Haiku light)
//!    used by the profile cascade.
//!
//! 2. **OpenRouter (API)** — `GET /api/v1/models` → parse free/tool-use/context/coding and
//!    cache the result. Refreshed on demand via `POST /api/models/registry/refresh`. Requires
//!    the `openrouter_api_key` credential (from the OS keychain). Returns an empty list (not an
//!    error) when the key is not set, so the UI degrades gracefully.
//!
//! The registry is **app-wide** (one shared `ModelRegistry` in `AppState`). The UI populates
//! model selectors from this registry, grouped by provider, with badges (FREE · tool-use ✓/✗ ·
//! context). Adding a provider = adding a registry source here; no other code needs to change.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::Deserialize;

use crate::credentials::CredentialStore;
use crate::provider_policy::SafeProviders;

// ── Registry entry (the unified shape) ───────────────────────────────────────
//
// `RegistryEntry`, `RegistryEntryStatic` (+ its impl), `RegistryResp`, and `RefreshResp`
// were relocated to `camerata_api_types::model_registry` (Phase A of the DTO
// extraction) — pure wire shapes with no dependency on `ModelRegistry` / the OpenRouter
// fetch types below. Re-exported so every existing `crate::model_registry::X` call site
// keeps resolving unchanged.
pub use camerata_api_types::model_registry::{
    AnthropicRefreshResp, DisabledThinking, EffortPolicy, LongPromptTier, RefreshResp,
    RegistryEntry, RegistryEntryStatic, RegistryResp, RequestShapeSpec,
};

// ── Static Claude catalog ────────────────────────────────────────────────────

/// The oldest Claude Code that accepts a model on the cli backend, as (major, minor, patch).
/// Claude Code refuses a model it predates ("does not support this model; version X or newer is
/// required"), so the cli pre-flight ([`crate::claude_version`]) checks this table before any
/// model call. A model not listed has no known minimum. Add a line when a model ships that needs
/// a newer Claude Code.
pub const CLAUDE_CODE_MIN_VERSIONS: &[(&str, (u32, u32, u32))] = &[
    ("claude-fable-5-2", (2, 1, 290)),
    // code.claude.com, model configuration, read 2026-12-22.
    ("claude-opus-5-6", (2, 1, 354)),
    ("claude-sonnet-5-6", (2, 1, 354)),
];

/// The models whose `claude` command names its effort (`--effort`), so a cli call runs at the
/// same effort as an API call of the same stage instead of at Claude Code's own default
/// (`medium` for both). A model not listed gets no `--effort`, as before (#1613).
pub const CLI_EXPLICIT_EFFORT_MODELS: &[&str] = &["claude-opus-5-6", "claude-sonnet-5-6"];

/// Whether a cli call of `model` names its effort ([`CLI_EXPLICIT_EFFORT_MODELS`]).
pub fn cli_names_effort(model: &str) -> bool {
    let model = model.trim();
    let base = registry_entry_for(model).map_or(model, |e| e.id);
    CLI_EXPLICIT_EFFORT_MODELS.contains(&base)
}

/// The minimum Claude Code version for `model` on the cli backend, when one is known.
pub fn min_claude_code_version(model: &str) -> Option<(u32, u32, u32)> {
    let model = model.trim();
    // The same resolution as the catalog lookup, so a dated snapshot id names its base model.
    let base = registry_entry_for(model).map_or(model, |e| e.id);
    CLAUDE_CODE_MIN_VERSIONS
        .iter()
        .find(|(id, _)| *id == base)
        .map(|(_, v)| *v)
}

/// The curated static list of Claude (subscription-CLI) models.
///
/// No list-models API exists for the Claude Code CLI, so this is data. Trivial to update
/// when new models ship. Weights are relative subscription-quota cost: Haiku=1, Sonnet=3,
/// Opus=10, Fable=15 (the priciest, most-capable tier — an option, never the default). A
/// newer model in a tier is weighted by its list price relative to its predecessor (Opus 5.5
/// is $4/$20 against Opus 5's $5/$25, so 8 against 10).
///
/// Prices, contexts and max-output are from Anthropic's first-party model reference dated
/// 2026-10-06 (USD per million tokens). Cache writes are 1.25x input (5 minute) / 2x input
/// (1 hour); the Batch API is 0.5x input and output; neither is stored per entry. The
/// entries also carry the Messages-API request shape each model accepts
/// ([`RequestShapeSpec`], consumed by [`conform_messages_body`]) and the per-model cache-read
/// price / long-prompt tier (consumed via [`rates_for`]).
pub const CLAUDE_REGISTRY_MODELS: &[RegistryEntryStatic] = &[
    RegistryEntryStatic {
        display: "Fable 5.2",
        id: "claude-fable-5-2",
        context: 1_000_000,
        max_output: 128_000,
        // 5.1's 15 scaled by list price ($8 against $10), as the doc above describes.
        weight: 12,
        price_in: 8.0,
        price_out: 40.0,
        // 0.025x input, as on 5.1.
        cache_read_price: Some(0.20),
        long_prompt: None,
        // Same request shape as Fable 5.1: rejects thinking, sampling params, prefill AND
        // forced tool_choice; the effort default is already the high we want.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: true,
            effort: EffortPolicy::Omit,
        },
    },
    RegistryEntryStatic {
        display: "Fable 5.1",
        id: "claude-fable-5-1",
        context: 1_000_000,
        max_output: 128_000,
        weight: 15,
        price_in: 10.0,
        price_out: 50.0,
        // 0.025x input, not the usual 0.1x.
        cache_read_price: Some(0.25),
        long_prompt: None,
        // Rejects thinking, sampling params, prefill AND forced tool_choice; the effort
        // default is already the high we want.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: true,
            effort: EffortPolicy::Omit,
        },
    },
    RegistryEntryStatic {
        display: "Fable 5",
        id: "claude-fable-5",
        context: 1_000_000,
        max_output: 128_000,
        weight: 15,
        // Anthropic list price: $10 / $50 per million tokens (input / output). This is the
        // priciest, most-capable tier — an OPTION, never the default (see
        // `camerata_api_types::project::DEFAULT_MODEL`, which stays `claude-sonnet-5-5`).
        price_in: 10.0,
        price_out: 50.0,
        cache_read_price: None,
        long_prompt: None,
        // Rejects budget thinking, sampling params, prefill and `thinking: disabled`. Accepts
        // forced tool_choice (the 400 on it is new in Fable 5.1).
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: false,
            effort: EffortPolicy::Omit,
        },
    },
    // Opus 5.6 and Sonnet 5.6: prices, context, output limit and request shape from
    // platform.claude.com (pricing, models overview, both model pages and migration guides),
    // read 2026-12-22. Weights are those of the 5.5 sibling, whose list price is the same.
    RegistryEntryStatic {
        display: "Opus 5.6",
        id: "claude-opus-5-6",
        context: 1_000_000,
        max_output: 128_000,
        weight: 8,
        price_in: 4.0,
        price_out: 20.0,
        // 0.05x input.
        cache_read_price: Some(0.20),
        long_prompt: None,
        // No thinking off (disabled, between_tools and budgets are all 400), no forced tool
        // use, no sampling params. Defaults to `medium` effort, so `high` is asked for.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: true,
            effort: EffortPolicy::SetHigh,
        },
    },
    RegistryEntryStatic {
        display: "Opus 5.5",
        id: "claude-opus-5-5",
        context: 1_000_000,
        max_output: 128_000,
        weight: 8,
        price_in: 4.0,
        price_out: 20.0,
        // 0.05x input, not the usual 0.1x.
        cache_read_price: Some(0.20),
        long_prompt: None,
        // Defaults to `medium` effort, so every call must ask for `high` explicitly.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: true,
            effort: EffortPolicy::SetHigh,
        },
    },
    RegistryEntryStatic {
        display: "Opus 5",
        id: "claude-opus-5",
        context: 1_000_000,
        max_output: 128_000,
        weight: 10,
        // Anthropic list price: $5 / $25 per million tokens (input / output).
        price_in: 5.0,
        price_out: 25.0,
        cache_read_price: None,
        long_prompt: None,
        // Rejects budget thinking, sampling params and prefill; accepts `thinking: disabled`
        // only at effort high or below; accepts forced tool_choice.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::RejectedAboveHigh,
            no_forced_tool_choice: false,
            effort: EffortPolicy::Omit,
        },
    },
    RegistryEntryStatic {
        display: "Sonnet 5.6",
        id: "claude-sonnet-5-6",
        context: 1_000_000,
        max_output: 128_000,
        weight: 3,
        price_in: 2.0,
        price_out: 10.0,
        // 0.05x input, half of Sonnet 5.5's.
        cache_read_price: Some(0.10),
        long_prompt: None,
        // As Opus 5.6. Its default is `medium` where Sonnet 5.5's is `high`.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: true,
            effort: EffortPolicy::SetHigh,
        },
    },
    RegistryEntryStatic {
        display: "Sonnet 5.5",
        id: "claude-sonnet-5-5",
        context: 1_000_000,
        max_output: 128_000,
        weight: 3,
        price_in: 2.0,
        price_out: 10.0,
        // 0.1x input (the default ratio), stated explicitly because the reference lists it.
        cache_read_price: Some(0.20),
        long_prompt: None,
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Rejected,
            no_forced_tool_choice: true,
            effort: EffortPolicy::Omit,
        },
    },
    RegistryEntryStatic {
        display: "Sonnet 5",
        id: "claude-sonnet-5",
        context: 1_000_000,
        max_output: 128_000,
        weight: 3,
        // Anthropic list price: $2 / $10 per million tokens (input / output).
        price_in: 2.0,
        price_out: 10.0,
        cache_read_price: None,
        long_prompt: None,
        // Rejects budget thinking, sampling params and prefill; accepts `thinking: disabled`
        // and forced tool_choice.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::Accepted,
            no_forced_tool_choice: false,
            effort: EffortPolicy::Omit,
        },
    },
    RegistryEntryStatic {
        display: "Haiku 5.5",
        id: "claude-haiku-5-5",
        context: 1_000_000,
        max_output: 128_000,
        weight: 1,
        // $0.10 / $0.50 for prompts up to 100K tokens; $0.50 / $2.50 beyond (whole request).
        price_in: 0.10,
        price_out: 0.50,
        cache_read_price: None,
        long_prompt: Some(LongPromptTier {
            above_prompt_tokens: 100_000,
            price_in: 0.50,
            price_out: 2.50,
        }),
        // Defaults to `medium` effort; forced tool_choice is still accepted.
        shape: RequestShapeSpec {
            strict_params: true,
            disabled_thinking: DisabledThinking::RejectedAboveHigh,
            no_forced_tool_choice: false,
            effort: EffortPolicy::SetHigh,
        },
    },
    RegistryEntryStatic {
        display: "Haiku 4.5",
        id: "claude-haiku-4-5-20251001",
        context: 200_000,
        max_output: 0,
        weight: 1,
        // Anthropic list price: $1 / $5 per million tokens (input / output).
        price_in: 1.0,
        price_out: 5.0,
        cache_read_price: None,
        long_prompt: None,
        shape: RequestShapeSpec::LEGACY,
    },
];

// ── Per-model rates and request shape (pure functions over the catalog) ──────────

/// Find a model's catalog entry. Exact id first; otherwise a dated alias
/// (`<id>-YYYYMMDD`) resolves to its undated base id, and an undated id resolves to the one
/// dated catalog entry that extends it (`claude-haiku-4-5` -> `claude-haiku-4-5-20251001`),
/// so a pinned snapshot or an alias (as `/v1/models` reports them) is priced and shaped like
/// the model it names. `None` for an id the catalog does not know.
pub fn registry_entry_for(model_id: &str) -> Option<&'static RegistryEntryStatic> {
    fn dated(id: &str) -> Option<&str> {
        let (base, suffix) = id.rsplit_once('-')?;
        (suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_digit())).then_some(base)
    }
    if let Some(e) = CLAUDE_REGISTRY_MODELS.iter().find(|m| m.id == model_id) {
        return Some(e);
    }
    if let Some(base) = dated(model_id) {
        return CLAUDE_REGISTRY_MODELS.iter().find(|m| m.id == base);
    }
    CLAUDE_REGISTRY_MODELS
        .iter()
        .find(|m| dated(m.id) == Some(model_id))
}

/// Per-token USD rates for one request, resolved for a model and the request's prompt size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModelRates {
    pub input: f64,
    pub output: f64,
    pub cache_read: f64,
    /// 5-minute cache write (1.25x input).
    pub cache_write_5m: f64,
    /// 1-hour cache write (2x input).
    pub cache_write_1h: f64,
}

/// The per-token rates (USD per TOKEN, not per million) for `model_id` on a request whose
/// prompt is `prompt_tokens` long (input + cache read + cache write, i.e. everything the
/// model read). Applies the model's own cache-read price (else 0.1x input) and, for a model
/// with a long-prompt tier, the higher rates once the prompt is ABOVE the tier threshold
/// (the whole request is billed at the higher rates). `None` for a model not in the catalog.
///
/// The Batch API discount (0.5x input and output) is NOT applied here: the caller knows
/// whether a request went through a batch.
pub fn rates_for(model_id: &str, prompt_tokens: u64) -> Option<ModelRates> {
    let e = registry_entry_for(model_id)?;
    let (price_in, price_out) = match e.long_prompt {
        Some(t) if prompt_tokens > t.above_prompt_tokens => (t.price_in, t.price_out),
        _ => (e.price_in, e.price_out),
    };
    let cache_read = e
        .cache_read_price
        .unwrap_or(price_in * crate::llm::CACHE_READ_MULT);
    let per_token = |per_million: f64| per_million / 1_000_000.0;
    Some(ModelRates {
        input: per_token(price_in),
        output: per_token(price_out),
        cache_read: per_token(cache_read),
        cache_write_5m: per_token(price_in * crate::llm::CACHE_WRITE_5M_MULT),
        cache_write_1h: per_token(price_in * crate::llm::CACHE_WRITE_1H_MULT),
    })
}

/// The shape assumed for a model id the catalog does not know: a model newer than this table
/// is presumed to be at least as strict as the newest ones, so strip what could 400 and add
/// nothing (no effort: we cannot know its default).
const UNKNOWN_MODEL_SHAPE: RequestShapeSpec = RequestShapeSpec {
    strict_params: true,
    disabled_thinking: DisabledThinking::Rejected,
    no_forced_tool_choice: false,
    effort: EffortPolicy::Omit,
};

/// Whether `model_id` accepts sampling parameters (`temperature`, `top_p`, `top_k`): false for
/// a strict model and for an id the catalog does not know (presumed strict, like
/// [`UNKNOWN_MODEL_SHAPE`]). Callers that WANT a temperature ask this first, so they never send
/// a field [`conform_messages_body`] would have to strip.
pub fn accepts_sampling_params(model_id: &str) -> bool {
    !registry_entry_for(model_id)
        .map_or(UNKNOWN_MODEL_SHAPE, |e| e.shape)
        .strict_params
}

/// Whether `model_id` accepts `output_config.effort`: every model of the 5.x line (strict
/// request shape) does; the older Haiku in the catalog and an id the catalog does not know do
/// not get one (a field the API answers with HTTP 400 is worse than a default effort). Callers
/// that choose an effort per stage ([`crate::llm::LlmRequest::with_effort`]) can set it for any
/// model; the request body carries it only where this is true.
pub fn accepts_effort(model_id: &str) -> bool {
    registry_entry_for(model_id)
        .is_some_and(|e| e.shape.strict_params || e.shape.effort != EffortPolicy::Omit)
}

/// Whether `model_id` accepts structured output (`output_config.format` with a JSON Schema):
/// every Claude model of the catalog does (the 5.x line and Haiku 4.5; the API's structured
/// outputs page lists them all and says the grammar applies to the final answer only, so it
/// works with streaming, adaptive thinking, effort and the Batches API). An id the catalog
/// does not know is presumed not to: a field the API answers with HTTP 400 costs a whole call,
/// and the tolerant parser is the fallback.
pub fn accepts_structured_output(model_id: &str) -> bool {
    registry_entry_for(model_id).is_some()
}

/// The most output tokens one reply of `model_id` may carry (the registry's `max_output`), or
/// `None` for a model the catalog does not know or lists without a figure. A request's
/// `max_tokens` is clamped to this so a runaway guard never asks for more than the model can
/// write.
pub fn max_output_for(model_id: &str) -> Option<u32> {
    registry_entry_for(model_id)
        .map(|e| e.max_output)
        .filter(|n| *n > 0)
}

/// The context window of `model_id` in tokens (the registry's `context`), or `None` for a model
/// the catalog does not know or lists without a figure. The size checks of a prompt compare
/// against this.
pub fn context_window_for(model_id: &str) -> Option<u64> {
    registry_entry_for(model_id)
        .map(|e| e.context)
        .filter(|n| *n > 0)
}

/// THE one place a Messages-API request body is made valid for its model. Every Anthropic
/// `/v1/messages`, batch `params` and `count_tokens` body is passed through this just before
/// it is sent; no call site tests a model id itself.
///
/// Driven by the model's catalog [`RequestShapeSpec`] (an unknown id gets
/// [`UNKNOWN_MODEL_SHAPE`]). Removes what the API answers with HTTP 400:
/// - `thinking: {type:"enabled", budget_tokens}`, `temperature`, `top_p`, `top_k` and a
///   trailing assistant message (prefill), where `strict_params`;
/// - `thinking: {type:"disabled"}`, where the model rejects it (at any effort, or only above
///   `high`, per [`DisabledThinking`]);
/// - a forced `tool_choice` (`any` / `tool`), replaced by `{type:"auto"}`, where
///   `no_forced_tool_choice`.
///
/// Where the model's default effort is `medium`, sets `output_config.effort = "high"` unless
/// the caller already chose one (merging into any existing `output_config`). Idempotent.
/// Logs one `tracing` warning per (model, what was stripped) per process when it removes
/// something a caller sent, since that means a call site is building a shape this model
/// cannot take.
pub fn conform_messages_body(model_id: &str, body: &mut serde_json::Value) {
    let shape = registry_entry_for(model_id).map_or(UNKNOWN_MODEL_SHAPE, |e| e.shape);
    let Some(obj) = body.as_object_mut() else {
        return;
    };
    let mut stripped: Vec<&'static str> = Vec::new();

    // Effort first: the disabled-thinking rule below depends on it.
    if shape.effort == EffortPolicy::SetHigh {
        let cfg = obj
            .entry("output_config")
            .or_insert_with(|| serde_json::json!({}));
        // Only the API's implicit default is replaced; an effort the caller chose stays.
        if let Some(c) = cfg.as_object_mut() {
            c.entry("effort")
                .or_insert_with(|| serde_json::json!("high"));
        }
    }

    if let Some(ty) = obj
        .get("thinking")
        .map(|t| t.get("type").and_then(|t| t.as_str()).map(str::to_owned))
    {
        let remove = match ty.as_deref() {
            Some("disabled") => match shape.disabled_thinking {
                DisabledThinking::Accepted => false,
                DisabledThinking::Rejected => true,
                DisabledThinking::RejectedAboveHigh => {
                    let effort = obj
                        .get("output_config")
                        .and_then(|c| c.get("effort"))
                        .and_then(|e| e.as_str());
                    !matches!(effort, None | Some("low" | "medium" | "high"))
                }
            },
            Some("adaptive") => false,
            // `enabled` + `budget_tokens`, or a type this table has never heard of.
            _ => shape.strict_params,
        };
        if remove {
            obj.remove("thinking");
            stripped.push("thinking");
        }
    }
    if shape.strict_params {
        for key in ["temperature", "top_p", "top_k"] {
            if obj.remove(key).is_some() {
                stripped.push(key);
            }
        }
        if let Some(msgs) = obj.get_mut("messages").and_then(|m| m.as_array_mut()) {
            if msgs.last().and_then(|m| m["role"].as_str()) == Some("assistant") {
                msgs.pop();
                stripped.push("assistant prefill");
            }
        }
    }
    if shape.no_forced_tool_choice {
        let forced = obj.get("tool_choice").is_some_and(|tc| {
            matches!(
                tc.get("type").and_then(|t| t.as_str()),
                Some("any" | "tool")
            )
        });
        if forced {
            obj.insert("tool_choice".into(), serde_json::json!({"type": "auto"}));
            stripped.push("forced tool_choice");
        }
    }

    if !stripped.is_empty() {
        let _ = warn_stripped_once(model_id, &stripped);
    }
}

/// Emit the "a caller sent something this model rejects" warning once per (model, fields).
/// Returns whether this call was the first for that key (and so emitted it).
fn warn_stripped_once(model_id: &str, stripped: &[&'static str]) -> bool {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static SEEN: OnceLock<Mutex<HashSet<String>>> = OnceLock::new();
    let key = format!("{model_id}/{}", stripped.join(","));
    let first = SEEN
        .get_or_init(|| Mutex::new(HashSet::new()))
        .lock()
        .map(|mut seen| seen.insert(key))
        .unwrap_or(false);
    if first {
        tracing::warn!(
            model = model_id,
            stripped = ?stripped,
            "request carried fields this model rejects; removed before sending"
        );
    }
    first
}

/// Heuristic: does this model support prompt caching?
///
/// Returns `true` for:
/// - Any `claude`-provider model (all support caching).
/// - OpenRouter models whose id indicates the deepseek, google/gemini, or anthropic family
///   (these providers offer cache-compatible APIs via OpenRouter).
pub fn caching_heuristic(provider: &str, id: &str) -> bool {
    if provider == "claude" {
        return true;
    }
    // For OpenRouter, check the id prefix for supported families.
    let id_lower = id.to_lowercase();
    id_lower.starts_with("deepseek/")
        || id_lower.starts_with("google/")
        || id_lower.starts_with("anthropic/")
}

/// Build the static Claude portion of the registry.
pub fn claude_entries() -> Vec<RegistryEntry> {
    CLAUDE_REGISTRY_MODELS
        .iter()
        .map(|m| m.to_entry())
        .collect()
}

// ── OpenRouter model shape (subset of the /api/v1/models response) ───────────

#[derive(Debug, Deserialize)]
struct OpenRouterModelsResp {
    data: Vec<OpenRouterModelRaw>,
}

/// The `architecture` block returned by OpenRouter's `/api/v1/models` endpoint.
///
/// Only `input_modalities` is consumed today; all other architecture fields are ignored.
/// Defaults to an empty modalities list so models that omit the field still parse correctly.
#[derive(Debug, Default, Deserialize)]
struct OpenRouterArchitecture {
    /// Input modalities supported by this model (e.g. `["text"]`, `["text", "image"]`).
    /// A model is considered vision-capable when this list contains `"image"`.
    #[serde(default)]
    input_modalities: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct OpenRouterModelRaw {
    id: String,
    name: String,
    /// Pricing block.
    #[serde(default)]
    pricing: OpenRouterPricing,
    /// Context window (tokens).
    #[serde(default)]
    context_length: u64,
    /// Supported parameters (e.g. `["tools", "temperature", ...]`).
    #[serde(default)]
    supported_parameters: Vec<String>,
    /// Architecture metadata; used to derive vision capability from `input_modalities`.
    #[serde(default)]
    architecture: OpenRouterArchitecture,
}

#[derive(Debug, Default, Deserialize)]
struct OpenRouterPricing {
    /// USD per token (NOT per million). Parse as f64 from a string field.
    #[serde(default, deserialize_with = "price_string")]
    prompt: f64,
    #[serde(default, deserialize_with = "price_string")]
    completion: f64,
}

/// Deserialize a price that OpenRouter sends as a string (e.g. `"0"` or `"0.000000003"`).
fn price_string<'de, D: serde::Deserializer<'de>>(de: D) -> Result<f64, D::Error> {
    // The field can be a JSON string OR a JSON number depending on OpenRouter's version.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum MaybeStr {
        Str(String),
        Num(f64),
    }
    match MaybeStr::deserialize(de) {
        Ok(MaybeStr::Str(s)) => Ok(s.parse::<f64>().unwrap_or(0.0)),
        Ok(MaybeStr::Num(n)) => Ok(n),
        Err(_) => Ok(0.0),
    }
}

impl OpenRouterModelRaw {
    /// Convert to a [`RegistryEntry`].
    fn to_entry(&self) -> RegistryEntry {
        let free = self.pricing.prompt == 0.0 && self.pricing.completion == 0.0;
        let tool_use = self.supported_parameters.iter().any(|p| p == "tools");
        // USD per token → USD per million tokens.
        let price_in = self.pricing.prompt * 1_000_000.0;
        let price_out = self.pricing.completion * 1_000_000.0;
        let coding = coding_score(&self.id, &self.name, tool_use);
        let caching = caching_heuristic("openrouter", &self.id);
        // Vision: parse from `architecture.input_modalities` — true when "image" is listed.
        let vision = self
            .architecture
            .input_modalities
            .iter()
            .any(|m| m == "image");
        RegistryEntry {
            provider: "openrouter".to_string(),
            display: self.name.clone(),
            id: self.id.clone(),
            free,
            tool_use,
            context: self.context_length,
            coding,
            price_in,
            price_out,
            weight: 0,
            caching,
            vision,
            price_known: true, // OpenRouter always reports a definitive price (0.0 = free, not unknown).
        }
    }
}

/// Heuristic coding suitability (0.0–1.0) for an OpenRouter model.
///
/// Returns `1.0` for models whose id or name contains well-known coding signals
/// (case-insensitive). Returns `0.7` for tool-use capable models (can call tools,
/// which is required for the agentic worker). Otherwise `0.3`.
fn coding_score(id: &str, name: &str, tool_use: bool) -> f32 {
    let haystack = format!("{} {}", id.to_lowercase(), name.to_lowercase());
    let coding_signals = [
        "coder",
        "code",
        "codex",
        "starcoder",
        "deepseek-coder",
        "qwen-coder",
        "coding",
        "devstral",
        "granite-code",
        "wizard-coder",
    ];
    if coding_signals.iter().any(|&s| haystack.contains(s)) {
        return 1.0;
    }
    if tool_use {
        0.7
    } else {
        0.3
    }
}

// ── The registry ──────────────────────────────────────────────────────────────

/// The shared, app-wide model registry.
///
/// Claude entries are always present (static). OpenRouter entries are cached after
/// the first successful fetch. `None` means "not yet fetched or key not set".
#[derive(Default, Clone)]
pub struct ModelRegistry {
    inner: Arc<Mutex<RegistryInner>>,
}

#[derive(Default)]
struct RegistryInner {
    /// Cached OpenRouter entries. `None` = not yet fetched. `Some([])` = fetched but
    /// either the key is absent or the API returned zero models.
    openrouter_cache: Option<Vec<RegistryEntry>>,
    /// Cached, LIVE Anthropic `/v1/models` entries (Feature A). `None` = never fetched.
    /// `Some([])` = a fetch was attempted but failed (bad key, network, non-200) or the
    /// key was absent — see [`ModelRegistry::refresh_anthropic`]. Consumers MUST treat
    /// `Some([])` the same as `None` for display purposes (fall back to the hardcoded
    /// `CLAUDE_REGISTRY_MODELS` catalog, never show an empty Claude picker) — see
    /// [`ModelRegistry::claude_entries_for_backend`], the only reader.
    anthropic_cache: Option<Vec<RegistryEntry>>,
    /// Cached provider data-policy catalog (`/api/frontend/v1/all-providers`), keyed by
    /// provider slug. `None` = not yet fetched. Shared across all models — fetched once,
    /// lazily, on the first call that needs it.
    provider_policy_cache: Option<HashMap<String, ProviderPolicyRecord>>,
    /// Cached, JOINED per-model provider endpoints (pricing + data policy), keyed by
    /// model id. A model id absent from this map means "never fetched for this model"
    /// — see [`ModelRegistry::safe_providers_for`]'s `SafeProviders::Unknown` case. A
    /// present-but-empty `Vec` means "fetched, this model currently has zero providers
    /// serving it" (distinct from zero *safe* providers, which is a non-empty `Vec`
    /// where every entry has `is_safe() == false`).
    provider_endpoints_cache: HashMap<String, Vec<ProviderEndpointInfo>>,
}

impl ModelRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Return all registry entries: static Claude entries + cached OpenRouter entries.
    ///
    /// If the OpenRouter cache is empty (never fetched), OpenRouter entries are omitted.
    /// Call [`Self::refresh_openrouter`] to populate it.
    pub fn all_entries(&self) -> Vec<RegistryEntry> {
        let mut entries = claude_entries();
        if let Ok(inner) = self.inner.lock() {
            if let Some(ref or_entries) = inner.openrouter_cache {
                entries.extend(or_entries.iter().cloned());
            }
        }
        entries
    }

    /// Whether the OpenRouter cache has been populated (even if it's empty).
    pub fn openrouter_fetched(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.openrouter_cache.is_some())
            .unwrap_or(false)
    }

    /// Fetch OpenRouter models using `api_key`, replace the cache, and return the new entries.
    ///
    /// On any error (network, parse, auth), logs to stderr and returns an empty list — the
    /// caller can display a "fetch failed" note in the UI but the rest of the registry still
    /// works. Idempotent: re-calling refreshes the cache.
    pub async fn refresh_openrouter(&self, api_key: &str) -> Vec<RegistryEntry> {
        let result = fetch_openrouter_models(api_key).await;
        let entries = match result {
            Ok(e) => e,
            Err(err) => {
                eprintln!("[model-registry] OpenRouter fetch failed: {err}");
                Vec::new()
            }
        };
        if let Ok(mut inner) = self.inner.lock() {
            inner.openrouter_cache = Some(entries.clone());
        }
        entries
    }

    /// Directly seed the OpenRouter cache with a set of entries — a TEST-ONLY seam.
    ///
    /// `#[doc(hidden)]` (not part of the public surface) so it is invisible to normal
    /// callers, but NOT `#[cfg(test)]` so that integration tests in `tests/` (which compile
    /// against the non-test build of the lib) can inject an openrouter-provider model into
    /// the registry without a live HTTP call. Production code never calls it; the
    /// model-selection e2e regression suite does (`tests/model_selection_e2e.rs`).
    #[doc(hidden)]
    pub fn seed_openrouter_entries(&self, entries: Vec<RegistryEntry>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.openrouter_cache = Some(entries);
        }
    }

    /// Attempt to refresh the OpenRouter cache using the credential store. No-op (returns
    /// `false`) when the key is not set; returns `true` when the fetch was attempted
    /// (even on error — the cache is updated to `Some([])` on failure so the UI doesn't
    /// keep re-fetching automatically).
    pub async fn try_refresh_from_store(&self, creds: &dyn CredentialStore) -> bool {
        let Some(key) = crate::credentials::openrouter_api_key(creds) else {
            return false;
        };
        self.refresh_openrouter(&key).await;
        true
    }

    // ── Live Anthropic `/v1/models` (Feature A) ─────────────────────────────────
    //
    // See `docs/design/2026-08-27_backend-safety-and-live-models.md`'s "Feature A" section.
    // Mirrors the OpenRouter fetch/cache/refresh shape above exactly (same three refresh
    // triggers: startup, credential-save, manual button — wired in `camerata-server`), with
    // one behavioral difference driven by the Claude picker's "never empty" requirement:
    // OpenRouter's `Some([])` is a valid, DISPLAYED state (zero OpenRouter models is a real
    // thing to show); Anthropic's `Some([])` is a FAILURE state that must never be displayed
    // — [`Self::claude_entries_for_backend`] is the only reader, and it always substitutes
    // the hardcoded catalog when the live cache is `None` or `Some([])`.

    /// Whether a live Anthropic `/v1/models` fetch has ever been attempted (success or
    /// failure) in this process. Mirrors [`Self::openrouter_fetched`].
    pub fn anthropic_fetched(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.anthropic_cache.is_some())
            .unwrap_or(false)
    }

    /// Fetch live Anthropic models using `api_key`, replace the cache, and return the new
    /// entries. On ANY error (network, parse, auth/non-200), logs to stderr and caches (and
    /// returns) an empty list — never panics, and never leaves the picker without a Claude
    /// list because [`Self::claude_entries_for_backend`] treats an empty live cache as "fall
    /// back to hardcoded". Idempotent: re-calling refreshes the cache.
    pub async fn refresh_anthropic(&self, api_key: &str) -> Vec<RegistryEntry> {
        let result = fetch_anthropic_models(api_key).await;
        let entries = match result {
            Ok(e) => e,
            Err(err) => {
                eprintln!("[model-registry] Anthropic /v1/models fetch failed: {err}");
                Vec::new()
            }
        };
        if let Ok(mut inner) = self.inner.lock() {
            inner.anthropic_cache = Some(entries.clone());
        }
        entries
    }

    /// Directly seed the Anthropic cache with a set of entries — a TEST-ONLY seam, mirrors
    /// [`Self::seed_openrouter_entries`]. `#[doc(hidden)]`, not `#[cfg(test)]` so integration
    /// tests in `tests/` can use it without a live HTTP call.
    #[doc(hidden)]
    pub fn seed_anthropic_entries(&self, entries: Vec<RegistryEntry>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.anthropic_cache = Some(entries);
        }
    }

    /// Attempt to refresh the Anthropic cache using the credential store. No-op (returns
    /// `false`) when the key is not set; returns `true` when the fetch was attempted (even
    /// on error). Mirrors [`Self::try_refresh_from_store`].
    pub async fn try_refresh_anthropic_from_store(&self, creds: &dyn CredentialStore) -> bool {
        // The one resolver (store first, `ANTHROPIC_API_KEY` env fallback), so the live model
        // list is fetched with the same key every other call uses.
        let Some(key) = crate::credentials::anthropic_api_key(creds) else {
            return false;
        };
        self.refresh_anthropic(&key).await;
        true
    }

    /// The Claude portion of the picker, backend-aware: the live Anthropic list when
    /// `use_live_anthropic` is `true` AND a successful, non-empty fetch is cached; the
    /// hardcoded [`CLAUDE_REGISTRY_MODELS`] catalog in every other case (CLI backend, no
    /// key, never fetched, or the last fetch failed/returned zero models). This is the fail-
    /// soft floor: the Claude picker is NEVER empty, regardless of Anthropic API health.
    pub fn claude_entries_for_backend(&self, use_live_anthropic: bool) -> Vec<RegistryEntry> {
        if use_live_anthropic {
            if let Ok(inner) = self.inner.lock() {
                if let Some(ref live) = inner.anthropic_cache {
                    if !live.is_empty() {
                        return live.clone();
                    }
                }
            }
        }
        claude_entries()
    }

    /// The full registry the picker should render for the CURRENT backend: the
    /// backend-aware Claude portion (see [`Self::claude_entries_for_backend`]) plus any
    /// cached OpenRouter entries (unaffected by the Claude backend choice). This is the
    /// ONLY entry point whose Claude portion varies by backend — [`Self::all_entries`]
    /// (read by the subscription-quota cascade and driver cost lookups, which reason
    /// about the hardcoded weight/CLI-quota model regardless of the API picker's live
    /// state) is untouched and always returns the hardcoded catalog.
    pub fn entries_for_backend(&self, use_live_anthropic: bool) -> Vec<RegistryEntry> {
        let mut entries = self.claude_entries_for_backend(use_live_anthropic);
        if let Ok(inner) = self.inner.lock() {
            if let Some(ref or_entries) = inner.openrouter_cache {
                entries.extend(or_entries.iter().cloned());
            }
        }
        entries
    }

    // ── Provider-safety data (endpoints + data-policy join) ────────────────────
    //
    // See the module-level "Per-provider data policy" section above for the two
    // OpenRouter endpoints involved and how they're joined. This is the plumbing
    // `provider_policy::provider_constraint_for_request` (the enforcement seam) is built
    // on: it never does I/O itself, it only reads `safe_providers_for`'s answer.

    /// The safe-provider slugs for `model_id` — providers whose live data policy is
    /// `training == false && retains_prompts == false`.
    ///
    /// SYNC, cache-only: does no I/O and never blocks on the network. Returns
    /// [`SafeProviders::Unknown`] when this model's endpoints have not been fetched yet
    /// in this process — call [`Self::ensure_safe_providers_loaded`] (or
    /// [`Self::refresh_provider_endpoints`] directly) first. Returns
    /// [`SafeProviders::Known`] once fetched, which may wrap an empty `Vec` when the
    /// model genuinely has zero clean providers right now.
    pub fn safe_providers_for(&self, model_id: &str) -> SafeProviders {
        match self.inner.lock() {
            Ok(inner) => match inner.provider_endpoints_cache.get(model_id) {
                Some(endpoints) => SafeProviders::Known(compute_safe_providers(endpoints)),
                None => SafeProviders::Unknown,
            },
            // A poisoned lock is exactly the "we don't know" case — fail closed, don't
            // pretend we have data.
            Err(_) => SafeProviders::Unknown,
        }
    }

    /// The full joined provider-endpoint list for `model_id` (pricing + data policy for
    /// every provider currently serving it), from cache only. `None` when not yet
    /// fetched. This is the richer sibling of [`Self::safe_providers_for`] — intended
    /// for the Pass-2 picker UI (full list with prices/badges), not for the Pass-1
    /// enforcement path, which only needs the safe-slug list.
    pub fn provider_endpoints_for(&self, model_id: &str) -> Option<Vec<ProviderEndpointInfo>> {
        self.inner
            .lock()
            .ok()
            .and_then(|inner| inner.provider_endpoints_cache.get(model_id).cloned())
    }

    /// Lazily ensure `model_id`'s provider-safety data is loaded (fetch on cache miss —
    /// including fetching the shared provider-policy catalog first if it too is
    /// uncached), then return the safe-provider set. Request-building call sites should
    /// use this: the FIRST request for a given model pays one (or two, the first time
    /// ever) network round trips; every subsequent request in this process reads cache.
    ///
    /// `api_key` is optional — both underlying endpoints are public — but is sent as an
    /// `Authorization` header when available, matching every other OpenRouter call
    /// site's convention. A fetch failure is NOT retried automatically here (mirrors
    /// [`Self::refresh_openrouter`]'s "cache the failure as empty" behavior for the
    /// provider-policy catalog); an empty per-model endpoint list is cached as
    /// `Known(vec![])` so a request-time caller fails closed via
    /// `provider_policy::provider_constraint_for_request` rather than re-fetching on
    /// every single request during an outage.
    pub async fn ensure_safe_providers_loaded(
        &self,
        api_key: Option<&str>,
        model_id: &str,
    ) -> SafeProviders {
        let already_cached = self
            .inner
            .lock()
            .map(|g| g.provider_endpoints_cache.contains_key(model_id))
            .unwrap_or(false);
        if !already_cached {
            self.refresh_provider_endpoints(api_key, model_id).await;
        }
        self.safe_providers_for(model_id)
    }

    /// Fetch `/api/v1/models/<model_id>/endpoints`, join with the (fetched-if-needed,
    /// cached) provider data-policy catalog, cache the joined result for `model_id`, and
    /// return it.
    ///
    /// On any error (network, parse) for the per-model endpoints fetch, logs to stderr
    /// and caches (and returns) an empty `Vec` — same "fail-safe-visible, not
    /// fail-silent-and-retry-forever" shape as [`Self::refresh_openrouter`]. A provider
    /// data-policy fetch failure does NOT abort this call: it is cached as an empty map
    /// (see [`Self::refresh_provider_policies`]), which — via
    /// [`join_endpoints_with_policy`]'s fail-closed unknown-provider path — makes every
    /// endpoint in this fetch resolve to unsafe, not silently safe.
    pub async fn refresh_provider_endpoints(
        &self,
        api_key: Option<&str>,
        model_id: &str,
    ) -> Vec<ProviderEndpointInfo> {
        let policy_needed = self
            .inner
            .lock()
            .map(|g| g.provider_policy_cache.is_none())
            .unwrap_or(true);
        if policy_needed {
            self.refresh_provider_policies(api_key).await;
        }

        let raw = match fetch_model_endpoints(api_key, model_id).await {
            Ok(eps) => eps,
            Err(err) => {
                eprintln!(
                    "[model-registry] OpenRouter /endpoints fetch failed for `{model_id}`: {err}"
                );
                Vec::new()
            }
        };

        let joined = {
            let policies = self
                .inner
                .lock()
                .ok()
                .and_then(|g| g.provider_policy_cache.clone())
                .unwrap_or_default();
            join_endpoints_with_policy(&raw, &policies)
        };

        if let Ok(mut inner) = self.inner.lock() {
            inner
                .provider_endpoints_cache
                .insert(model_id.to_string(), joined.clone());
        }
        joined
    }

    /// Fetch and cache the shared provider data-policy catalog
    /// (`/api/frontend/v1/all-providers`). On any error, logs to stderr and caches an
    /// empty map — every subsequent join treats every provider slug as unknown, which
    /// [`join_endpoints_with_policy`] resolves to UNSAFE, never safe.
    pub async fn refresh_provider_policies(
        &self,
        api_key: Option<&str>,
    ) -> HashMap<String, ProviderPolicyRecord> {
        let map = match fetch_provider_policies(api_key).await {
            Ok(m) => m,
            Err(err) => {
                eprintln!("[model-registry] OpenRouter /all-providers fetch failed: {err}");
                HashMap::new()
            }
        };
        if let Ok(mut inner) = self.inner.lock() {
            inner.provider_policy_cache = Some(map.clone());
        }
        map
    }

    /// Directly seed the per-model provider-endpoints cache — a TEST-ONLY seam, mirrors
    /// [`Self::seed_openrouter_entries`]. `#[doc(hidden)]`, not `#[cfg(test)]` (so
    /// integration tests in `tests/` can use it without a live HTTP call).
    #[doc(hidden)]
    pub fn seed_provider_endpoints(&self, model_id: &str, endpoints: Vec<ProviderEndpointInfo>) {
        if let Ok(mut inner) = self.inner.lock() {
            inner
                .provider_endpoints_cache
                .insert(model_id.to_string(), endpoints);
        }
    }
}

/// Fetch and parse the OpenRouter `/api/v1/models` endpoint.
async fn fetch_openrouter_models(api_key: &str) -> anyhow::Result<Vec<RegistryEntry>> {
    let client = bounded_client();
    let resp = client
        .get(crate::api_base::openrouter_url("/api/v1/models"))
        .header("Authorization", format!("Bearer {api_key}"))
        .header("HTTP-Referer", "https://camerata.ai")
        .header("X-Title", "Camerata")
        .send()
        .await?;

    if !resp.status().is_success() {
        anyhow::bail!("OpenRouter /api/v1/models returned {}", resp.status());
    }

    let body: OpenRouterModelsResp = resp.json().await?;
    let entries: Vec<RegistryEntry> = body.data.iter().map(|m| m.to_entry()).collect();
    Ok(entries)
}

// ── Live Anthropic `/v1/models` (Feature A) ──────────────────────────────────
//
// `GET https://api.anthropic.com/v1/models` — Anthropic's own model-listing endpoint,
// authenticated with the SAME `x-api-key` header (+ `anthropic-version`) every other
// Anthropic API call in this codebase uses. Returns `data[].{id, display_name,
// created_at}` — id and display name, but deliberately NOT pricing (Anthropic's pricing
// lives on their pricing page, not this endpoint). See the module doc and the design
// doc's Feature A section for why: this lets the picker show exactly the models an
// account/org is actually served (e.g. whether `claude-fable-5` has rolled out to it)
// without Camerata hand-maintaining an id list, while pricing still comes from the
// hardcoded [`CLAUDE_REGISTRY_MODELS`] table via [`price_join_for_claude_id`].

/// The models endpoint: production's, or the test rig's dead address while a test holds
/// [`crate::api_base::DeadApiGuard`].
fn anthropic_models_url() -> String {
    crate::api_base::anthropic_url("/v1/models")
}

/// Anthropic API version header. Pinned (not "latest") so a future breaking API version
/// bump doesn't silently change this endpoint's shape out from under us — mirrors every
/// other Anthropic API call site's version pin in `crate::llm`.
const ANTHROPIC_API_VERSION: &str = "2023-06-01";

/// Hard cap on pagination pages for `/v1/models`. Anthropic paginates via `has_more` +
/// `last_id`; this bounds a misbehaving or malicious response (`has_more: true` forever)
/// to a finite number of requests rather than looping indefinitely. Comfortably above any
/// real catalog size (Anthropic ships a handful of active model ids at a time).
const ANTHROPIC_MODELS_MAX_PAGES: usize = 20;

#[derive(Debug, Deserialize)]
struct AnthropicModelsResp {
    #[serde(default)]
    data: Vec<AnthropicModelRaw>,
    /// Whether another page follows. Missing/absent is treated as `false` (no more pages)
    /// — the safe default when the field is omitted, rather than looping forever.
    #[serde(default)]
    has_more: bool,
    /// The id to pass as `after_id` to fetch the next page. `None` even when `has_more` is
    /// `true` is treated as malformed and stops pagination rather than looping — see
    /// [`fetch_anthropic_models`].
    #[serde(default)]
    last_id: Option<String>,
}

#[derive(Debug, Deserialize)]
struct AnthropicModelRaw {
    id: String,
    /// Human-readable name. Falls back to `id` when absent (defensive; Anthropic's
    /// documented response always includes it, but the picker must never show a blank
    /// label on a malformed/older response).
    #[serde(default)]
    display_name: Option<String>,
    /// ISO-8601 creation timestamp. Carried for potential future "newest first" sorting;
    /// not consumed by Pass-1 (Feature A) logic today.
    #[serde(default)]
    #[allow(dead_code)]
    created_at: Option<String>,
}

/// Look up `id` in the hardcoded Claude price table. `None` when the live-fetched id
/// isn't in the static catalog (e.g. a brand-new model Anthropic just enabled for this
/// account, ahead of Camerata's own hardcoded-list update) — the caller marks the price
/// unknown rather than guessing or defaulting to `0.0`-as-if-free.
fn price_join_for_claude_id(id: &str) -> Option<&'static RegistryEntryStatic> {
    registry_entry_for(id)
}

impl AnthropicModelRaw {
    /// Convert to a [`RegistryEntry`], joining pricing (+ context/weight, which `/v1/models`
    /// also doesn't return) from the hardcoded catalog by id. Context/weight fall back to
    /// `0` for an id absent from the catalog — same "don't guess" posture as price: `0`
    /// context simply omits the context-window badge in the picker (see
    /// `crates/ui/src/cockpit/scan.rs`'s `model_badge_label`), rather than showing a wrong
    /// number. All Claude models are assumed tool-use + caching + vision capable, matching
    /// [`RegistryEntryStatic::to_entry`]'s identical assumption for the whole family.
    fn to_entry(&self) -> RegistryEntry {
        let display = self.display_name.clone().unwrap_or_else(|| self.id.clone());
        match price_join_for_claude_id(&self.id) {
            Some(static_entry) => RegistryEntry {
                provider: "claude".to_string(),
                display,
                id: self.id.clone(),
                free: false,
                tool_use: true,
                context: static_entry.context,
                coding: 1.0,
                price_in: static_entry.price_in,
                price_out: static_entry.price_out,
                weight: static_entry.weight,
                caching: true,
                vision: true,
                price_known: true,
            },
            None => RegistryEntry {
                provider: "claude".to_string(),
                display,
                id: self.id.clone(),
                free: false,
                tool_use: true,
                context: 0,
                coding: 1.0,
                price_in: 0.0,
                price_out: 0.0,
                weight: 0,
                caching: true,
                vision: true,
                price_known: false,
            },
        }
    }
}

/// Fetch and parse Anthropic's `GET /v1/models`, following `has_more`/`last_id`
/// pagination up to [`ANTHROPIC_MODELS_MAX_PAGES`] pages. Uses the shared, timeout-bounded
/// `reqwest::Client` from `crate::llm` (never an unbounded ad-hoc client — a stalled
/// connection to Anthropic must not hang the registry refresh forever).
async fn fetch_anthropic_models(api_key: &str) -> anyhow::Result<Vec<RegistryEntry>> {
    fetch_anthropic_models_from(&anthropic_models_url(), api_key).await
}

/// [`fetch_anthropic_models`] against an explicit endpoint URL. The split exists so the
/// pagination loop can be exercised against a local mock server; production always passes
/// [`anthropic_models_url`].
async fn fetch_anthropic_models_from(
    models_url: &str,
    api_key: &str,
) -> anyhow::Result<Vec<RegistryEntry>> {
    let client = crate::llm::shared_http_client();
    let mut entries = Vec::new();
    let mut after_id: Option<String> = None;

    for _ in 0..ANTHROPIC_MODELS_MAX_PAGES {
        let mut req = client
            .get(models_url)
            .header("x-api-key", api_key)
            .header("anthropic-version", ANTHROPIC_API_VERSION);
        if let Some(ref id) = after_id {
            req = req.query(&[("after_id", id.as_str())]);
        }

        let resp = req.send().await?;
        if !resp.status().is_success() {
            anyhow::bail!("Anthropic /v1/models returned {}", resp.status());
        }

        let body: AnthropicModelsResp = resp.json().await?;
        entries.extend(body.data.iter().map(|m| m.to_entry()));

        if !body.has_more {
            break;
        }
        match body.last_id {
            Some(id) => after_id = Some(id),
            // `has_more: true` with no `last_id` is malformed — stop rather than looping
            // on the same page forever (we'd re-request the exact same first page).
            None => break,
        }
    }

    Ok(entries)
}

// ── Per-provider data policy (the OpenRouter provider-safety trust core) ────────
//
// Two separate OpenRouter endpoints, joined here:
//
// 1. `GET /api/v1/models/<id>/endpoints` — PER-MODEL: which providers currently serve
//    this specific model, plus per-model pricing. Does NOT carry data-policy fields
//    (verified live 2026-08-06 against `deepseek/deepseek-chat` and
//    `qwen/qwen3-coder`). Each endpoint carries a `tag` (e.g. `"deepinfra/fp4"`,
//    `"streamlake"`) whose segment before the first `/` is the provider SLUG.
// 2. `GET /api/frontend/v1/all-providers` — PER-PROVIDER (not per-model): every
//    provider's `dataPolicy` block (`training`, `retainsPrompts`, `retentionDays`,
//    ...), keyed by `slug`. This is an undocumented-but-public frontend endpoint (no
//    `/docs/api-reference` page for it as of 2026-08-06); confirmed live and stable
//    enough to build on — see the design doc's "Pass 1 landed" section for the raw
//    verification transcript. Requires no API key (confirmed via an unauthenticated
//    curl); an `Authorization` header is still sent when a key is available, matching
//    every other OpenRouter call site's convention.
//
// The join key is `tag.split('/').next()` (the endpoint's provider slug) against the
// all-providers `slug` field — NOT a name match, which is unreliable (`"Google Vertex"`
// display name vs `"google-vertex"` slug vs the endpoint's `"Google"` provider_name).

/// One provider's data-policy `dataPolicy` block from `/api/frontend/v1/all-providers`.
///
/// Field names verified live 2026-08-06 against a real response (see design doc). All
/// fields are `#[serde(default)]` so a provider record with a missing/malformed
/// `dataPolicy` block still parses — it just resolves to `training: false,
/// retains_prompts: false` at the STRUCT level, but see [`join_endpoints_with_policy`]
/// for how a provider absent from the map entirely (not malformed — simply not found)
/// is treated as UNSAFE, not safe, which is the fail-closed direction that matters.
#[derive(Debug, Clone, Default, Deserialize)]
struct OpenRouterDataPolicy {
    #[serde(default)]
    training: bool,
    #[serde(default, rename = "retainsPrompts")]
    retains_prompts: bool,
    #[serde(default, rename = "retentionDays")]
    #[allow(dead_code)] // Carried for future Pass-2 UI display; not consumed by Pass 1 logic.
    retention_days: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct OpenRouterProviderRaw {
    slug: String,
    #[serde(default)]
    #[allow(dead_code)] // Display name; not needed for the safety join (slug is the key).
    name: String,
    #[serde(default)]
    headquarters: Option<String>,
    #[serde(default, rename = "dataPolicy")]
    data_policy: OpenRouterDataPolicy,
}

#[derive(Debug, Deserialize)]
struct OpenRouterAllProvidersResp {
    data: Vec<OpenRouterProviderRaw>,
}

/// A provider's data policy + region, keyed by slug in the cache — the join target for
/// [`join_endpoints_with_policy`]. `pub` because it appears in
/// [`ModelRegistry::refresh_provider_policies`]'s return type.
#[derive(Debug, Clone, Default)]
pub struct ProviderPolicyRecord {
    data_policy: OpenRouterDataPolicy,
    region: Option<String>,
}

/// One endpoint entry from `/api/v1/models/<id>/endpoints` (pre-join, no data policy).
#[derive(Debug, Deserialize)]
struct OpenRouterEndpointRaw {
    provider_name: String,
    /// The provider-variant slug, e.g. `"deepinfra/fp4"` or `"streamlake"`. `None`
    /// (missing/malformed) means the provider can't be resolved against the
    /// all-providers policy map — treated as unsafe, see [`join_endpoints_with_policy`].
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    pricing: OpenRouterPricing,
}

#[derive(Debug, Deserialize)]
struct OpenRouterEndpointsResp {
    data: OpenRouterEndpointsData,
}

#[derive(Debug, Deserialize)]
struct OpenRouterEndpointsData {
    #[serde(default)]
    endpoints: Vec<OpenRouterEndpointRaw>,
}

/// One provider's joined pricing + data-policy record for a SPECIFIC model —
/// `/endpoints` (which providers serve this model, at what price) joined with
/// `/all-providers` (does that provider train / retain).
///
/// This is the shape both [`ModelRegistry::safe_providers_for`] (Pass 1, the
/// enforcement seam) and the Pass-2 provider picker UI will read.
#[derive(Debug, Clone, PartialEq)]
pub struct ProviderEndpointInfo {
    /// The OpenRouter provider slug (e.g. `"deepinfra"`). This — NOT the display name —
    /// is what belongs in the request-body `provider.only` array.
    pub provider_slug: String,
    pub provider_name: String,
    /// Headquarters/region, when OpenRouter reports one (e.g. `"US"`, `"SG"`).
    pub region: Option<String>,
    /// `true` when this provider trains on prompts sent to it.
    pub training: bool,
    /// `true` when this provider retains (stores) prompts beyond serving the request.
    pub retains_prompts: bool,
    /// USD per million input/output tokens for this provider serving this model.
    pub price_in: f64,
    pub price_out: f64,
}

impl ProviderEndpointInfo {
    /// Camerata's safe-mode bar: no training AND no prompt retention. This is the ONLY
    /// place that definition lives — [`compute_safe_providers`] and
    /// `provider_policy::provider_constraint_for_request`'s callers both go through it.
    pub fn is_safe(&self) -> bool {
        !self.training && !self.retains_prompts
    }
}

/// Resolve the provider slug this endpoint's `tag` names — the segment before the first
/// `/` (e.g. `"deepinfra/fp4"` -> `"deepinfra"`, `"streamlake"` -> `"streamlake"`).
fn provider_slug_from_tag(tag: &str) -> &str {
    tag.split('/').next().unwrap_or(tag)
}

/// Join per-model endpoints with the provider data-policy map.
///
/// FAIL-CLOSED: an endpoint whose `tag` is missing, or whose resolved slug is not found
/// in `policies` (unknown provider, malformed data, policy catalog not yet loaded) is
/// recorded with `training: true, retains_prompts: true` — i.e. treated as UNSAFE. An
/// unknown data policy NEVER defaults to safe. This never panics on malformed input.
fn join_endpoints_with_policy(
    endpoints: &[OpenRouterEndpointRaw],
    policies: &HashMap<String, ProviderPolicyRecord>,
) -> Vec<ProviderEndpointInfo> {
    endpoints
        .iter()
        .map(|ep| {
            let slug = ep
                .tag
                .as_deref()
                .map(provider_slug_from_tag)
                .unwrap_or_default();
            let price_in = ep.pricing.prompt * 1_000_000.0;
            let price_out = ep.pricing.completion * 1_000_000.0;
            match policies.get(slug) {
                Some(record) => ProviderEndpointInfo {
                    provider_slug: slug.to_string(),
                    provider_name: ep.provider_name.clone(),
                    region: record.region.clone(),
                    training: record.data_policy.training,
                    retains_prompts: record.data_policy.retains_prompts,
                    price_in,
                    price_out,
                },
                None => ProviderEndpointInfo {
                    provider_slug: slug.to_string(),
                    provider_name: ep.provider_name.clone(),
                    region: None,
                    // Unknown policy — fail closed, never default to safe.
                    training: true,
                    retains_prompts: true,
                    price_in,
                    price_out,
                },
            }
        })
        .collect()
}

/// The safe-provider slugs (sorted, deduped) from a joined endpoint list: providers
/// satisfying [`ProviderEndpointInfo::is_safe`]. May be empty.
pub fn compute_safe_providers(endpoints: &[ProviderEndpointInfo]) -> Vec<String> {
    let mut slugs: Vec<String> = endpoints
        .iter()
        .filter(|e| e.is_safe())
        .map(|e| e.provider_slug.clone())
        .collect();
    slugs.sort();
    slugs.dedup();
    slugs
}

/// Fetch and parse `/api/frontend/v1/all-providers`, returning slug -> data policy.
/// `api_key` is optional (the endpoint is public) but sent when available, matching
/// every other OpenRouter call site's header convention. On any error (network, parse),
/// logs to stderr and returns an empty map — callers must treat an empty map the same
/// as "no data available" (fail closed via [`join_endpoints_with_policy`]'s
/// unknown-provider path), never as "every provider is safe."
async fn fetch_provider_policies(
    api_key: Option<&str>,
) -> anyhow::Result<HashMap<String, ProviderPolicyRecord>> {
    let client = bounded_client();
    let mut req = client
        .get(crate::api_base::openrouter_url(
            "/api/frontend/v1/all-providers",
        ))
        .header("HTTP-Referer", "https://camerata.ai")
        .header("X-Title", "Camerata");
    if let Some(key) = api_key {
        if !key.trim().is_empty() {
            req = req.header("Authorization", format!("Bearer {key}"));
        }
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "OpenRouter /api/frontend/v1/all-providers returned {}",
            resp.status()
        );
    }
    let body: OpenRouterAllProvidersResp = resp.json().await?;
    let map = body
        .data
        .into_iter()
        .map(|p| {
            (
                p.slug,
                ProviderPolicyRecord {
                    data_policy: p.data_policy,
                    region: p.headquarters,
                },
            )
        })
        .collect();
    Ok(map)
}

/// Fetch and parse `/api/v1/models/<model_id>/endpoints`, returning the raw (pre-join)
/// endpoint list. `api_key` is optional (public endpoint) but sent when available.
async fn fetch_model_endpoints(
    api_key: Option<&str>,
    model_id: &str,
) -> anyhow::Result<Vec<OpenRouterEndpointRaw>> {
    let client = bounded_client();
    let mut req = client
        .get(crate::api_base::openrouter_url(&format!(
            "/api/v1/models/{model_id}/endpoints"
        )))
        .header("HTTP-Referer", "https://camerata.ai")
        .header("X-Title", "Camerata");
    if let Some(key) = api_key {
        if !key.trim().is_empty() {
            req = req.header("Authorization", format!("Bearer {key}"));
        }
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        anyhow::bail!(
            "OpenRouter /api/v1/models/{model_id}/endpoints returned {}",
            resp.status()
        );
    }
    let body: OpenRouterEndpointsResp = resp.json().await?;
    Ok(body.data.endpoints)
}

/// A client for the registry lookups: bounded, so a stalled connection fails (a retryable
/// network error to the caller) instead of hanging the run.
fn bounded_client() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            bounded_client_with(
                std::time::Duration::from_secs(60),
                std::time::Duration::from_secs(10),
            )
        })
        .clone()
}

fn bounded_client_with(
    total: std::time::Duration,
    connect: std::time::Duration,
) -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(total)
        .connect_timeout(connect)
        .build()
        .expect("building a reqwest client with only timeouts set cannot fail")
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// A peer that accepts the connection and never answers: a client with no timeout waits
    /// forever, the bounded one returns a timeout error that the chain treats as retryable.
    #[tokio::test]
    async fn a_stalled_peer_hangs_an_unbounded_client_and_fails_a_bounded_one() {
        tokio::time::timeout(std::time::Duration::from_secs(60), async {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let url = format!("http://{}/", listener.local_addr().unwrap());

            // Deliberately unbounded: the test shows what a client with no timeout does.
            #[allow(clippy::disallowed_methods)]
            let unbounded = reqwest::Client::new().get(&url).send();
            let hung = tokio::time::timeout(std::time::Duration::from_secs(3), unbounded).await;
            assert!(
                hung.is_err(),
                "a client with no timeout must still be waiting"
            );

            let bounded = bounded_client_with(
                std::time::Duration::from_secs(1),
                std::time::Duration::from_secs(1),
            );
            let err = bounded.get(&url).send().await.expect_err("must time out");
            assert!(err.is_timeout(), "{err:?}");
            let text = format!("{:#}", anyhow::Error::from(err));
            assert!(text.contains(&url), "the error must name the url: {text}");
            // The port is random, so the assertions read the same error on fixed ports: the
            // test's result cannot depend on which port the listener got (#684). The ports
            // include ones whose digits hold a status (40379 failed CI once as a 403).
            for port in [
                "8080", "401", "403", "429", "500", "503", "40379", "14290", "50300",
            ] {
                let on_port = text.replace(&url, &format!("http://127.0.0.1:{port}/"));
                assert!(crate::llm::is_retryable_for_chain(&on_port), "{on_port}");
            }
            drop(listener);
        })
        .await
        .expect("the test itself must finish inside 60 s");
    }

    // ── Claude static catalog ─────────────────────────────────────────────────

    #[test]
    fn the_minimum_claude_code_version_resolves_dated_and_untrimmed_ids() {
        let min = Some((2, 1, 290));
        assert_eq!(min_claude_code_version("claude-fable-5-2"), min);
        assert_eq!(min_claude_code_version("claude-fable-5-2-20261101"), min);
        assert_eq!(min_claude_code_version(" claude-fable-5-2 "), min);
        assert_eq!(min_claude_code_version("claude-opus-5-5"), None);
    }

    #[test]
    fn claude_entries_has_all_four_tiers() {
        let entries = claude_entries();
        assert_eq!(
            entries.len(),
            11,
            "expect the 4 tiers plus the 7 newer models"
        );
        for id in [
            "claude-fable-5-2",
            "claude-fable-5-1",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
        ] {
            assert!(entries.iter().any(|e| e.id == id), "{id} must be listed");
        }
        assert!(entries.iter().any(|e| e.id == "claude-fable-5"));
        assert!(entries.iter().any(|e| e.id == "claude-opus-5"));
        assert!(entries.iter().any(|e| e.id == "claude-sonnet-5"));
        assert!(entries.iter().any(|e| e.id == "claude-haiku-4-5-20251001"));
    }

    #[test]
    fn claude_entries_all_have_provider_claude() {
        for e in claude_entries() {
            assert_eq!(
                e.provider, "claude",
                "Claude entries must carry provider='claude'"
            );
        }
    }

    #[test]
    fn claude_entries_all_support_tool_use() {
        for e in claude_entries() {
            assert!(e.tool_use, "{} must have tool_use=true", e.id);
        }
    }

    #[test]
    fn claude_entries_are_never_free() {
        for e in claude_entries() {
            assert!(
                !e.free,
                "{} must not be marked free (subscription path)",
                e.id
            );
        }
    }

    #[test]
    fn claude_fable_has_highest_weight() {
        let entries = claude_entries();
        let fable = entries.iter().find(|e| e.id == "claude-fable-5").unwrap();
        let opus = entries.iter().find(|e| e.id == "claude-opus-5").unwrap();
        let sonnet = entries.iter().find(|e| e.id == "claude-sonnet-5").unwrap();
        let haiku = entries
            .iter()
            .find(|e| e.id == "claude-haiku-4-5-20251001")
            .unwrap();
        assert!(
            fable.weight > opus.weight,
            "Fable weight must exceed Opus (got {} vs {})",
            fable.weight,
            opus.weight
        );
        assert!(
            opus.weight > sonnet.weight,
            "Opus weight must exceed Sonnet (got {} vs {})",
            opus.weight,
            sonnet.weight
        );
        assert!(
            sonnet.weight > haiku.weight,
            "Sonnet weight must exceed Haiku (got {} vs {})",
            sonnet.weight,
            haiku.weight
        );
    }

    #[test]
    fn claude_entries_ids_match_fleet_tier_defaults() {
        // These must stay in sync with fleet/src/tier.rs default_*_model(): the defaults are
        // Opus 5.5, Sonnet 5.5 and Haiku 5.5; the older ids stay listed and priced.
        let entries = claude_entries();
        for id in [
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-opus-5",
            "claude-sonnet-5",
            "claude-haiku-4-5-20251001",
        ] {
            assert!(entries.iter().any(|e| e.id == id), "{id} must be listed");
        }
    }

    // ── Claude static list prices ─────────────────────────────────────────────
    //
    // These pins ensure the registry carries the correct Anthropic list prices so
    // that the onboarding cost estimator produces meaningful (non-zero) estimates.
    // If Anthropic changes list pricing, update CLAUDE_REGISTRY_MODELS AND these
    // tests together.

    #[test]
    fn claude_fable_carries_list_price_10_50() {
        let entries = claude_entries();
        let fable = entries.iter().find(|e| e.id == "claude-fable-5").unwrap();
        assert!(
            (fable.price_in - 10.0).abs() < f64::EPSILON,
            "Fable 5 price_in must be $10/M, got {}",
            fable.price_in
        );
        assert!(
            (fable.price_out - 50.0).abs() < f64::EPSILON,
            "Fable 5 price_out must be $50/M, got {}",
            fable.price_out
        );
    }

    #[test]
    fn claude_fable_has_1m_context() {
        let entries = claude_entries();
        let fable = entries.iter().find(|e| e.id == "claude-fable-5").unwrap();
        assert_eq!(
            fable.context, 1_000_000,
            "Fable 5 must carry a 1M-token context window"
        );
    }

    #[test]
    fn claude_opus_carries_list_price_5_25() {
        let entries = claude_entries();
        let opus = entries.iter().find(|e| e.id == "claude-opus-5").unwrap();
        assert!(
            (opus.price_in - 5.0).abs() < f64::EPSILON,
            "Opus 5 price_in must be $5/M, got {}",
            opus.price_in
        );
        assert!(
            (opus.price_out - 25.0).abs() < f64::EPSILON,
            "Opus 5 price_out must be $25/M, got {}",
            opus.price_out
        );
    }

    #[test]
    fn claude_sonnet_carries_list_price_2_10() {
        let entries = claude_entries();
        let sonnet = entries.iter().find(|e| e.id == "claude-sonnet-5").unwrap();
        assert!(
            (sonnet.price_in - 2.0).abs() < f64::EPSILON,
            "Sonnet 5 price_in must be $2/M, got {}",
            sonnet.price_in
        );
        assert!(
            (sonnet.price_out - 10.0).abs() < f64::EPSILON,
            "Sonnet 5 price_out must be $10/M, got {}",
            sonnet.price_out
        );
    }

    #[test]
    fn claude_haiku_carries_list_price_1_5() {
        let entries = claude_entries();
        let haiku = entries
            .iter()
            .find(|e| e.id == "claude-haiku-4-5-20251001")
            .unwrap();
        assert!(
            (haiku.price_in - 1.0).abs() < f64::EPSILON,
            "Haiku 4.5 price_in must be $1/M, got {}",
            haiku.price_in
        );
        assert!(
            (haiku.price_out - 5.0).abs() < f64::EPSILON,
            "Haiku 4.5 price_out must be $5/M, got {}",
            haiku.price_out
        );
    }

    /// All Claude models must carry non-zero prices so the estimator produces meaningful
    /// (non-zero) dollar figures when those models are selected for AI scanning.
    #[test]
    fn all_claude_entries_have_nonzero_prices() {
        for e in claude_entries() {
            assert!(
                e.price_in > 0.0,
                "{} must have price_in > 0 (estimator needs real prices)",
                e.id
            );
            assert!(
                e.price_out > 0.0,
                "{} must have price_out > 0 (estimator needs real prices)",
                e.id
            );
        }
    }

    // ── coding_score ──────────────────────────────────────────────────────────

    #[test]
    fn coder_signal_in_id_yields_full_score() {
        assert_eq!(
            coding_score("qwen/qwen3-coder:free", "Qwen3 Coder", true),
            1.0
        );
        assert_eq!(
            coding_score("deepseek/deepseek-coder", "DeepSeek Coder", true),
            1.0
        );
    }

    #[test]
    fn no_coding_signal_tool_use_yields_mid_score() {
        let score = coding_score("meta/llama-3.1-8b", "Llama 3.1 8B", true);
        assert!((score - 0.7).abs() < f32::EPSILON);
    }

    #[test]
    fn no_coding_signal_no_tool_use_yields_low_score() {
        let score = coding_score("some/text-model", "Text Model", false);
        assert!((score - 0.3).abs() < f32::EPSILON);
    }

    // ── OpenRouter raw → entry ─────────────────────────────────────────────────

    #[test]
    fn free_model_parsed_as_free() {
        let raw = OpenRouterModelRaw {
            id: "qwen/qwen3-coder:free".to_string(),
            name: "Qwen3 235B Coder (free)".to_string(),
            pricing: OpenRouterPricing {
                prompt: 0.0,
                completion: 0.0,
            },
            context_length: 32_768,
            supported_parameters: vec!["tools".to_string()],
            architecture: OpenRouterArchitecture::default(),
        };
        let entry = raw.to_entry();
        assert!(entry.free);
        assert!(entry.tool_use);
        assert_eq!(entry.provider, "openrouter");
        assert_eq!(entry.price_in, 0.0);
        assert_eq!(entry.price_out, 0.0);
        assert_eq!(entry.coding, 1.0);
    }

    #[test]
    fn paid_model_price_scaled_to_per_million() {
        let raw = OpenRouterModelRaw {
            id: "openai/gpt-4o".to_string(),
            name: "GPT-4o".to_string(),
            // $0.000005 per token = $5 per million tokens input
            pricing: OpenRouterPricing {
                prompt: 0.000005,
                completion: 0.000015,
            },
            context_length: 128_000,
            supported_parameters: vec!["tools".to_string()],
            architecture: OpenRouterArchitecture::default(),
        };
        let entry = raw.to_entry();
        assert!(!entry.free);
        // Allow small floating-point imprecision.
        assert!((entry.price_in - 5.0).abs() < 0.001);
        assert!((entry.price_out - 15.0).abs() < 0.001);
    }

    // ── ModelRegistry ─────────────────────────────────────────────────────────

    #[test]
    fn new_registry_has_claude_entries_no_openrouter() {
        let reg = ModelRegistry::new();
        let all = reg.all_entries();
        // Has Claude.
        assert!(all.iter().any(|e| e.provider == "claude"));
        // Does NOT yet have OpenRouter (cache empty).
        assert!(!all.iter().any(|e| e.provider == "openrouter"));
        assert!(!reg.openrouter_fetched());
    }

    /// `try_refresh_from_store` is the single code path all THREE OpenRouter refresh
    /// triggers (server startup, post-credential-save, and the manual UI button) funnel
    /// through. This locks its no-key contract directly and synchronously — no live HTTP
    /// call, no panic, cache stays un-fetched (not "fetched-empty") — so the startup and
    /// credential-save call sites don't each need their own network-adjacent test to prove
    /// the same graceful behaviour.
    #[tokio::test]
    async fn try_refresh_from_store_is_a_graceful_noop_with_no_key_configured() {
        let reg = ModelRegistry::new();
        let creds = crate::credentials::MemoryCredentialStore::new();
        // No key ever set on this store — mirrors a fresh install / no OpenRouter key saved.
        let attempted = reg.try_refresh_from_store(&creds).await;
        assert!(
            !attempted,
            "no key configured: must no-op, not attempt a live call"
        );
        assert!(
            !reg.openrouter_fetched(),
            "cache must stay unpopulated (None), not Some([]) — that's the fetch-attempted state"
        );
        let all = reg.all_entries();
        assert!(
            all.iter().any(|e| e.provider == "claude"),
            "Claude entries unaffected"
        );
        assert!(
            !all.iter().any(|e| e.provider == "openrouter"),
            "no OpenRouter entries appear"
        );
    }

    #[tokio::test]
    async fn refresh_with_bad_key_stores_empty_and_marks_fetched() {
        let reg = ModelRegistry::new();
        // A garbage key — the HTTP call will fail (or return a 401). Either way,
        // the cache should be set to Some([]) and `openrouter_fetched` becomes true.
        // We can't control the network in tests, so we mock via the internal path:
        // directly call the registry's mutation to simulate a failed fetch.
        {
            let mut inner = reg.inner.lock().unwrap();
            inner.openrouter_cache = Some(Vec::new());
        }
        assert!(reg.openrouter_fetched());
        let all = reg.all_entries();
        // Still has Claude.
        assert!(all.iter().any(|e| e.provider == "claude"));
        // No OpenRouter (empty cache).
        assert_eq!(all.iter().filter(|e| e.provider == "openrouter").count(), 0);
    }

    #[test]
    fn injected_openrouter_entries_appear_in_all_entries() {
        let reg = ModelRegistry::new();
        let fake_entry = RegistryEntry {
            provider: "openrouter".to_string(),
            display: "Test Model (free)".to_string(),
            id: "test/test-model:free".to_string(),
            free: true,
            tool_use: true,
            context: 8192,
            coding: 0.7,
            price_in: 0.0,
            price_out: 0.0,
            weight: 0,
            caching: false,
            vision: false,
            price_known: true,
        };
        {
            let mut inner = reg.inner.lock().unwrap();
            inner.openrouter_cache = Some(vec![fake_entry.clone()]);
        }
        let all = reg.all_entries();
        let or_entries: Vec<_> = all.iter().filter(|e| e.provider == "openrouter").collect();
        assert_eq!(or_entries.len(), 1);
        assert_eq!(or_entries[0].id, "test/test-model:free");
    }

    // ── price_string deserializer ─────────────────────────────────────────────

    #[test]
    fn price_string_parses_string_zero() {
        let json = r#"{"prompt":"0","completion":"0"}"#;
        let p: OpenRouterPricing = serde_json::from_str(json).unwrap();
        assert_eq!(p.prompt, 0.0);
        assert_eq!(p.completion, 0.0);
    }

    #[test]
    fn price_string_parses_decimal_string() {
        let json = r#"{"prompt":"0.000000003","completion":"0.000000009"}"#;
        let p: OpenRouterPricing = serde_json::from_str(json).unwrap();
        assert!((p.prompt - 3e-9).abs() < 1e-15);
    }

    #[test]
    fn price_string_parses_numeric_value() {
        let json = r#"{"prompt":0.000005,"completion":0.000015}"#;
        let p: OpenRouterPricing = serde_json::from_str(json).unwrap();
        assert!((p.prompt - 5e-6).abs() < 1e-12);
    }

    // `registry_entry_serde_roundtrip` moved to
    // `camerata_api_types::model_registry::tests` along with `RegistryEntry`.

    // ── caching_heuristic ─────────────────────────────────────────────────────

    #[test]
    fn caching_heuristic_claude_provider_always_true() {
        // All claude-provider models are caching-capable (the subscription/CLI path).
        assert!(caching_heuristic("claude", "claude-fable-5"));
        assert!(caching_heuristic("claude", "claude-opus-5"));
        assert!(caching_heuristic("claude", "claude-sonnet-5"));
        assert!(caching_heuristic("claude", "claude-haiku-4-5-20251001"));
    }

    #[test]
    fn caching_heuristic_deepseek_openrouter_true() {
        assert!(caching_heuristic("openrouter", "deepseek/deepseek-r1"));
        assert!(caching_heuristic("openrouter", "deepseek/deepseek-chat"));
    }

    #[test]
    fn caching_heuristic_gemini_openrouter_true() {
        assert!(caching_heuristic(
            "openrouter",
            "google/gemini-2.0-flash-001"
        ));
        assert!(caching_heuristic("openrouter", "google/gemini-pro"));
    }

    #[test]
    fn caching_heuristic_anthropic_openrouter_true() {
        assert!(caching_heuristic(
            "openrouter",
            "anthropic/claude-3-5-sonnet"
        ));
    }

    #[test]
    fn caching_heuristic_random_openrouter_model_false() {
        assert!(!caching_heuristic(
            "openrouter",
            "meta-llama/llama-3.1-8b-instruct"
        ));
        assert!(!caching_heuristic("openrouter", "openai/gpt-4o"));
        assert!(!caching_heuristic("openrouter", "qwen/qwen3-235b-a22b"));
    }

    #[test]
    fn claude_entries_all_have_caching_true() {
        for e in claude_entries() {
            assert!(e.caching, "{} must have caching=true", e.id);
        }
    }

    // ── vision flag ───────────────────────────────────────────────────────────

    #[test]
    fn claude_4x_entries_all_have_vision_true() {
        // All four Claude models in the static catalog are multimodal.
        for e in claude_entries() {
            assert!(
                e.vision,
                "{} must have vision=true (all Claude 4.x models are multimodal)",
                e.id
            );
        }
    }

    #[test]
    fn openrouter_model_with_image_modality_has_vision_true() {
        // An OpenRouter model whose architecture.input_modalities includes "image"
        // must have vision=true after conversion.
        let raw = OpenRouterModelRaw {
            id: "minimax/minimax-01".to_string(),
            name: "MiniMax-01".to_string(),
            pricing: OpenRouterPricing {
                prompt: 0.0,
                completion: 0.0,
            },
            context_length: 1_000_000,
            supported_parameters: vec!["tools".to_string()],
            architecture: OpenRouterArchitecture {
                input_modalities: vec!["text".to_string(), "image".to_string()],
            },
        };
        let entry = raw.to_entry();
        assert!(
            entry.vision,
            "OpenRouter model with input_modalities=[text,image] must have vision=true"
        );
    }

    #[test]
    fn openrouter_model_without_image_modality_has_vision_false() {
        // A text-only OpenRouter model must have vision=false.
        let raw = OpenRouterModelRaw {
            id: "qwen/qwen3-235b:free".to_string(),
            name: "Qwen3 235B (free)".to_string(),
            pricing: OpenRouterPricing {
                prompt: 0.0,
                completion: 0.0,
            },
            context_length: 32_768,
            supported_parameters: vec!["tools".to_string()],
            architecture: OpenRouterArchitecture {
                input_modalities: vec!["text".to_string()],
            },
        };
        let entry = raw.to_entry();
        assert!(
            !entry.vision,
            "OpenRouter model with only text modality must have vision=false"
        );
    }

    #[test]
    fn openrouter_model_with_empty_modalities_has_vision_false() {
        // A model that omits the architecture block entirely (defaults to empty) must
        // have vision=false — no false positives from the default.
        let raw = OpenRouterModelRaw {
            id: "some/text-model".to_string(),
            name: "Text Model".to_string(),
            pricing: OpenRouterPricing {
                prompt: 0.0,
                completion: 0.0,
            },
            context_length: 8_192,
            supported_parameters: vec![],
            architecture: OpenRouterArchitecture::default(),
        };
        let entry = raw.to_entry();
        assert!(
            !entry.vision,
            "OpenRouter model with no modalities must have vision=false"
        );
    }

    // ── Provider-safety data: parsing, join, safe_providers_for ─────────────────

    /// A real (trimmed) `/api/v1/models/<id>/endpoints` response body, captured live
    /// 2026-08-06 against `deepseek/deepseek-chat` (see the design doc's "Pass 1
    /// landed" section for the full transcript). Exercises the real field names/shapes:
    /// `data.endpoints[].{provider_name,tag,pricing:{prompt,completion}}`.
    const SAMPLE_ENDPOINTS_JSON: &str = r#"{
        "data": {
            "id": "deepseek/deepseek-chat",
            "name": "DeepSeek: DeepSeek V3",
            "endpoints": [
                {
                    "name": "StreamLake | deepseek/deepseek-chat-v3",
                    "provider_name": "StreamLake",
                    "tag": "streamlake",
                    "pricing": {"prompt": "0.0000002574", "completion": "0.0000010287", "discount": 0.1}
                },
                {
                    "name": "DeepInfra | deepseek/deepseek-chat-v3",
                    "provider_name": "DeepInfra",
                    "tag": "deepinfra/fp4",
                    "pricing": {"prompt": "0.00000032", "completion": "0.00000089", "discount": 0}
                },
                {
                    "name": "Novita | deepseek/deepseek-chat-v3",
                    "provider_name": "Novita",
                    "tag": "novita/fp8",
                    "pricing": {"prompt": "0.0000004", "completion": "0.0000013", "discount": 0}
                }
            ]
        }
    }"#;

    /// A real (trimmed) `/api/frontend/v1/all-providers` response body, captured live
    /// 2026-08-06. Exercises the real field names: `data[].{slug,headquarters,
    /// dataPolicy:{training,retainsPrompts,retentionDays}}`. Includes DeepSeek's
    /// first-party listing (`training: true` — the training provider a safe list must
    /// exclude) and StreamLake (`retainsPrompts: true`, no `retentionDays` — the
    /// retaining-but-not-training provider a safe list must also exclude).
    const SAMPLE_ALL_PROVIDERS_JSON: &str = r#"{
        "data": [
            {
                "name": "DeepInfra",
                "slug": "deepinfra",
                "dataPolicy": {"training": false, "retainsPrompts": false},
                "headquarters": "US"
            },
            {
                "name": "Novita",
                "slug": "novita",
                "dataPolicy": {"training": false, "retainsPrompts": false},
                "headquarters": "US"
            },
            {
                "name": "StreamLake",
                "slug": "streamlake",
                "dataPolicy": {"training": false, "retainsPrompts": true}
            },
            {
                "name": "DeepSeek",
                "slug": "deepseek",
                "dataPolicy": {"training": true, "retainsPrompts": true}
            },
            {
                "name": "Cohere",
                "slug": "cohere",
                "dataPolicy": {"training": false, "retainsPrompts": true, "retentionDays": 30}
            }
        ]
    }"#;

    fn sample_policies() -> HashMap<String, ProviderPolicyRecord> {
        let resp: OpenRouterAllProvidersResp =
            serde_json::from_str(SAMPLE_ALL_PROVIDERS_JSON).unwrap();
        resp.data
            .into_iter()
            .map(|p| {
                (
                    p.slug,
                    ProviderPolicyRecord {
                        data_policy: p.data_policy,
                        region: p.headquarters,
                    },
                )
            })
            .collect()
    }

    fn sample_endpoints() -> Vec<OpenRouterEndpointRaw> {
        let resp: OpenRouterEndpointsResp = serde_json::from_str(SAMPLE_ENDPOINTS_JSON).unwrap();
        resp.data.endpoints
    }

    #[test]
    fn real_endpoints_response_parses_without_panicking() {
        let endpoints = sample_endpoints();
        assert_eq!(endpoints.len(), 3);
        assert_eq!(endpoints[0].provider_name, "StreamLake");
        assert_eq!(endpoints[0].tag.as_deref(), Some("streamlake"));
        assert_eq!(endpoints[1].tag.as_deref(), Some("deepinfra/fp4"));
    }

    #[test]
    fn real_all_providers_response_parses_without_panicking() {
        let policies = sample_policies();
        assert_eq!(policies.len(), 5);
        let deepinfra = policies.get("deepinfra").unwrap();
        assert!(!deepinfra.data_policy.training);
        assert!(!deepinfra.data_policy.retains_prompts);
        assert_eq!(deepinfra.region.as_deref(), Some("US"));
    }

    #[test]
    fn provider_slug_from_tag_splits_on_first_slash() {
        assert_eq!(provider_slug_from_tag("deepinfra/fp4"), "deepinfra");
        assert_eq!(provider_slug_from_tag("streamlake"), "streamlake");
        assert_eq!(
            provider_slug_from_tag("google-vertex/us-south1"),
            "google-vertex"
        );
    }

    #[test]
    fn join_produces_exactly_the_clean_providers_for_safe_set() {
        let endpoints = sample_endpoints();
        let policies = sample_policies();
        let joined = join_endpoints_with_policy(&endpoints, &policies);
        assert_eq!(joined.len(), 3);

        let safe = compute_safe_providers(&joined);
        assert_eq!(safe, vec!["deepinfra".to_string(), "novita".to_string()]);
    }

    /// A China-hosted / training provider (DeepSeek's own first-party endpoint) must be
    /// excluded from the safe set. Simulated by adding a fourth endpoint whose tag
    /// resolves to the `deepseek` slug (training=true in the sample policy catalog).
    #[test]
    fn training_provider_excluded_from_safe_set() {
        let mut endpoints = sample_endpoints();
        endpoints.push(OpenRouterEndpointRaw {
            provider_name: "DeepSeek".to_string(),
            tag: Some("deepseek".to_string()),
            pricing: OpenRouterPricing {
                prompt: 0.0000002,
                completion: 0.0000008,
            },
        });
        let policies = sample_policies();
        let joined = join_endpoints_with_policy(&endpoints, &policies);
        let safe = compute_safe_providers(&joined);
        assert!(
            !safe.contains(&"deepseek".to_string()),
            "training provider must never appear in the safe set: {safe:?}"
        );
        // The other two clean providers are still present.
        assert_eq!(safe, vec!["deepinfra".to_string(), "novita".to_string()]);
    }

    /// A retaining-but-not-training provider (StreamLake) is ALSO excluded — the safe
    /// bar is `training == false && retains_prompts == false`, not `training == false`
    /// alone.
    #[test]
    fn retaining_only_provider_excluded_from_safe_set() {
        let endpoints = sample_endpoints();
        let policies = sample_policies();
        let joined = join_endpoints_with_policy(&endpoints, &policies);
        let streamlake = joined
            .iter()
            .find(|e| e.provider_slug == "streamlake")
            .unwrap();
        assert!(streamlake.retains_prompts);
        assert!(!streamlake.training);
        assert!(!streamlake.is_safe());
        let safe = compute_safe_providers(&joined);
        assert!(!safe.contains(&"streamlake".to_string()));
    }

    /// Malformed/missing fields (no `tag` at all, or a `tag` whose slug isn't in the
    /// policy catalog) must not panic, and must resolve to UNSAFE — never silently safe.
    #[test]
    fn missing_tag_and_unknown_slug_are_excluded_not_panicking() {
        let endpoints = vec![
            OpenRouterEndpointRaw {
                provider_name: "No Tag Provider".to_string(),
                tag: None,
                pricing: OpenRouterPricing::default(),
            },
            OpenRouterEndpointRaw {
                provider_name: "Unknown Provider".to_string(),
                tag: Some("totally-unknown-slug/variant".to_string()),
                pricing: OpenRouterPricing::default(),
            },
        ];
        let policies = sample_policies();
        // Must not panic.
        let joined = join_endpoints_with_policy(&endpoints, &policies);
        assert_eq!(joined.len(), 2);
        for entry in &joined {
            assert!(
                !entry.is_safe(),
                "unknown/malformed provider `{}` must resolve to unsafe (fail-closed)",
                entry.provider_slug
            );
            assert!(entry.training && entry.retains_prompts);
        }
        let safe = compute_safe_providers(&joined);
        assert!(safe.is_empty());
    }

    #[test]
    fn empty_policy_catalog_makes_every_endpoint_unsafe() {
        // Simulates the all-providers fetch having failed (cached as an empty map).
        let endpoints = sample_endpoints();
        let joined = join_endpoints_with_policy(&endpoints, &HashMap::new());
        assert_eq!(joined.len(), 3);
        assert!(joined.iter().all(|e| !e.is_safe()));
        assert!(compute_safe_providers(&joined).is_empty());
    }

    #[test]
    fn compute_safe_providers_dedupes_and_sorts() {
        let entries = vec![
            ProviderEndpointInfo {
                provider_slug: "novita".to_string(),
                provider_name: "Novita".to_string(),
                region: None,
                training: false,
                retains_prompts: false,
                price_in: 1.0,
                price_out: 1.0,
            },
            ProviderEndpointInfo {
                provider_slug: "deepinfra".to_string(),
                provider_name: "DeepInfra".to_string(),
                region: None,
                training: false,
                retains_prompts: false,
                price_in: 1.0,
                price_out: 1.0,
            },
            // Duplicate slug (same provider serving via two variants/quantizations).
            ProviderEndpointInfo {
                provider_slug: "deepinfra".to_string(),
                provider_name: "DeepInfra (fp8)".to_string(),
                region: None,
                training: false,
                retains_prompts: false,
                price_in: 2.0,
                price_out: 2.0,
            },
        ];
        let safe = compute_safe_providers(&entries);
        assert_eq!(safe, vec!["deepinfra".to_string(), "novita".to_string()]);
    }

    // ── ModelRegistry.safe_providers_for / seed_provider_endpoints ─────────────

    #[test]
    fn safe_providers_for_unknown_before_any_fetch() {
        let reg = ModelRegistry::new();
        assert_eq!(reg.safe_providers_for("some/model"), SafeProviders::Unknown);
    }

    #[test]
    fn safe_providers_for_known_after_seeding() {
        let reg = ModelRegistry::new();
        let endpoints = join_endpoints_with_policy(&sample_endpoints(), &sample_policies());
        reg.seed_provider_endpoints("deepseek/deepseek-chat", endpoints);
        match reg.safe_providers_for("deepseek/deepseek-chat") {
            SafeProviders::Known(list) => {
                assert_eq!(list, vec!["deepinfra".to_string(), "novita".to_string()]);
            }
            SafeProviders::Unknown => panic!("expected Known after seeding"),
        }
        // A DIFFERENT model id, never seeded, is still Unknown.
        assert_eq!(
            reg.safe_providers_for("some/other-model"),
            SafeProviders::Unknown
        );
    }

    #[test]
    fn safe_providers_for_known_empty_when_seeded_with_zero_safe_providers() {
        let reg = ModelRegistry::new();
        // Seed with only unsafe providers.
        let joined = join_endpoints_with_policy(
            &[OpenRouterEndpointRaw {
                provider_name: "StreamLake".to_string(),
                tag: Some("streamlake".to_string()),
                pricing: OpenRouterPricing::default(),
            }],
            &sample_policies(),
        );
        reg.seed_provider_endpoints("all-unsafe/model", joined);
        assert_eq!(
            reg.safe_providers_for("all-unsafe/model"),
            SafeProviders::Known(vec![])
        );
    }

    #[tokio::test]
    async fn ensure_safe_providers_loaded_is_a_noop_read_when_already_cached() {
        // No network in this test: seed the cache directly, then call the lazy-load
        // wrapper — it must return the seeded value without attempting any I/O (which
        // would fail/hang in a sandboxed test run if it tried).
        let reg = ModelRegistry::new();
        let endpoints = join_endpoints_with_policy(&sample_endpoints(), &sample_policies());
        reg.seed_provider_endpoints("cached/model", endpoints);
        let result = reg.ensure_safe_providers_loaded(None, "cached/model").await;
        assert_eq!(
            result,
            SafeProviders::Known(vec!["deepinfra".to_string(), "novita".to_string()])
        );
    }

    // ── Feature A: live Anthropic `/v1/models` ──────────────────────────────────
    // See docs/design/2026-08-27_backend-safety-and-live-models.md.

    /// A trimmed, single-page `/v1/models` response shape, matching Anthropic's
    /// documented `data[].{id,display_name,created_at}` fields plus the top-level
    /// `has_more`/`last_id` pagination envelope.
    const SAMPLE_ANTHROPIC_MODELS_PAGE_1: &str = r#"{
        "data": [
            {"id": "claude-sonnet-5", "display_name": "Claude Sonnet 5", "created_at": "2026-01-01T00:00:00Z"},
            {"id": "claude-fable-5", "display_name": "Claude Fable 5", "created_at": "2026-06-01T00:00:00Z"}
        ],
        "has_more": true,
        "last_id": "claude-fable-5"
    }"#;

    const SAMPLE_ANTHROPIC_MODELS_PAGE_2: &str = r#"{
        "data": [
            {"id": "claude-brand-new-model", "display_name": "Claude Brand New", "created_at": "2026-08-20T00:00:00Z"}
        ],
        "has_more": false
    }"#;

    /// `fetch_anthropic_models_from` follows `has_more`/`last_id` across pages: page 2 is
    /// requested with `after_id` = page 1's `last_id`, and the entries of BOTH pages come back
    /// in order. (This is the consumer of `SAMPLE_ANTHROPIC_MODELS_PAGE_2`.)
    #[tokio::test]
    async fn fetch_anthropic_models_follows_pagination_across_pages() {
        use wiremock::matchers::{header, method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        // Page 2 only matches when `after_id` is present; higher priority (lower number) so it
        // wins over the catch-all page-1 mock for that request.
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .and(query_param("after_id", "claude-fable-5"))
            .and(header("x-api-key", "sk-test"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(SAMPLE_ANTHROPIC_MODELS_PAGE_2, "application/json"),
            )
            .with_priority(1)
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(SAMPLE_ANTHROPIC_MODELS_PAGE_1, "application/json"),
            )
            .with_priority(5)
            .expect(1)
            .mount(&server)
            .await;

        let url = format!("{}/v1/models", server.uri());
        let entries = fetch_anthropic_models_from(&url, "sk-test")
            .await
            .expect("both pages fetch");
        let ids: Vec<&str> = entries.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "claude-sonnet-5",
                "claude-fable-5",
                "claude-brand-new-model"
            ],
            "entries of page 1 then page 2, in order"
        );
        let brand_new = entries.last().expect("page 2 entry");
        assert!(
            !brand_new.price_known,
            "an id absent from the static catalog is marked price-unknown, not free"
        );
    }

    /// `has_more: true` with no `last_id` is malformed: pagination must stop after the one
    /// page rather than re-requesting the same first page until the page cap.
    #[tokio::test]
    async fn fetch_anthropic_models_stops_when_has_more_lacks_last_id() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/v1/models"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(
                r#"{"data": [{"id": "claude-sonnet-5", "display_name": "Claude Sonnet 5"}], "has_more": true}"#,
                "application/json",
            ))
            .expect(1)
            .mount(&server)
            .await;

        let url = format!("{}/v1/models", server.uri());
        let entries = fetch_anthropic_models_from(&url, "sk-test")
            .await
            .expect("one page fetched");
        assert_eq!(entries.len(), 1);
    }

    /// A non-2xx response is an error (the caller keeps the static catalog), not an empty list.
    #[tokio::test]
    async fn fetch_anthropic_models_errors_on_non_success_status() {
        use wiremock::matchers::method;
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;

        let url = format!("{}/v1/models", server.uri());
        let err = fetch_anthropic_models_from(&url, "bad-key")
            .await
            .expect_err("401 must surface as an error");
        assert!(err.to_string().contains("401"), "error was: {err}");
    }

    #[test]
    fn anthropic_models_response_parses_known_shape() {
        let resp: AnthropicModelsResp =
            serde_json::from_str(SAMPLE_ANTHROPIC_MODELS_PAGE_1).unwrap();
        assert_eq!(resp.data.len(), 2);
        assert_eq!(resp.data[0].id, "claude-sonnet-5");
        assert_eq!(
            resp.data[0].display_name.as_deref(),
            Some("Claude Sonnet 5")
        );
        assert!(resp.has_more);
        assert_eq!(resp.last_id.as_deref(), Some("claude-fable-5"));
    }

    #[test]
    fn anthropic_model_missing_display_name_falls_back_to_id() {
        let json = r#"{"id": "claude-mystery-model"}"#;
        let raw: AnthropicModelRaw = serde_json::from_str(json).unwrap();
        let entry = raw.to_entry();
        assert_eq!(
            entry.display, "claude-mystery-model",
            "no display_name -> falls back to id"
        );
    }

    #[test]
    fn anthropic_models_response_missing_has_more_defaults_to_false() {
        // A response omitting `has_more` entirely must not be treated as "more pages
        // follow" (which would send a spurious extra request or, worse, loop).
        let json = r#"{"data": [{"id": "claude-sonnet-5", "display_name": "Claude Sonnet 5"}]}"#;
        let resp: AnthropicModelsResp = serde_json::from_str(json).unwrap();
        assert!(!resp.has_more);
        assert_eq!(resp.last_id, None);
    }

    // ── Price join ────────────────────────────────────────────────────────────

    #[test]
    fn known_claude_id_joins_price_context_weight_from_static_catalog() {
        let raw: AnthropicModelRaw =
            serde_json::from_str(r#"{"id": "claude-opus-5", "display_name": "Claude Opus 5"}"#)
                .unwrap();
        let entry = raw.to_entry();
        assert_eq!(entry.provider, "claude");
        assert!(
            entry.price_known,
            "opus-5 is in the static catalog: price must be known"
        );
        assert_eq!(entry.price_in, 5.0);
        assert_eq!(entry.price_out, 25.0);
        assert_eq!(entry.context, 1_000_000);
        assert_eq!(entry.weight, 10);
        assert!(entry.tool_use);
        assert!(entry.caching);
        assert!(entry.vision);
        assert!(!entry.free);
    }

    #[test]
    fn unknown_claude_id_marks_price_unknown_not_zero_as_free() {
        // A model Anthropic serves this account that isn't in Camerata's hardcoded catalog
        // yet (e.g. brand new, ahead of a Camerata update) must be selectable but marked
        // price_known=false — never silently priced at $0 as if it were free.
        let raw: AnthropicModelRaw = serde_json::from_str(
            r#"{"id": "claude-brand-new-model", "display_name": "Claude Brand New"}"#,
        )
        .unwrap();
        let entry = raw.to_entry();
        assert_eq!(entry.id, "claude-brand-new-model");
        assert!(
            !entry.price_known,
            "id absent from the static catalog: price must be UNKNOWN"
        );
        assert_eq!(entry.price_in, 0.0);
        assert_eq!(entry.price_out, 0.0);
        assert!(
            !entry.free,
            "unknown price is NOT the same as free — must stay false"
        );
        // Still fully selectable: tool-use/caching/vision assumptions hold for the whole
        // Claude family regardless of catalog presence.
        assert!(entry.tool_use);
        assert!(entry.caching);
        assert!(entry.vision);
    }

    #[test]
    fn price_join_for_claude_id_finds_every_static_model() {
        for id in [
            "claude-fable-5-2",
            "claude-fable-5-1",
            "claude-fable-5",
            "claude-opus-5-5",
            "claude-opus-5",
            "claude-sonnet-5-5",
            "claude-sonnet-5",
            "claude-haiku-5-5",
            "claude-haiku-4-5-20251001",
        ] {
            assert!(
                price_join_for_claude_id(id).is_some(),
                "{id} must resolve against the static catalog"
            );
        }
        assert!(price_join_for_claude_id("totally-unknown-id").is_none());
    }

    // ── ModelRegistry: Anthropic cache + backend-aware selection ────────────────

    #[test]
    fn anthropic_not_fetched_before_any_refresh() {
        let reg = ModelRegistry::new();
        assert!(!reg.anthropic_fetched());
    }

    #[test]
    fn seeding_anthropic_entries_marks_fetched() {
        let reg = ModelRegistry::new();
        reg.seed_anthropic_entries(vec![live_claude_entry(
            "claude-sonnet-5",
            "Claude Sonnet 5",
        )]);
        assert!(reg.anthropic_fetched());
    }

    /// The core Feature-A selection contract: CLI backend (or API with
    /// `use_live_anthropic=false`) ALWAYS gets the hardcoded catalog, regardless of what's
    /// cached — the live list must never leak into a context that didn't ask for it.
    #[test]
    fn cli_backend_always_uses_hardcoded_catalog_even_with_live_cache_present() {
        let reg = ModelRegistry::new();
        reg.seed_anthropic_entries(vec![live_claude_entry("claude-sonnet-5", "Live Sonnet")]);
        let entries = reg.claude_entries_for_backend(false);
        assert_eq!(
            entries,
            claude_entries(),
            "CLI/non-live path must equal the hardcoded catalog exactly"
        );
        assert!(!entries.iter().any(|e| e.display == "Live Sonnet"));
    }

    /// API backend with a successful, non-empty live fetch: the picker must serve the LIVE
    /// list, not the hardcoded one — this is the whole point of Feature A (a model the
    /// hardcoded list doesn't know about yet, e.g. `claude-fable-5` availability, must
    /// still show up).
    #[test]
    fn api_backend_with_live_cache_uses_live_list() {
        let reg = ModelRegistry::new();
        reg.seed_anthropic_entries(vec![
            live_claude_entry("claude-sonnet-5", "Live Sonnet"),
            live_claude_entry("claude-brand-new-model", "Brand New"),
        ]);
        let entries = reg.claude_entries_for_backend(true);
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().any(|e| e.id == "claude-brand-new-model"));
        assert!(
            !entries.iter().any(|e| e.id == "claude-opus-5"),
            "the live list, not a union with the hardcoded catalog, is what's shown"
        );
    }

    /// Fail-soft floor: API backend requested, but the live fetch was never attempted (no
    /// key, fresh install) — must fall back to the hardcoded catalog, not an empty list.
    #[test]
    fn api_backend_with_no_live_cache_falls_back_to_hardcoded() {
        let reg = ModelRegistry::new();
        let entries = reg.claude_entries_for_backend(true);
        assert_eq!(entries, claude_entries());
    }

    /// Fail-soft floor: API backend requested, a fetch WAS attempted but failed (bad key /
    /// network error), leaving the cache at `Some([])` — must still fall back to the
    /// hardcoded catalog, not show an empty Claude picker.
    #[test]
    fn api_backend_with_failed_live_fetch_falls_back_to_hardcoded() {
        let reg = ModelRegistry::new();
        reg.seed_anthropic_entries(vec![]); // simulates a fetch that failed or returned zero
        assert!(
            reg.anthropic_fetched(),
            "a failed fetch still marks fetched=true"
        );
        let entries = reg.claude_entries_for_backend(true);
        assert_eq!(
            entries,
            claude_entries(),
            "empty live cache must fall back to hardcoded, never render empty"
        );
    }

    /// `entries_for_backend` combines the backend-aware Claude portion with the (backend-
    /// independent) cached OpenRouter portion, exactly like `all_entries` does for the
    /// hardcoded-only path.
    #[test]
    fn entries_for_backend_includes_openrouter_alongside_live_claude() {
        let reg = ModelRegistry::new();
        reg.seed_anthropic_entries(vec![live_claude_entry("claude-sonnet-5", "Live Sonnet")]);
        reg.seed_openrouter_entries(vec![RegistryEntry {
            provider: "openrouter".to_string(),
            display: "Qwen3 Coder (free)".to_string(),
            id: "qwen/qwen3-coder:free".to_string(),
            free: true,
            tool_use: true,
            context: 32_768,
            coding: 1.0,
            price_in: 0.0,
            price_out: 0.0,
            weight: 0,
            caching: false,
            vision: false,
            price_known: true,
        }]);
        let entries = reg.entries_for_backend(true);
        assert_eq!(entries.len(), 2);
        assert!(entries
            .iter()
            .any(|e| e.provider == "claude" && e.display == "Live Sonnet"));
        assert!(entries.iter().any(|e| e.provider == "openrouter"));
    }

    /// `all_entries()` (used by the subscription-quota cascade and driver cost lookups —
    /// Feature-B-adjacent call sites explicitly out of scope for this change) must stay on
    /// the hardcoded catalog even after a live Anthropic cache is populated — only
    /// `entries_for_backend`/`claude_entries_for_backend` vary by backend.
    #[test]
    fn all_entries_unaffected_by_live_anthropic_cache() {
        let reg = ModelRegistry::new();
        reg.seed_anthropic_entries(vec![live_claude_entry(
            "claude-brand-new-model",
            "Brand New",
        )]);
        let entries = reg.all_entries();
        assert!(
            !entries.iter().any(|e| e.id == "claude-brand-new-model"),
            "all_entries must not pick up the live cache"
        );
        assert_eq!(
            entries.iter().filter(|e| e.provider == "claude").count(),
            claude_entries().len(),
            "all_entries' Claude portion stays exactly the hardcoded catalog"
        );
    }

    /// Test helper: a minimal live-fetched-shaped Claude entry (as `AnthropicModelRaw::
    /// to_entry` would produce for an id NOT in the static catalog — price/context/weight
    /// zeroed, price_known=false), used to distinguish "this came from the live cache" from
    /// "this came from claude_entries()" in the assertions above via its display string.
    fn live_claude_entry(id: &str, display: &str) -> RegistryEntry {
        RegistryEntry {
            provider: "claude".to_string(),
            display: display.to_string(),
            id: id.to_string(),
            free: false,
            tool_use: true,
            context: 0,
            coding: 1.0,
            price_in: 0.0,
            price_out: 0.0,
            weight: 0,
            caching: true,
            vision: true,
            price_known: false,
        }
    }

    // ── Newer models: catalog data, rates, request shape ─────────────────────────

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-12
    }

    #[test]
    fn newer_models_carry_the_verified_prices_context_and_output_limits() {
        // (id, in, out, context, max_output)
        for (id, pin, pout, ctx, max_out) in [
            ("claude-fable-5-2", 8.0, 40.0, 1_000_000, 128_000),
            ("claude-fable-5-1", 10.0, 50.0, 1_000_000, 128_000),
            ("claude-opus-5-5", 4.0, 20.0, 1_000_000, 128_000),
            ("claude-sonnet-5-5", 2.0, 10.0, 1_000_000, 128_000),
            ("claude-haiku-5-5", 0.10, 0.50, 1_000_000, 128_000),
        ] {
            let e = registry_entry_for(id).unwrap_or_else(|| panic!("{id} missing"));
            assert!(close(e.price_in, pin) && close(e.price_out, pout), "{id}");
            assert_eq!(e.context, ctx, "{id}");
            assert_eq!(e.max_output, max_out, "{id}");
        }
    }

    /// Fable 5.2 is its own entry beside 5.1 (saved runs and explicit choices still name 5.1),
    /// with 5.1's behaviour flags and its own prices.
    #[test]
    fn fable_5_2_is_listed_with_its_own_prices_and_5_1s_request_shape() {
        let e = registry_entry_for("claude-fable-5-2").expect("5.2 listed");
        assert_eq!(e.display, "Fable 5.2");
        assert!(close(e.price_in, 8.0) && close(e.price_out, 40.0));
        assert_eq!(e.cache_read_price, Some(0.20));
        assert_eq!(
            e.shape,
            registry_entry_for("claude-fable-5-1").unwrap().shape
        );
        assert!(e.shape.no_forced_tool_choice && e.shape.strict_params);
        // The older entry is kept at its own list price.
        assert!(close(
            registry_entry_for("claude-fable-5-1").unwrap().price_in,
            10.0
        ));
    }

    /// 5.2 bills 5-minute writes at $10, 1-hour writes at $16 (1.25x and 2x of $8).
    #[test]
    fn fable_5_2_cache_write_rates() {
        let r = rates_for("claude-fable-5-2", 1000).unwrap();
        assert!(close(r.cache_write_5m * 1e6, 10.0));
        assert!(close(r.cache_write_1h * 1e6, 16.0));
    }

    /// 5.2 rejects a forced tool_choice and sampling params, like 5.1.
    #[test]
    fn fable_5_2_conform_strips_forced_tool_choice_and_sampling() {
        let mut b = hostile_body();
        conform_messages_body("claude-fable-5-2", &mut b);
        assert_eq!(b["tool_choice"], serde_json::json!({"type": "auto"}));
        for k in ["temperature", "top_p", "top_k"] {
            assert!(b.get(k).is_none(), "{k}");
        }
    }

    /// A stage sizes its runaway guard from the model's own output limit, and sends an effort
    /// only where the model takes one.
    #[test]
    fn the_registry_answers_what_a_model_can_write_and_whether_it_takes_an_effort() {
        for id in [
            "claude-fable-5-2",
            "claude-fable-5-1",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
        ] {
            assert_eq!(max_output_for(id), Some(128_000), "{id}");
            assert!(accepts_effort(id), "{id}");
        }
        // A dated alias resolves like its base.
        assert_eq!(max_output_for("claude-sonnet-5-5-20261001"), Some(128_000));
        // Listed without a figure, or not listed: no limit is claimed, and no effort is sent.
        assert_eq!(max_output_for("claude-haiku-4-5-20251001"), None);
        assert_eq!(max_output_for("claude-unheard-of-9"), None);
        assert!(!accepts_effort("claude-haiku-4-5-20251001"));
        assert!(!accepts_effort("claude-unheard-of-9"));
    }

    #[test]
    fn the_context_window_is_the_registrys_figure_and_unknown_models_have_none() {
        assert_eq!(context_window_for("claude-sonnet-5-5"), Some(1_000_000));
        assert_eq!(
            context_window_for("claude-sonnet-5-5-20261001"),
            Some(1_000_000)
        );
        assert_eq!(
            context_window_for("claude-haiku-4-5-20251001"),
            Some(200_000)
        );
        assert_eq!(context_window_for("claude-unheard-of-9"), None);
    }

    #[test]
    fn weights_follow_the_tier_and_price_ordering() {
        let w = |id: &str| registry_entry_for(id).unwrap().weight;
        // 5.2 lists at $8 / $40 against 5.1's $10 / $50, so it weighs less, still above Opus.
        assert!(w("claude-fable-5-2") <= w("claude-fable-5-1"));
        assert!(w("claude-fable-5-2") > w("claude-opus-5-5"));
        assert!(w("claude-fable-5-1") >= w("claude-fable-5"));
        assert!(w("claude-opus-5-5") <= w("claude-opus-5"));
        assert!(w("claude-opus-5-5") > w("claude-sonnet-5-5"));
        assert!(w("claude-sonnet-5-5") > w("claude-haiku-5-5"));
        assert!(w("claude-fable-5-1") > w("claude-opus-5-5"));
        assert!(w("claude-haiku-5-5") >= 1);
    }

    #[test]
    fn cache_read_is_per_model_falling_back_to_a_tenth_of_input() {
        let per_m = |id: &str, toks: u64| rates_for(id, toks).unwrap().cache_read * 1_000_000.0;
        assert!(close(per_m("claude-fable-5-2", 1000), 0.20), "0.025x of $8");
        assert!(
            close(per_m("claude-fable-5-1", 1000), 0.25),
            "0.025x of $10"
        );
        assert!(close(per_m("claude-opus-5-5", 1000), 0.20), "0.05x of $4");
        assert!(close(per_m("claude-sonnet-5-5", 1000), 0.20), "0.1x of $2");
        // No override: the 0.1x fallback, for old and new models alike.
        assert!(close(per_m("claude-opus-5", 1000), 0.50));
        assert!(close(per_m("claude-sonnet-5", 1000), 0.20));
        assert!(close(per_m("claude-haiku-5-5", 1000), 0.01));
    }

    #[test]
    fn cache_write_rates_are_1_25x_and_2x_input() {
        let r = rates_for("claude-opus-5-5", 1000).unwrap();
        assert!(close(r.cache_write_5m, r.input * 1.25));
        assert!(close(r.cache_write_1h, r.input * 2.0));
    }

    #[test]
    fn rates_are_per_token_not_per_million() {
        let r = rates_for("claude-sonnet-5-5", 1000).unwrap();
        assert!(close(r.input, 2.0 / 1_000_000.0));
        assert!(close(r.output, 10.0 / 1_000_000.0));
    }

    #[test]
    fn haiku_5_5_switches_to_the_long_prompt_tier_above_100k() {
        let at = |toks: u64| rates_for("claude-haiku-5-5", toks).unwrap();
        // Up to and including 100K: the base tier.
        for toks in [0, 1, 100_000] {
            let r = at(toks);
            assert!(close(r.input * 1e6, 0.10), "{toks}");
            assert!(close(r.output * 1e6, 0.50), "{toks}");
        }
        // Beyond it: the whole request moves to the higher rates, and the 0.1x cache-read
        // fallback follows the tier input.
        let r = at(100_001);
        assert!(close(r.input * 1e6, 0.50));
        assert!(close(r.output * 1e6, 2.50));
        assert!(close(r.cache_read * 1e6, 0.05));
        assert!(close(r.cache_write_5m * 1e6, 0.625));
    }

    #[test]
    fn models_without_a_tier_ignore_prompt_size() {
        assert_eq!(
            rates_for("claude-opus-5-5", 10),
            rates_for("claude-opus-5-5", 900_000)
        );
    }

    #[test]
    fn rates_for_unknown_model_is_none_and_dated_aliases_resolve() {
        assert!(rates_for("totally-unknown-id", 10).is_none());
        assert_eq!(
            rates_for("claude-opus-5-5-20261001", 10),
            rates_for("claude-opus-5-5", 10)
        );
        // The existing dated haiku id still resolves exactly, not via the alias path.
        assert!(rates_for("claude-haiku-4-5-20251001", 10).is_some());
        // `-5` is a version, not a date: no stripping.
        assert!(registry_entry_for("claude-opus-5-9").is_none());
    }

    /// A body carrying EVERY field the strict models reject.
    fn hostile_body() -> serde_json::Value {
        serde_json::json!({
            "model": "m",
            "max_tokens": 100,
            "temperature": 0.2,
            "top_p": 0.9,
            "top_k": 40,
            "thinking": {"type": "enabled", "budget_tokens": 2000},
            "tool_choice": {"type": "tool", "name": "x"},
            "messages": [
                {"role": "user", "content": "q"},
                {"role": "assistant", "content": "{"}
            ]
        })
    }

    #[test]
    fn conform_strips_everything_the_strict_models_reject() {
        for id in [
            "claude-fable-5-2",
            "claude-fable-5-1",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
        ] {
            let mut b = hostile_body();
            conform_messages_body(id, &mut b);
            for k in ["thinking", "temperature", "top_p", "top_k"] {
                assert!(b.get(k).is_none(), "{id}: {k}");
            }
            assert_eq!(b["messages"].as_array().unwrap().len(), 1, "{id}: prefill");
            assert_eq!(b["messages"][0]["role"], "user", "{id}");
            // Haiku 5.5 still accepts forced tool use; the other three do not.
            if id == "claude-haiku-5-5" {
                assert_eq!(b["tool_choice"]["type"], "tool", "{id}");
            } else {
                assert_eq!(
                    b["tool_choice"],
                    serde_json::json!({"type": "auto"}),
                    "{id}"
                );
            }
        }
    }

    fn with_thinking(ty: serde_json::Value, effort: Option<&str>) -> serde_json::Value {
        let mut b = hostile_body();
        b["thinking"] = ty;
        if let Some(e) = effort {
            b["output_config"] = serde_json::json!({ "effort": e });
        }
        b
    }

    fn disabled() -> serde_json::Value {
        serde_json::json!({"type": "disabled"})
    }

    /// Fable 5: rejects budget thinking, sampling params, prefill AND `thinking: disabled`
    /// (omit instead); ACCEPTS forced tool_choice (only Fable 5.1 rejects it).
    #[test]
    fn fable_5_strips_exactly_what_it_rejects() {
        let mut b = hostile_body();
        conform_messages_body("claude-fable-5", &mut b);
        for k in ["thinking", "temperature", "top_p", "top_k"] {
            assert!(b.get(k).is_none(), "{k}");
        }
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
        assert_eq!(
            b["tool_choice"]["type"], "tool",
            "forced tool_choice is accepted"
        );
        let mut d = with_thinking(disabled(), None);
        conform_messages_body("claude-fable-5", &mut d);
        assert!(d.get("thinking").is_none(), "disabled is omitted, not sent");
    }

    /// Opus 5: rejects budget thinking, sampling params and prefill; ACCEPTS forced
    /// tool_choice; accepts `thinking: disabled` only at effort high or below.
    #[test]
    fn opus_5_strips_exactly_what_it_rejects() {
        let mut b = hostile_body();
        conform_messages_body("claude-opus-5", &mut b);
        for k in ["thinking", "temperature", "top_p", "top_k"] {
            assert!(b.get(k).is_none(), "{k}");
        }
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
        assert_eq!(
            b["tool_choice"]["type"], "tool",
            "forced tool_choice is accepted"
        );
        for effort in [None, Some("low"), Some("medium"), Some("high")] {
            let mut d = with_thinking(disabled(), effort);
            conform_messages_body("claude-opus-5", &mut d);
            assert_eq!(
                d["thinking"],
                disabled(),
                "disabled kept at effort {effort:?}"
            );
        }
        for effort in ["xhigh", "max"] {
            let mut d = with_thinking(disabled(), Some(effort));
            conform_messages_body("claude-opus-5", &mut d);
            assert!(d.get("thinking").is_none(), "disabled dropped at {effort}");
        }
    }

    /// Sonnet 5: rejects budget thinking, sampling params and prefill; ACCEPTS
    /// `thinking: disabled` and forced tool_choice.
    #[test]
    fn sonnet_5_strips_exactly_what_it_rejects() {
        let mut b = hostile_body();
        conform_messages_body("claude-sonnet-5", &mut b);
        for k in ["thinking", "temperature", "top_p", "top_k"] {
            assert!(b.get(k).is_none(), "{k}");
        }
        assert_eq!(b["messages"].as_array().unwrap().len(), 1);
        assert_eq!(b["tool_choice"]["type"], "tool");
        let mut d = with_thinking(disabled(), Some("max"));
        conform_messages_body("claude-sonnet-5", &mut d);
        assert_eq!(d["thinking"], disabled());
    }

    /// The fix stage's default model is in the catalog, priced, and the name the cockpit and CLI
    /// derive from its id is the registry's own display name with the vendor prefix.
    #[test]
    fn the_fix_stage_default_model_is_catalogued_and_named_consistently() {
        let id = camerata_api_types::project::FIX_STAGE_HAIKU_MODEL;
        let entry =
            registry_entry_for(id).expect("the fix stage's default model is in the registry");
        assert!(entry.price_in > 0.0 && entry.price_out > 0.0);
        assert_eq!(
            camerata_api_types::project::fix_stage_haiku_display_name(),
            format!("Claude {}", entry.display)
        );
    }

    /// Haiku 5.5 accepts `thinking: disabled` at effort high (the effort we set) but not above.
    #[test]
    fn haiku_5_5_keeps_disabled_thinking_only_up_to_high_effort() {
        let mut d = with_thinking(disabled(), None);
        d.as_object_mut().unwrap().remove("output_config");
        conform_messages_body("claude-haiku-5-5", &mut d);
        assert_eq!(d["output_config"]["effort"], "high");
        assert_eq!(d["thinking"], disabled());
        let mut hi = with_thinking(disabled(), Some("xhigh"));
        conform_messages_body("claude-haiku-5-5", &mut hi);
        assert!(hi.get("thinking").is_none());
    }

    /// The other three newest models reject disabled thinking at any effort.
    #[test]
    fn newest_models_reject_disabled_thinking_outright() {
        for id in [
            "claude-fable-5-2",
            "claude-fable-5-1",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
        ] {
            let mut d = with_thinking(disabled(), Some("low"));
            conform_messages_body(id, &mut d);
            assert!(d.get("thinking").is_none(), "{id}");
        }
    }

    /// Models older than the 5.x line are not touched at all.
    #[test]
    fn conform_leaves_4x_models_untouched() {
        for id in ["claude-haiku-4-5-20251001", "claude-haiku-4-5"] {
            let mut b = hostile_body();
            conform_messages_body(id, &mut b);
            assert_eq!(b, hostile_body(), "{id} must be passed through unchanged");
        }
    }

    #[test]
    fn undated_and_dated_ids_resolve_to_the_same_entry_and_price() {
        let dated = registry_entry_for("claude-haiku-4-5-20251001").unwrap();
        let undated = registry_entry_for("claude-haiku-4-5").unwrap();
        assert_eq!(dated.id, undated.id);
        assert!(price_join_for_claude_id("claude-haiku-4-5").is_some());
        assert!(rates_for("claude-haiku-4-5", 10).is_some());
        // A dated snapshot of a model whose catalog id is undated also resolves.
        assert_eq!(
            registry_entry_for("claude-sonnet-5-20261001").unwrap().id,
            "claude-sonnet-5"
        );
        // A near-miss id does not.
        assert!(registry_entry_for("claude-haiku-4").is_none());
    }

    #[test]
    fn stripping_warns_once_per_model_and_field_set() {
        let model = "claude-warn-once-probe";
        assert!(warn_stripped_once(model, &["thinking"]), "first time warns");
        assert!(
            !warn_stripped_once(model, &["thinking"]),
            "repeat is silent"
        );
        assert!(
            warn_stripped_once(model, &["thinking", "temperature"]),
            "a different field set warns again"
        );
    }

    #[test]
    fn conform_unknown_model_strips_rejectable_fields_but_adds_nothing() {
        let mut b = hostile_body();
        conform_messages_body("claude-from-the-future", &mut b);
        assert!(b.get("thinking").is_none() && b.get("temperature").is_none());
        assert!(b.get("output_config").is_none());
    }

    #[test]
    fn conform_sets_high_effort_only_where_the_default_is_medium_and_merges() {
        for (id, expect) in [
            ("claude-opus-5-5", true),
            ("claude-haiku-5-5", true),
            ("claude-sonnet-5-5", false),
            ("claude-fable-5-2", false),
            ("claude-fable-5-1", false),
        ] {
            let mut b = serde_json::json!({"messages": [{"role": "user", "content": "q"}]});
            conform_messages_body(id, &mut b);
            assert_eq!(b.get("output_config").is_some(), expect, "{id}");
            if expect {
                assert_eq!(b["output_config"]["effort"], "high", "{id}");
            }
        }
        // Merges into an existing output_config instead of replacing it.
        let mut b = serde_json::json!({
            "messages": [{"role": "user", "content": "q"}],
            "output_config": {"format": {"type": "json_schema"}}
        });
        conform_messages_body("claude-opus-5-5", &mut b);
        assert_eq!(b["output_config"]["effort"], "high");
        assert_eq!(b["output_config"]["format"]["type"], "json_schema");
    }

    #[test]
    fn conform_keeps_an_effort_the_caller_chose() {
        let mut b = serde_json::json!({
            "messages": [{"role": "user", "content": "q"}],
            "output_config": {"effort": "low"}
        });
        conform_messages_body("claude-haiku-5-5", &mut b);
        assert_eq!(b["output_config"]["effort"], "low");
    }

    #[test]
    fn conform_is_idempotent() {
        let mut once = hostile_body();
        conform_messages_body("claude-opus-5-5", &mut once);
        let mut twice = once.clone();
        conform_messages_body("claude-opus-5-5", &mut twice);
        assert_eq!(once, twice);
    }
}
