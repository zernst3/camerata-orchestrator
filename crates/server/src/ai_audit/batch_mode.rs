//! Rank 2 (SPIKE_TOKEN_EFFICIENCY_RESULTS.md, item 1): Message Batches as the API default, and
//! the pieces that make it safe enough to be the default. Switched by
//! [`crate::efficiency::EfficiencyConfig::batch_default`]; with it off every function here
//! reproduces the pre-rank-2 opt-in batch exactly.
//!
//! * [`resolve_scan_mode`]: which mode a run uses when nobody forced one.
//! * [`batch_cache_ttl`]: the prompt-cache TTL of one batch submission, by the price arithmetic.
//! * [`BatchApi`]: the Message Batches calls as a seam, so the batch path is testable with a
//!   fake and no network. Production passes the real [`Llm`].
//! * [`submit_round`]: one round of submissions (split at the API's item cap, each gated by the
//!   spend limit), used for the first submission AND the resubmission of failed items. A failed
//!   scan pass is a `PassFailure` (the shape every pass runner uses), real-time or batch.
//! * [`disclosable_error`]: what of a provider error a failed-pass disclosure may carry.

use super::*;
use crate::llm::{BatchItem, BatchResultRow, BatchStatus, CacheTtl, LlmResponse};

/// Printed once per run when the CLI (`claude` subprocess) backend runs a scan that would have
/// been a batch on the API backend.
pub const CLI_BACKEND_REALTIME_NOTICE: &str = "The CLI backend cannot use Message Batches, so \
     this scan runs in real time (parallel). Use the API backend for the batch discount.";

/// The mode a run executes in, and the one notice to show when the default could not apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanModeChoice {
    pub mode: ScanMode,
    /// Shown once (the CLI prints it, the app adds it to the scan notes). `None` = nothing to say.
    pub notice: Option<String>,
}

/// The mode a run uses. `requested` is what [`ScanMode::parse`] returned: `Some` when the caller
/// forced a mode (`--realtime`, `--batch`, or the app's picker set to a named mode), which always
/// wins; `None` when the run's default applies:
///
/// * `batch_default` off: `Parallel`, the pre-rank-2 default (batch is opt-in).
/// * API backend: `Batch` (half price on every scan token).
/// * CLI backend: `Parallel` with [`CLI_BACKEND_REALTIME_NOTICE`]; a `claude` subprocess has no
///   batches endpoint.
/// * Blocked backend: `Parallel`; no model call is made anyway.
pub fn resolve_scan_mode(
    requested: Option<ScanMode>,
    backend: &crate::llm::BackendResolution,
    eff: crate::efficiency::EfficiencyConfig,
) -> ScanModeChoice {
    let realtime = |notice: Option<&str>| ScanModeChoice {
        mode: ScanMode::Parallel,
        notice: notice.map(str::to_string),
    };
    if let Some(mode) = requested {
        return ScanModeChoice { mode, notice: None };
    }
    if !eff.batch_default {
        return realtime(None);
    }
    match backend {
        crate::llm::BackendResolution::Api => ScanModeChoice {
            mode: ScanMode::Batch,
            notice: None,
        },
        crate::llm::BackendResolution::Cli => realtime(Some(CLI_BACKEND_REALTIME_NOTICE)),
        crate::llm::BackendResolution::Blocked { .. } => realtime(None),
    }
}

/// The prompt-cache TTL one batch submission of `items` items asks for (and is priced at).
///
/// * `batch_long_cache` off: 5 minutes, always (rank 3's switch keeps its meaning).
/// * `batch_default` off: [`crate::llm::BATCH_CACHE_TTL`] (1 hour), the pre-rank-2 behavior.
/// * Otherwise the cheaper of the two by the price arithmetic, [`one_hour_cache_is_cheaper`].
pub(crate) fn batch_cache_ttl(eff: crate::efficiency::EfficiencyConfig, items: usize) -> CacheTtl {
    if !eff.batch_long_cache {
        CacheTtl::FiveMinutes
    } else if !eff.batch_default {
        crate::llm::BATCH_CACHE_TTL
    } else if one_hour_cache_is_cheaper(items) {
        CacheTtl::OneHour
    } else {
        CacheTtl::FiveMinutes
    }
}

/// THE TTL RULE: one hour from two items up, five minutes for a single item.
///
/// It is what this comparison reduces to, per token of a cached prefix shared by every item of
/// one submission (the repo map is, in every batch item of a scan), at the multipliers
/// [`crate::llm::PriceBasis`] bills at (the batch halving applies to both sides, so it cancels):
///
/// * 5 minutes: `n` items cost `n x write(5m)` = `1.25 n`, on the ASSUMPTION that a 5-minute
///   entry has expired before each next item (the API runs a batch's items over minutes to
///   hours). That is a worst case, not a measurement: an item that does land inside the window
///   reads at `0.1` and the 5-minute side would be cheaper than this arithmetic says.
/// * 1 hour: one write, then reads: `write(1h) + (n - 1) x read` = `2 + 0.1 (n - 1)`.
///
/// `2 + 0.1 (n - 1) < 1.25 n` holds exactly when `n >= 2` (`n > 1.65`), so the rule is just
/// that. A one-item submission (a small resubmission) has nothing to re-read and keeps the
/// 5-minute cache. A test recomputes the comparison from the live multipliers, so a price
/// change that moves the threshold fails there instead of leaving this rule stale.
pub(crate) fn one_hour_cache_is_cheaper(items: usize) -> bool {
    items >= 2
}

/// THE WARM RULE (#240): whether a submission sends its first cache-marked item in real time,
/// and waits for the reply, before the rest are submitted.
///
/// A batch runs its items side by side, so items that start before the first has written the
/// cache each write the shared prefix again, at the 1-hour write price. One call that has
/// finished first turns every later item into a read. It needs a prefix to share, so:
///
/// * `batch_warm` off: never.
/// * fewer than two marked items: never (nothing to share).
/// * the batch asks for the 5-minute cache: the warm write would be a 5-minute one and is likely
///   to have expired before the batch starts. Never.
/// * `cache_unproven`: an earlier warm reply in this run reported no cache write and no cache
///   read, so the prefix is under the model's minimum cacheable size and the marks do nothing;
///   another warm call would only be a real-time call at full price. Never.
pub(crate) fn should_warm_batch(
    eff: crate::efficiency::EfficiencyConfig,
    marked_items: usize,
    cache_unproven: bool,
    batch_ttl: CacheTtl,
) -> bool {
    eff.batch_warm && marked_items >= 2 && !cache_unproven && batch_ttl == CacheTtl::OneHour
}

/// True when a reply shows the cache did nothing: no tokens written and none read.
pub(crate) fn reply_shows_no_caching(resp: &LlmResponse) -> bool {
    resp.cache_creation_input_tokens == 0 && resp.cache_read_input_tokens == 0
}

/// The Message Batches calls the batch scan path makes. A seam so the path runs against a fake
/// in tests; production implements it on the real [`Llm`].
#[async_trait::async_trait]
pub trait BatchApi: Send + Sync {
    /// Whether an Anthropic API key is configured (no key, no batches).
    fn has_api_key(&self) -> bool;
    /// The same client as a real-time completer, for the truncation retry.
    fn realtime(&self) -> &dyn LlmPort;
    /// The exact input tokens of one request, or `None` when unavailable.
    async fn count_input_tokens(&self, req: &LlmRequest, model: &str) -> Option<u64>;
    /// Submit items; returns the batch id.
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String>;
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus>;
    async fn fetch(&self, batch_id: &str, ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>>;
    /// Ask the provider to cancel a batch it accepted, so a cancelled job stops spending. Items
    /// that already finished keep their results. The default says it cannot: an implementation
    /// that has a batch endpoint must override it.
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        anyhow::bail!("this batch API cannot cancel batch {batch_id}")
    }
}

/// A model seam that carries a [`BatchApi`] as well as the real-time calls, so a test can drive
/// the batch scan path (and see that it ran) without the network. Hand it to the audit entry
/// points as the `LlmPort`: the batch dispatch recognizes it and uses its [`BatchApi`] where
/// production uses the real [`Llm`]; every real-time call goes to the api's own completer.
pub struct BatchSeam {
    api: std::sync::Arc<dyn BatchApi>,
}

impl BatchSeam {
    pub fn new(api: std::sync::Arc<dyn BatchApi>) -> Self {
        Self { api }
    }

    pub(crate) fn api(&self) -> &dyn BatchApi {
        self.api.as_ref()
    }

    /// The batch API itself, shared, for a wrapper that stores what it does.
    pub(crate) fn api_arc(&self) -> std::sync::Arc<dyn BatchApi> {
        self.api.clone()
    }
}

#[async_trait::async_trait]
impl LlmPort for BatchSeam {
    async fn complete(&self, req: LlmRequest) -> anyhow::Result<LlmResponse> {
        self.api.realtime().complete(req).await
    }
    async fn complete_streaming(
        &self,
        req: LlmRequest,
        on_delta: &mut (dyn for<'a> FnMut(&'a str) + Send),
    ) -> anyhow::Result<LlmResponse> {
        self.api.realtime().complete_streaming(req, on_delta).await
    }
    fn note_rejected_reply(&self, request_key: &str, reason: &str, whole: bool) {
        self.api
            .realtime()
            .note_rejected_reply(request_key, reason, whole);
    }
    fn replays(&self, req: &LlmRequest) -> bool {
        self.api.realtime().replays(req)
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}

#[async_trait::async_trait]
impl BatchApi for Llm {
    fn has_api_key(&self) -> bool {
        self.api_key().is_some()
    }
    fn realtime(&self) -> &dyn LlmPort {
        self
    }
    async fn count_input_tokens(&self, req: &LlmRequest, model: &str) -> Option<u64> {
        crate::llm::exact_input_token_count(self, req, model).await
    }
    async fn submit(&self, items: Vec<BatchItem>) -> anyhow::Result<String> {
        Ok(self.submit_batch(items).await?.batch_id)
    }
    async fn poll(&self, batch_id: &str) -> anyhow::Result<BatchStatus> {
        self.poll_batch_status(batch_id).await
    }
    async fn fetch(&self, batch_id: &str, ttl: CacheTtl) -> anyhow::Result<Vec<BatchResultRow>> {
        self.fetch_batch_results(batch_id, ttl).await
    }
    async fn cancel_batch(&self, batch_id: &str) -> anyhow::Result<()> {
        Llm::cancel_batch(self, batch_id).await
    }
}

/// The longest error text a failed-pass disclosure carries. The full text stays in the log.
const MAX_REASON_CHARS: usize = 400;

/// What of a provider error a failed-pass disclosure may carry: the error TYPE and MESSAGE, never
/// a response body. A provider HTTP error reads `<where> HTTP <status>: <json body>`; the body
/// can echo request content or carry fields the client report has no business showing, so this
/// keeps the prefix plus the body's `error.type` and `error.message` when it parses, and the
/// prefix alone when it does not. Text with no body is kept as is. Capped at
/// [`MAX_REASON_CHARS`]. Idempotent, so applying it again to an already clean reason changes
/// nothing.
pub(crate) fn disclosable_error(raw: &str) -> String {
    let raw = raw.trim();
    let clean = match raw.find('{') {
        None => raw.to_string(),
        Some(at) => {
            let prefix = raw[..at].trim_end().trim_end_matches(':').trim_end();
            let detail = raw
                .rfind('}')
                .and_then(|end| serde_json::from_str::<serde_json::Value>(&raw[at..=end]).ok())
                .and_then(|body| {
                    let err = body.get("error").unwrap_or(&body);
                    let field = |k: &str| err.get(k).and_then(|v| v.as_str()).map(str::to_string);
                    match (field("type"), field("message")) {
                        (Some(t), Some(m)) => Some(format!("{t}: {m}")),
                        (Some(x), None) | (None, Some(x)) => Some(x),
                        (None, None) => None,
                    }
                });
            match detail {
                Some(d) if prefix.is_empty() => d,
                Some(d) => format!("{prefix}: {d}"),
                None => prefix.to_string(),
            }
        }
    };
    if clean.chars().count() > MAX_REASON_CHARS {
        clean.chars().take(MAX_REASON_CHARS).collect::<String>() + "..."
    } else {
        clean
    }
}

/// One (chunk, rule-batch) item of a batch scan: its id, position and the request it sends.
pub(crate) struct BatchWork {
    pub custom_id: String,
    pub ci: usize,
    pub bi: usize,
    pub req: LlmRequest,
}

/// Whether an error row that was NOT billed is a credit or billing refusal (the account or the
/// credential was refused), and if so, stop the run now through run health. Both batch paths
/// (the scan pass's [`submit_round`] and the stage runner) call this, so a credit row maps to
/// the same class, the same stop reason and the same message in each. Waiting or sending again
/// fixes neither, so a caller that gets `true` never resends the row in that attempt; nothing
/// is recorded on the meter for it, because the provider did not bill it.
pub(crate) fn stop_run_on_billing_row(meter: Option<&UsageMeter>, error: &str) -> bool {
    use camerata_llm::failure::{classify_text, FailureClass};
    if classify_text(error).0 != FailureClass::AuthOrBilling {
        return false;
    }
    if let Some(m) = meter {
        m.health().note_failure(FailureClass::AuthOrBilling, error);
    }
    true
}

/// Why one batch item has no reply, and whether sending it again is safe.
#[derive(Debug, Clone)]
pub(crate) struct ItemFailure {
    pub reason: String,
    /// `true` only when the item can NOT be running or billed: the batch never accepted it (a
    /// failed submit), or the API answered for it with an error or left it out of results it
    /// returned. `false` when its batch was accepted and the answer could not be retrieved: that
    /// batch may still be running and paid for, and a second copy would be paid for again.
    pub resubmittable: bool,
    /// `true` when the end-of-run second try (one real-time call) may send the item again: the
    /// same condition as [`Self::resubmittable`] for a first failure, and true for an item that
    /// already failed its resubmission. `false` for an item whose batch was accepted, because a
    /// second copy of a running batch's item is paid for again.
    pub second_tryable: bool,
}

/// What one [`submit_round`] produced.
#[derive(Default)]
pub(crate) struct RoundOutcome {
    /// Per custom id: the reply (already recorded on the meter), or why there is none (an
    /// errored or expired row, a failed submission, a batch whose results could not be
    /// retrieved). An id absent from both this map and `refused` was missing from results the
    /// API returned. Ids the spend limit refused are absent.
    pub results: std::collections::HashMap<String, Result<LlmResponse, ItemFailure>>,
    /// Ids the spend limit refused before submission (recorded as NOT RUN on the meter).
    pub refused: std::collections::HashSet<String>,
}

/// The API's per-batch item cap.
const BATCH_CAP: usize = 100_000;

/// The most bytes of request body one Message Batch submission carries. The API takes 256 MB; a
/// quarter of that is left free for the JSON envelope and for any difference between how this
/// counts a body and how the API does, so a submission can never be refused for its size. Work
/// bigger than this is submitted as several batches ([`plan_sub_batches`]).
pub(crate) const MAX_BATCH_BODY_BYTES: usize = 192_000_000;

#[cfg(test)]
thread_local! {
    /// A test's own body limit for the batches submitted on its thread (see
    /// [`set_test_body_limit`]).
    static TEST_BODY_LIMIT: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// The body limit a submission uses: [`MAX_BATCH_BODY_BYTES`], except in a test that set its own
/// with [`set_test_body_limit`] so a small synthetic set can show the split.
pub(crate) fn max_batch_body_bytes() -> usize {
    #[cfg(test)]
    if let Some(limit) = TEST_BODY_LIMIT.with(std::cell::Cell::get) {
        return limit;
    }
    MAX_BATCH_BODY_BYTES
}

/// Set (or clear, with `None`) this test thread's body limit. Tests run each on its own thread
/// with a current-thread runtime, so the setting cannot leak into another test.
#[cfg(test)]
pub(crate) fn set_test_body_limit(limit: Option<usize>) {
    TEST_BODY_LIMIT.with(|c| c.set(limit));
}

/// How many times a sub-batch's poll-and-fetch is attempted after a SUCCESSFUL submit when errors
/// are not fatal (each attempt already tolerates a streak of failed polls, see
/// [`MAX_CONSECUTIVE_POLL_FAILURES`]). Bounded so a broken network cannot hold a scan forever;
/// the batch itself is never submitted again.
const POST_SUBMIT_ATTEMPTS: u32 = 3;

/// Everything [`submit_round`] needs besides the work itself.
pub(crate) struct RoundContext<'a> {
    pub api: &'a dyn BatchApi,
    pub repo: &'a str,
    pub label: &'a str,
    pub model: &'a str,
    pub n_c: usize,
    pub n_b: usize,
    /// The file chunks, for naming the files a refused pass would have checked.
    pub chunks: &'a [&'a [(String, String)]],
    pub batches: &'a [&'a [(String, String)]],
    pub job: Option<(&'a crate::jobs::JobStore, &'a str)>,
    pub meter: Option<&'a UsageMeter>,
    /// The projected input dollars of one item, for the spend-limit gate.
    pub per_item_usd: Option<f64>,
    /// The most request-body bytes one submission carries ([`MAX_BATCH_BODY_BYTES`] in production).
    pub max_body_bytes: usize,
    /// `true` (the pre-rank-2 behavior): a failed submit, poll or fetch aborts the scan.
    /// `false`: it fails only that sub-batch's items, so replies already in hand are kept and
    /// the failure is disclosed per item.
    pub fatal_errors: bool,
}

/// Split `work` into the runs of items each submission carries: at most [`BATCH_CAP`] items and at
/// most `max_body_bytes` of request body, packed greedily in order. Contiguous ranges of `work`,
/// so the results join back in order; the same work always splits at the same places, which is
/// what lets a resume find the batches it already submitted by their contents and submit only the
/// ones that are missing. An item that alone exceeds the limit still gets its own submission (the
/// API refuses it and the failure is disclosed for that item).
///
/// Sizes are measured on the serialized item under the longest cache TTL, the largest the item
/// can be, so the plan does not depend on how many items end up in a submission.
pub(crate) fn plan_sub_batches(
    ctx: &RoundContext<'_>,
    work: &[&BatchWork],
) -> Vec<std::ops::Range<usize>> {
    plan_item_ranges(
        work.iter().map(|w| (w.custom_id.as_str(), &w.req)),
        ctx.model,
        ctx.max_body_bytes,
    )
}

/// [`plan_sub_batches`] for any list of `(custom id, request)` pairs: the shared batch runner
/// plans every post-scan stage with it. The same items always split at the same places.
pub(crate) fn plan_item_ranges<'a>(
    items: impl Iterator<Item = (&'a str, &'a LlmRequest)>,
    model: &str,
    max_body_bytes: usize,
) -> Vec<std::ops::Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    let mut bytes = 0usize;
    let mut len = 0usize;
    for (i, (custom_id, req)) in items.enumerate() {
        len = i + 1;
        let item = crate::llm::build_batch_item(custom_id, req, model, CacheTtl::OneHour);
        // The item plus the comma that joins it to the next.
        let size = serde_json::to_vec(&item).map_or(0, |b| b.len()) + 1;
        if i > start && (i - start >= BATCH_CAP || bytes + size > max_body_bytes) {
            ranges.push(start..i);
            start = i;
            bytes = 0;
        }
        bytes += size;
    }
    if start < len {
        ranges.push(start..len);
    }
    ranges
}

/// Submit `work` as one or more Message Batches (split by item count at [`BATCH_CAP`] and by body
/// size at [`MAX_BATCH_BODY_BYTES`], see [`plan_sub_batches`]), each checked against
/// the spend limit BEFORE it is submitted (a submitted batch cannot be cancelled cheaply), poll
/// each to the end and collect every item's outcome. Used for the first round and for the
/// resubmission round, so the resubmission passes through the same spend gate.
pub(crate) async fn submit_round(
    ctx: &RoundContext<'_>,
    work: &[&BatchWork],
) -> anyhow::Result<RoundOutcome> {
    let eff = efficiency_of(ctx.meter);
    let mut out = RoundOutcome::default();
    let ranges = plan_sub_batches(ctx, work);
    let n_subs = ranges.len();
    if n_subs > 1 {
        crate::print::errln!(
            "[camerata-server] batch mode: {} items do not fit one submission (at most {BATCH_CAP} \
             items and {MAX_BATCH_BODY_BYTES} body bytes), splitting into {n_subs} sub-batches",
            work.len()
        );
    }
    for (sub_idx, range) in ranges.into_iter().enumerate() {
        let sub = &work[range];
        // After an outage stop nothing more is submitted: every item is recorded NOT RUN (the
        // meter classes it as an outage stop) and refused, as for the spend limit.
        if ctx.meter.is_some_and(UsageMeter::outage_stopped) {
            for w in sub {
                out.refused.insert(w.custom_id.clone());
                if let Some(m) = ctx.meter {
                    m.record_not_run(crate::cost_cap::NotRunPass {
                        repo: ctx.repo.to_string(),
                        group: ctx.label.to_string(),
                        chunk: w.ci + 1,
                        n_chunks: ctx.n_c,
                        rule_batch: w.bi + 1,
                        n_rule_batches: ctx.n_b,
                        rule_ids: ctx.batches[w.bi].iter().map(|(id, _)| id.clone()).collect(),
                        files: ctx.chunks[w.ci]
                            .iter()
                            .map(|(path, _)| path.clone())
                            .collect(),
                        class: camerata_llm::failure::FailureClass::OutageStop,
                    });
                }
            }
            continue;
        }
        // Checked again for every sub-batch: the spend of the ones before it is known by now.
        if let Some(m) = ctx.meter {
            if let Some(why) =
                m.batch_refusal_reason(ctx.per_item_usd.map(|p| p * sub.len() as f64))
            {
                crate::print::errln!("[camerata-server] {why}");
                m.record_note(why);
                for w in sub {
                    out.refused.insert(w.custom_id.clone());
                    m.record_not_run(crate::cost_cap::NotRunPass {
                        repo: ctx.repo.to_string(),
                        group: ctx.label.to_string(),
                        chunk: w.ci + 1,
                        n_chunks: ctx.n_c,
                        rule_batch: w.bi + 1,
                        n_rule_batches: ctx.n_b,
                        rule_ids: ctx.batches[w.bi].iter().map(|(id, _)| id.clone()).collect(),
                        files: ctx.chunks[w.ci]
                            .iter()
                            .map(|(path, _)| path.clone())
                            .collect(),
                        class: camerata_llm::failure::FailureClass::SpendLimit,
                    });
                }
                continue;
            }
        }
        let ttl = batch_cache_ttl(eff, sub.len());
        let items: Vec<BatchItem> = sub
            .iter()
            .map(|w| crate::llm::build_batch_item(&w.custom_id, &w.req, ctx.model, ttl))
            .collect();
        match submit_poll_fetch(ctx, items, sub_idx, n_subs, ttl).await {
            Ok(rows) => {
                let mut by_id: std::collections::HashMap<String, BatchResultRow> =
                    rows.into_iter().map(|r| (r.custom_id.clone(), r)).collect();
                // A row is priced by the model id the API echoes in it. One the registry does
                // not price is priced as the model the request named (the one the pre-flight
                // checked), so the spend limit stays enforceable; the echoed ids are noted once
                // each per sub-batch, with their count.
                let basis = crate::llm::PriceBasis::batch(ttl);
                let mut repriced: std::collections::BTreeMap<String, usize> =
                    std::collections::BTreeMap::new();
                let mut reprice = |resp: &mut crate::llm::LlmResponse| {
                    if let Some(echoed) = crate::llm::price_as_requested(resp, ctx.model, basis) {
                        *repriced.entry(echoed).or_insert(0) += 1;
                    }
                };
                for w in sub {
                    match by_id.remove(&w.custom_id) {
                        Some(BatchResultRow {
                            response: Some(mut resp),
                            ..
                        }) => {
                            reprice(&mut resp);
                            // Recorded as it arrives, so the spend gate of the next submission
                            // (a resubmission included) counts it.
                            if let Some(m) = ctx.meter {
                                m.record_batch_row(Stage::ScanPass, &resp);
                            }
                            out.results.insert(w.custom_id.clone(), Ok(resp));
                        }
                        Some(BatchResultRow {
                            error: Some(error),
                            billed,
                            ..
                        }) => {
                            // A failed item that was still billed (a model refusal) counts toward
                            // the spend limit before its failure is reported. The model answered,
                            // so it is a content failure: the same item is not sent again.
                            let refused = billed.is_some();
                            if let (Some(m), Some(mut billed)) = (ctx.meter, billed) {
                                reprice(&mut billed);
                                m.record_batch_row(Stage::ScanPass, &billed);
                            }
                            // A credit or billing row (never billed) stops the run now, as in the
                            // stage runner, and is neither resubmitted nor second-tried.
                            // A row the batch never ran (canceled or expired first, nothing
                            // billed) is sent only by a resume (the run folder resends it when
                            // the same items are submitted again), never by this process: a
                            // send now would be billed once now and once more by that resume.
                            let unrun = camerata_llm::failure::is_unrun_batch_row(&error);
                            let sendable =
                                !refused && !unrun && !stop_run_on_billing_row(ctx.meter, &error);
                            let error = if unrun {
                                format!(
                                    "the batch was {} before this item ran; nothing was billed, \
                                     and a resume sends it",
                                    error.trim()
                                )
                            } else {
                                error
                            };
                            out.results.insert(
                                w.custom_id.clone(),
                                Err(ItemFailure {
                                    reason: error,
                                    resubmittable: sendable,
                                    second_tryable: sendable,
                                }),
                            );
                        }
                        // No reply and no reason, or no row at all: left out of `results`, which
                        // the caller reports as missing from the batch results.
                        Some(_) | None => {}
                    }
                }
                for (echoed, n) in repriced {
                    let note = format!(
                        "{n} batch result row(s) came back as model `{echoed}`, an id the model \
                         registry does not price; each was priced as the model the request \
                         named, `{}`, so the spend limit could count it.",
                        ctx.model
                    );
                    crate::print::errln!("[camerata-server] {note}");
                    if let Some(m) = ctx.meter {
                        m.record_note(note);
                    }
                }
            }
            Err(failure) if ctx.fatal_errors => return Err(failure.error),
            Err(failure) => {
                crate::print::errln!(
                    "[camerata-server] batch mode: sub-batch failed: {}",
                    failure.error
                );
                let error = disclosable_error(&format!("{:#}", failure.error));
                let item = match &failure.batch_id {
                    // The request may have reached the provider and been accepted with only the
                    // reply lost (a time-out after sending, a dropped connection, a 5xx): the
                    // batch may be running and billed. It is NOT sent again, which could bill the
                    // same items twice outside the cap's sight.
                    None if classify_pass_error(&failure.error) == FailureClass::Transport
                        && !camerata_llm::failure::never_reached_provider(&failure.error) =>
                    {
                        if let Some(m) = ctx.meter {
                            m.record_note(format!(
                                "a batch of {} item(s) may have been accepted by the provider \
                                 although its reply was lost ({error}); it was NOT sent again, \
                                 since a second submission could bill the same items twice. \
                                 Check the Anthropic console. Custom ids: {}.",
                                sub.len(),
                                sub.iter()
                                    .map(|w| w.custom_id.as_str())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                        ItemFailure {
                            reason: format!(
                                "the batch submission may have been accepted by the provider \
                                 although its reply was lost ({error}); it was not sent again, \
                                 so it cannot be billed twice"
                            ),
                            resubmittable: false,
                            second_tryable: false,
                        }
                    }
                    // Nothing was accepted (the request provably never reached the provider, or
                    // the provider refused it), so nothing can be running: safe to send again.
                    None => ItemFailure {
                        reason: format!("batch submission failed ({error})"),
                        resubmittable: true,
                        second_tryable: true,
                    },
                    // The batch was accepted and is running or finished server-side. It is NOT
                    // resubmitted: that would pay for the same items again, outside the cap's
                    // sight, and orphan this id.
                    Some(id) => {
                        if let Some(m) = ctx.meter {
                            m.record_note(format!(
                                "batch {id} ({} item(s)) was submitted but its results could not \
                                 be retrieved: {error}. It was NOT resubmitted, because it may \
                                 still be running and billed; check it in the Anthropic console.",
                                sub.len()
                            ));
                        }
                        ItemFailure {
                            reason: format!(
                                "batch {id} was submitted but its results could not be retrieved \
                                 ({error}); it may still be running and billed, so it was not \
                                 resubmitted"
                            ),
                            resubmittable: false,
                            second_tryable: false,
                        }
                    }
                };
                for w in sub {
                    out.results.insert(w.custom_id.clone(), Err(item.clone()));
                }
            }
        }
    }
    Ok(out)
}

/// Why a sub-batch yielded no rows, and whether the API had accepted it by then.
pub(crate) struct SubBatchFailure {
    /// The id of the accepted batch, or `None` when the submit itself failed (nothing accepted).
    pub batch_id: Option<String>,
    pub error: anyhow::Error,
}

/// Tell the run's outage counter how a Message Batches call went (submit, poll or fetch, after
/// the transport's own retries): a success starts the streak over, a failure adds to it. A
/// provider outage during batch mode therefore stops the run like one in real-time mode.
pub(crate) fn note_batch_call<T>(meter: Option<&UsageMeter>, result: &anyhow::Result<T>) {
    let Some(m) = meter else { return };
    match result {
        Ok(_) => m.health().note_success(),
        Err(e) => m.health().note_failed_error(e),
    }
}

/// After this many polls in a row fail, the job is no longer touched, so its idle time grows and
/// the cockpit's stall warning can fire. One or two failed polls are a blip: the batch is still
/// running server-side and the job is alive (design 6.3).
pub(crate) const STALL_AFTER_FAILED_POLLS: u32 = 3;

/// The error a cancellable poll returns when the job was cancelled while it waited. The batch
/// itself is still running at the provider: the caller cancels it there.
#[derive(Debug)]
pub(crate) struct JobCancelled;

impl std::fmt::Display for JobCancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the job was cancelled")
    }
}

impl std::error::Error for JobCancelled {}

/// Returns once the job is cancelled, looking at the flag once per `interval`.
async fn watch_for_cancel(jobs: &crate::jobs::JobStore, id: &str, interval: std::time::Duration) {
    loop {
        if jobs.is_cancel_requested(id) {
            return;
        }
        tokio::time::sleep(interval).await;
    }
}

/// Where a poll loop reports its progress on the job: which stage, how many of its items had
/// already ended in earlier batches, and how many it submitted in all (`None`: just this batch).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PollProgress {
    pub stage: Stage,
    pub done_before: usize,
    pub total: Option<usize>,
}

/// Counts every poll tick of one batch for the job: a successful poll (and a failed one while the
/// streak is short) touches the job's activity, and each successful poll sets the stage's
/// progress from the provider's own counts.
pub(crate) struct PollTicker<'a> {
    job: Option<(&'a crate::jobs::JobStore, &'a str)>,
    progress: Option<PollProgress>,
    failures: std::sync::atomic::AtomicU32,
}

impl<'a> PollTicker<'a> {
    pub(crate) fn new(
        job: Option<(&'a crate::jobs::JobStore, &'a str)>,
        progress: Option<PollProgress>,
    ) -> Self {
        Self {
            job,
            progress,
            failures: std::sync::atomic::AtomicU32::new(0),
        }
    }

    /// A poll answered: the streak starts over, the job is touched and its progress set.
    pub(crate) fn ok(&self, status: &BatchStatus) {
        self.failures.store(0, std::sync::atomic::Ordering::SeqCst);
        let Some((jobs, id)) = self.job else { return };
        jobs.touch_activity(id);
        if let Some(p) = self.progress {
            let c = &status.request_counts;
            let ended = (c.succeeded + c.errored + c.canceled + c.expired) as usize;
            let in_batch = ended + c.processing as usize;
            jobs.set_stage_progress(
                id,
                p.stage,
                p.done_before + ended,
                p.total.unwrap_or(p.done_before + in_batch),
            );
        }
    }

    /// A poll failed. The job is touched while fewer than [`STALL_AFTER_FAILED_POLLS`] polls in a
    /// row have failed; from the third it is left to go idle. Returns `true` once it is stalled.
    pub(crate) fn failed(&self) -> bool {
        let n = self
            .failures
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            + 1;
        if n < STALL_AFTER_FAILED_POLLS {
            if let Some((jobs, id)) = self.job {
                jobs.touch_activity(id);
            }
            false
        } else {
            true
        }
    }
}

/// The poll interval: the Anthropic spec recommends at least a second between polls and 10s is
/// gentle. `CAMERATA_BATCH_POLL_SECS` overrides.
pub(crate) fn batch_poll_interval() -> std::time::Duration {
    let poll_secs = std::env::var("CAMERATA_BATCH_POLL_SECS")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(10);
    std::time::Duration::from_secs(poll_secs)
}

/// Submit one sub-batch, poll it until it has ended, and fetch its rows. A failed submit is
/// reported with no batch id. After a successful submit, poll and fetch are attempted up to
/// [`POST_SUBMIT_ATTEMPTS`] times (once when errors are fatal, the pre-rank-2 behavior), and a
/// final failure carries the batch id.
async fn submit_poll_fetch(
    ctx: &RoundContext<'_>,
    items: Vec<BatchItem>,
    sub_idx: usize,
    n_subs: usize,
    ttl: CacheTtl,
) -> Result<Vec<BatchResultRow>, SubBatchFailure> {
    let n_items = items.len();
    let round_started = crate::stage_telemetry::now_unix_ms();
    let submitted = ctx.api.submit(items).await;
    note_batch_call(ctx.meter, &submitted);
    let batch_id = submitted.map_err(|error| SubBatchFailure {
        batch_id: None,
        error,
    })?;
    crate::print::errln!(
        "[camerata-server] batch mode: sub-batch {}/{n_subs} submitted as {batch_id} ({n_items} \
         items)",
        sub_idx + 1,
    );
    // Record the batch id on the job so the UI can surface it.
    if let Some((jstore, jid)) = ctx.job {
        jstore.set_batch_id(jid, &batch_id);
    }
    let progress = PollProgress {
        stage: Stage::ScanPass,
        done_before: 0,
        total: Some(n_items),
    };
    poll_and_fetch_since(
        ctx,
        &batch_id,
        ttl,
        batch_poll_interval(),
        Some(progress),
        ctx.fatal_errors,
        false,
        round_started,
    )
    .await
}

/// Poll a batch that was accepted until it has ended and fetch its rows, attempted up to
/// [`POST_SUBMIT_ATTEMPTS`] times (once when `fatal_errors`). Every poll tick touches the job and
/// sets the stage's progress ([`PollTicker`]). Also how a resume picks up a batch an earlier
/// process submitted: it polls and fetches by id, never submits.
///
/// With `cancellable` the job's cancel flag is looked at once per poll interval (and before each
/// attempt); a cancel ends the wait at once with a [`JobCancelled`] error carrying the batch id.
pub(crate) async fn poll_and_fetch(
    ctx: &RoundContext<'_>,
    batch_id: &str,
    ttl: CacheTtl,
    interval: std::time::Duration,
    progress: Option<PollProgress>,
    fatal_errors: bool,
    cancellable: bool,
) -> Result<Vec<BatchResultRow>, SubBatchFailure> {
    poll_and_fetch_since(
        ctx,
        batch_id,
        ttl,
        interval,
        progress,
        fatal_errors,
        cancellable,
        crate::stage_telemetry::now_unix_ms(),
    )
    .await
}

/// [`poll_and_fetch`] for a round that began at `started_unix_ms` (the submission, for a fresh
/// batch): when the wait ends, however it ends, the stage's run figures learn the round's span.
/// A resume that only polls starts the round at the poll, so it records this session's wait only.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn poll_and_fetch_since(
    ctx: &RoundContext<'_>,
    batch_id: &str,
    ttl: CacheTtl,
    interval: std::time::Duration,
    progress: Option<PollProgress>,
    fatal_errors: bool,
    cancellable: bool,
    started_unix_ms: u64,
) -> Result<Vec<BatchResultRow>, SubBatchFailure> {
    let stage = progress.map(|p| p.stage);
    let result = poll_and_fetch_inner(
        ctx,
        batch_id,
        ttl,
        interval,
        progress,
        fatal_errors,
        cancellable,
    )
    .await;
    if let (Some(meter), Some(stage)) = (ctx.meter, stage) {
        meter.record_batch_round(
            stage,
            started_unix_ms,
            crate::stage_telemetry::now_unix_ms(),
        );
    }
    result
}

async fn poll_and_fetch_inner(
    ctx: &RoundContext<'_>,
    batch_id: &str,
    ttl: CacheTtl,
    interval: std::time::Duration,
    progress: Option<PollProgress>,
    fatal_errors: bool,
    cancellable: bool,
) -> Result<Vec<BatchResultRow>, SubBatchFailure> {
    let cancelled = || SubBatchFailure {
        batch_id: Some(batch_id.to_string()),
        error: anyhow::Error::new(JobCancelled),
    };
    let attempts = if fatal_errors {
        1
    } else {
        POST_SUBMIT_ATTEMPTS
    };
    let ticker = PollTicker::new(ctx.job, progress);
    let mut last_error = None;
    for attempt in 0..attempts {
        if cancellable
            && ctx
                .job
                .is_some_and(|(jobs, id)| jobs.is_cancel_requested(id))
        {
            return Err(cancelled());
        }
        if attempt > 0 {
            crate::print::errln!(
                "[camerata-server] batch {batch_id}: retrieving results again (attempt {}/{attempts})",
                attempt + 1
            );
            tokio::time::sleep(interval).await;
        }
        let poll = poll_batch_until_ended(
            || async {
                let polled = ctx.api.poll(batch_id).await;
                note_batch_call(ctx.meter, &polled);
                match &polled {
                    Ok(status) => ticker.ok(status),
                    Err(_) => {
                        ticker.failed();
                    }
                }
                polled
            },
            interval,
            MAX_CONSECUTIVE_POLL_FAILURES,
            |status| {
                crate::print::errln!(
                    "[camerata-server] batch {batch_id}: status={} (processing={}, succeeded={}, \
                     errored={}, expired={})",
                    status.processing_status,
                    status.request_counts.processing,
                    status.request_counts.succeeded,
                    status.request_counts.errored,
                    status.request_counts.expired,
                );
            },
        );
        let polled = match ctx.job {
            Some((jobs, id)) if cancellable => {
                tokio::select! {
                    biased;
                    () = watch_for_cancel(jobs, id, interval) => return Err(cancelled()),
                    r = poll => r,
                }
            }
            _ => poll.await,
        };
        let fetched = match polled {
            Ok(()) => {
                let fetched = ctx.api.fetch(batch_id, ttl).await;
                note_batch_call(ctx.meter, &fetched);
                fetched
            }
            Err(e) => Err(e),
        };
        match fetched {
            Ok(rows) => return Ok(rows),
            Err(e) => last_error = Some(e),
        }
    }
    Err(SubBatchFailure {
        batch_id: Some(batch_id.to_string()),
        error: last_error.unwrap_or_else(|| anyhow::anyhow!("no attempt was made")),
    })
}
