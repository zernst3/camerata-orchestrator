use super::*;

/// Price a reply that carries no dollar figure at the model the request NAMED.
///
/// A Message Batches result row is priced by the model id the API echoes in it
/// ([`parse_batch_results_jsonl`]), and the parser cannot know what was requested. Should the API
/// echo an id the model registry does not price (a snapshot or variant name the catalog has no
/// entry for), the row's cost would be unknown, and a spend limit that cannot cost a call admits
/// nothing more: the run would stop with the limit unspent. The request named a model the
/// pre-flight checked for a price, and the call was billed as that model, so its list price is
/// the figure to use. Cache writes are priced at `basis`'s TTL (the row's own 1-hour split is
/// not kept on the response).
///
/// Returns the echoed id when the fallback was applied; the response keeps it as `model` so the
/// ledger records what the API said ran, and the caller notes both ids. `None` when the reply
/// already carried a cost, named the requested model itself, lacks token counts, or the requested
/// model is unpriced too (the cost stays unknown, and the limit stops the run as before).
pub fn price_as_requested(
    resp: &mut LlmResponse,
    requested_model: &str,
    basis: PriceBasis,
) -> Option<String> {
    if resp.cost_usd.is_some() {
        return None;
    }
    let requested = requested_model.trim();
    if requested.is_empty() || requested == resp.model {
        return None;
    }
    let cost = usage_cost_usd(
        requested,
        &CallUsage {
            input: resp.input_tokens,
            output: resp.output_tokens,
            cache_read: resp.cache_read_input_tokens,
            cache_creation: resp.cache_creation_input_tokens,
            cache_creation_1h: None,
        },
        basis,
    )?;
    resp.cost_usd = Some(cost);
    Some(resp.model.clone())
}

pub(super) fn usage_tokens(usage: &serde_json::Value) -> (Option<u64>, Option<u64>, u64, u64) {
    let base = usage["input_tokens"].as_u64();
    let cache_read = usage["cache_read_input_tokens"].as_u64().unwrap_or(0);
    let cache_create = usage["cache_creation_input_tokens"].as_u64().unwrap_or(0);
    let input = base.map(|i| i + cache_read + cache_create);
    let output = usage["output_tokens"].as_u64();
    (input, output, cache_read, cache_create)
}

/// Whether `model_id` has a list price in the model registry (the exact id, a dated snapshot of
/// it, or the undated alias of a dated entry, the one resolution [`rates_for`] uses). The
/// spend-cap refusal for an unpriced model asks this, so a model the cost arithmetic CAN price
/// is never refused as unpriced.
pub fn is_priced(model_id: &str) -> bool {
    crate::model_registry::registry_entry_for(model_id)
        .is_some_and(|e| e.price_in > 0.0 && e.price_out > 0.0)
}

/// Dollars to whole micro-dollars, ROUNDED UP, for anything that feeds a spend cap: flooring
/// would let a run that is a fraction of a micro-dollar over the limit read as under it. The
/// product is first rounded to the nearest nano-dollar so float noise (`0.25 * 1e6` landing a
/// hair above `250000`) cannot add a phantom micro-dollar.
pub fn usd_to_micro_ceil(usd: f64) -> u64 {
    let micro = usd * 1_000_000.0;
    ((micro * 1_000.0).round() / 1_000.0).ceil().max(0.0) as u64
}

/// How a call was billed, which decides the multipliers [`compute_cost_usd`] applies on top of
/// the list price. Both facts are properties of the REQUEST, known when it is built, so the
/// caller states them rather than the arithmetic guessing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriceBasis {
    /// The call was an item of a Message Batch: every token (input, output, cache write and
    /// cache read) is billed at [`BATCH_MULT`] of the real-time price.
    pub batch: bool,
    /// The prompt-cache TTL the request asked for; it sets the cache-WRITE multiplier.
    pub cache_ttl: CacheTtl,
}

impl PriceBasis {
    /// A real-time `/v1/messages` call with the TTL the transport will request
    /// ([`CacheTtl::from_env`]).
    pub fn realtime() -> Self {
        Self {
            batch: false,
            cache_ttl: CacheTtl::from_env(),
        }
    }

    /// The basis a finished response was billed on, read from the backend that produced it
    /// (`api/batch` is a Message Batch item at [`BATCH_CACHE_TTL`]). For pricing a response that
    /// reports tokens but no dollar figure.
    pub fn for_response(r: &LlmResponse) -> Self {
        if r.backend == "api/batch" {
            Self::batch(BATCH_CACHE_TTL)
        } else {
            Self::realtime()
        }
    }

    /// A Message Batch item with the TTL its request carried.
    pub fn batch(cache_ttl: CacheTtl) -> Self {
        Self {
            batch: true,
            cache_ttl,
        }
    }
}

/// Anthropic's published price ratios, applied on top of the list input price. ONE definition:
/// every dollar figure in the product (the printed cost, the telemetry, the `--max-cost-usd`
/// cap) comes from [`compute_cost_usd`], so they cannot disagree with each other.
/// A 5-minute cache write is 1.25x input.
pub const CACHE_WRITE_5M_MULT: f64 = 1.25;
/// A 1-hour cache write is 2x input.
pub const CACHE_WRITE_1H_MULT: f64 = 2.0;
/// A cache read is 0.1x input.
pub const CACHE_READ_MULT: f64 = 0.1;
/// A Message Batch item is billed at half the real-time price, on input and output alike.
pub const BATCH_MULT: f64 = 0.5;

/// Dollars for `input_tokens` of plain (uncached) input on `model_id` under `basis`, or `None`
/// for an unpriced model. For projections (the batch spend-cap gate); the actual cost of a call
/// always comes from [`compute_cost_usd`] with its real usage.
pub fn input_cost_usd(model_id: &str, input_tokens: u64, basis: PriceBasis) -> Option<f64> {
    compute_cost_usd(model_id, Some(input_tokens), Some(0), 0, 0, basis)
}

impl CacheTtl {
    /// The cache-write multiplier this TTL is billed at.
    pub fn write_multiplier(self) -> f64 {
        match self {
            CacheTtl::FiveMinutes => CACHE_WRITE_5M_MULT,
            CacheTtl::OneHour => CACHE_WRITE_1H_MULT,
        }
    }
}

/// The usage one call reported, as the cost arithmetic needs it. `input` folds in the cache
/// read and cache write tokens (so it is also the prompt size that picks a long-prompt price
/// tier); `cache_creation_1h` is how many of the cache-WRITE tokens were 1-hour writes when the
/// API said (`usage.cache_creation.ephemeral_1h_input_tokens`), else `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CallUsage {
    pub input: Option<u64>,
    pub output: Option<u64>,
    pub cache_read: u64,
    pub cache_creation: u64,
    pub cache_creation_1h: Option<u64>,
}

/// THE dollar cost of one call: the single function the real-time/batch response parser
/// ([`compute_cost_usd`]) and the usage ledger's fallback both price through, so the printed
/// cost, the telemetry, the spend cap and the cumulative meter cannot disagree.
///
/// Rates come from [`crate::model_registry::rates_for`] for the prompt size (the model's own
/// cache-read price, and its long-prompt tier above the threshold). The fresh input (`input`
/// minus the cache read and cache creation tokens) is billed at the input rate; cache reads at the cache-read rate; cache
/// writes at the 1-hour rate for the `cache_creation_1h` tokens and the 5-minute rate for the
/// rest (when the API did not split them, every write takes `basis.cache_ttl`'s rate); output
/// at the output rate. A Message Batch item ([`PriceBasis::batch`]) is billed at
/// [`BATCH_MULT`] of the whole figure. `None` unless the model is priced and both the input and
/// output token counts are present.
pub fn usage_cost_usd(model_id: &str, usage: &CallUsage, basis: PriceBasis) -> Option<f64> {
    let (i, o) = (usage.input?, usage.output?);
    let r = crate::model_registry::rates_for(model_id, i)?;
    let fresh = i
        .saturating_sub(usage.cache_read)
        .saturating_sub(usage.cache_creation);
    let writes_1h = usage
        .cache_creation_1h
        .unwrap_or(if basis.cache_ttl == CacheTtl::OneHour {
            usage.cache_creation
        } else {
            0
        })
        .min(usage.cache_creation);
    let writes_5m = usage.cache_creation - writes_1h;
    let list = fresh as f64 * r.input
        + usage.cache_read as f64 * r.cache_read
        + writes_5m as f64 * r.cache_write_5m
        + writes_1h as f64 * r.cache_write_1h
        + o as f64 * r.output;
    Some(if basis.batch { list * BATCH_MULT } else { list })
}

/// [`usage_cost_usd`] for a call whose cache writes are not split by TTL (every write is priced
/// at `basis.cache_ttl`). Returns `None` unless the model is priced and both token counts are
/// present.
pub(super) fn compute_cost_usd(
    model_id: &str,
    input: Option<u64>,
    output: Option<u64>,
    cache_read: u64,
    cache_creation: u64,
    basis: PriceBasis,
) -> Option<f64> {
    usage_cost_usd(
        model_id,
        &CallUsage {
            input,
            output,
            cache_read,
            cache_creation,
            cache_creation_1h: None,
        },
        basis,
    )
}

/// The Anthropic prompt-cache TTL requested via `cache_control` on the API path (both the
/// single-call `complete_api` path and the Message Batches path — see
/// [`build_batch_item`]). Anthropic bills a 5-minute ephemeral cache at the normal
/// cache-write rate (~1.25x input) and a 1-hour cache at ~2x input on write; both read back
/// at ~0.1x. 1h only pays for itself when a chunk's rule-batches are spread more than 5
/// minutes apart (large sequential scans, slow batch-mode turnaround) — the default stays
/// at 5m so a typical fast-parallel scan isn't paying the 2x write premium for no benefit.
/// Message Batches are the exception: their items run minutes to hours apart, so
/// [`build_batch_item`] is given [`BATCH_CACHE_TTL`] (1h).
///
/// NEEDS LIVE-KEY VERIFICATION: confirm against the current Anthropic API docs that a bare
/// `"ttl": "1h"` field (no beta header) is accepted now that extended cache TTL has GA'd —
/// this was written from the compliance-audit brief's description, not a live call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CacheTtl {
    FiveMinutes,
    OneHour,
}

/// The TTL every Message Batch item asks for (see [`build_batch_item`]).
pub const BATCH_CACHE_TTL: CacheTtl = CacheTtl::OneHour;

impl CacheTtl {
    /// Resolve from `CAMERATA_ANTHROPIC_CACHE_TTL_1H` (truthy -> 1h; anything else,
    /// including unset, -> the 5m default). Opt-in, not opt-out: the 2x write premium is a
    /// real cost, so a caller must deliberately ask for the 1h cache.
    pub fn from_env() -> Self {
        let truthy = std::env::var("CAMERATA_ANTHROPIC_CACHE_TTL_1H")
            .ok()
            .map(|v| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "1" | "true" | "yes" | "on"
                )
            })
            .unwrap_or(false);
        if truthy {
            CacheTtl::OneHour
        } else {
            CacheTtl::FiveMinutes
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            CacheTtl::FiveMinutes => "5m",
            CacheTtl::OneHour => "1h",
        }
    }

    /// The `cache_control` JSON object to attach to a cacheable content block.
    pub(super) fn cache_control_json(self) -> serde_json::Value {
        serde_json::json!({"type": "ephemeral", "ttl": self.as_str()})
    }
}
