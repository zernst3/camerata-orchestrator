//! Per-stage cost telemetry for one inspection (operator-only).
//!
//! The scan's [`crate::ai_audit::UsageMeter`] used to fold every model call into ONE aggregate,
//! so "where did the money go" could only be answered by hand: output was ~60% of the hearth
//! bill, but no per-stage split existed to say whether that was scan passes, fix retries or the
//! deep tier, and three runs of the same zip cost $12.3, $16.4 and $14.6 with nothing to say why
//! (`SPIKE_TOKEN_EFFICIENCY_RESULTS.md`, item 14). This module is that split:
//!
//! * [`Stage`] names the pipeline stages that call a model;
//! * [`StageMeter`] accumulates tokens, cache read/write and cost per stage, plus the tokens a
//!   stage spent on attempts whose output was thrown away ([`StageMeter::record_wasted`]);
//! * [`StageTelemetry`] is the immutable snapshot, joined to the scan's counted-line total so it
//!   can state cost per 1K counted lines, the unit that stays comparable across repos;
//! * [`cost_regression`] compares two snapshots of the same fixture and flags a cost-per-1K-lines
//!   increase above a threshold, so a later fixture sweep can fail on a regression.
//!
//! # Operator-only, never exported
//!
//! The snapshot lives on [`crate::scan_ledger::ScanLedger`] (the operator ledger the CLI persists
//! and prints), NOT on the client export. Nothing here is read by `report_export`, the workbook
//! or the manifest; the export format is a protected area and cost figures are not client
//! content. `report_export` has a test that pins this.

use std::collections::BTreeMap;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::llm::LlmResponse;

/// Declares [`Stage`] and [`Stage::ALL`] from one list of variants, so the list of every stage is
/// derived from the enum and a new stage is in it without a second edit (#614: it was a hand list
/// that a forgotten stage could miss).
macro_rules! stages {
    ($( $(#[$doc:meta])* $variant:ident, )*) => {
        /// A pipeline stage that makes model calls.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum Stage {
            $( $(#[$doc])* $variant, )*
        }

        impl Stage {
            /// Every stage, in pipeline order (the order the table prints): the order the enum
            /// declares them in.
            pub const ALL: [Stage; [$(Stage::$variant),*].len()] = [$(Stage::$variant),*];
        }
    };
}

stages! {
    /// Chunk x rule-batch scan passes (`audit_pass`, batch items included).
    ScanPass,
    /// Alternative-option recommendation for multi-option rules.
    Alternatives,
    /// The post-merge regeneration of full finding detail, after a terse scan
    /// (`terse_output`; `detail_regen`).
    DetailRegeneration,
    /// The skeptic pass: verification, severity/confidence calibration and hour estimates
    /// (`verify_findings`).
    Calibration,
    /// The group reviewer (stage 2): one call per rule, the architect's first reader
    /// (`ai_audit::group_review`).
    GroupReview,
    /// Codebase-specific fix generation, retries included.
    FixGeneration,
    /// The opt-in deep compliance and security tier.
    DeepTier,
    /// The clone-advisory judge.
    CloneJudge,
    /// The agent finder: one agent turn sequence for each piece of code.
    Finder,
    /// The possible-duplicate check: one model call per file of candidate pairs
    /// (`possible_duplicate::check`).
    DuplicateCheck,
    /// The rule fit judge: one model call for every ten finder-named ids the engine could not
    /// match to a library rule (`rule_fit::judge`).
    RuleFit,
}

impl Stage {
    /// The short name the table and the logs use.
    pub fn label(self) -> &'static str {
        match self {
            Stage::ScanPass => "scan",
            Stage::Alternatives => "alternatives",
            Stage::DetailRegeneration => "detail",
            Stage::Calibration => "calibration",
            Stage::GroupReview => "group-review",
            Stage::FixGeneration => "fix",
            Stage::DeepTier => "deep",
            Stage::CloneJudge => "clone-judge",
            Stage::Finder => "finder",
            Stage::DuplicateCheck => "duplicate-check",
            Stage::RuleFit => "rule-fit",
        }
    }
}

/// What one stage spent. `input_tokens` is the billed input side INCLUDING cache read and
/// write (the same convention as [`LlmResponse::input_tokens`]).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StageUsage {
    pub calls: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_input_tokens: u64,
    pub cache_creation_input_tokens: u64,
    pub cost_usd: f64,
    /// Calls that reported a cost. `cost_usd` is a partial sum when this is below `calls`.
    #[serde(default)]
    pub cost_reported_calls: u64,
    /// Calls whose output was discarded (a rejected fix, a truncated pass that was retried).
    /// A SUBSET of `calls`, already counted in every field above; never added to totals twice.
    #[serde(default)]
    pub wasted_calls: u64,
    #[serde(default)]
    pub wasted_input_tokens: u64,
    #[serde(default)]
    pub wasted_output_tokens: u64,
    #[serde(default)]
    pub wasted_cost_usd: f64,
    /// Calls per model id, so a stage that runs on a different model than the scan (the fix
    /// stage on Haiku, rank 10) states what it ran on. The API backend reports the model that
    /// served the call; the CLI backend does not, so its calls are keyed by the REQUESTED model
    /// with a ` (requested)` suffix (see [`model_key`]). Sums to `calls`. Empty for a record
    /// written before this existed.
    #[serde(default)]
    pub models: BTreeMap<String, u64>,
    /// Calls per mode: `batch` for a Message Batches row (backend `api/batch`), `live` for every
    /// other call. Sums to `calls`. Empty for a record written before this existed, which is how
    /// the client report tells "mode not recorded" from a stage that ran live.
    #[serde(default)]
    pub modes: BTreeMap<String, u64>,
    /// Calls per reasoning effort (#661): the `output_config.effort` the call's body carried
    /// (`low`, `medium`, `high`, ...), or [`EFFORT_DEFAULT`] when it carried none and the model
    /// ran at its own default (see [`effort_key_of`]). Sums to `calls`. Empty for a record
    /// written before this existed, which is how the client report tells "effort not recorded"
    /// from a stage that ran at the model's default.
    #[serde(default)]
    pub efforts: BTreeMap<String, u64>,
    /// Sum of the calls' `elapsed_ms`: the time the stage's calls were in flight, added up. With
    /// calls running in parallel this exceeds the stage's wall-clock span (see
    /// `first_call_unix_ms` / `last_call_unix_ms`). A call with no timing (a record replayed from
    /// a checkpoint, the CLI finder's per-turn records) adds nothing. Includes the attempts later
    /// marked wasted, exactly as `calls` and the token fields do; `wasted_busy_ms` is the subset.
    /// Operator-only; never exported.
    #[serde(default)]
    pub busy_ms: u64,
    /// The part of `busy_ms` spent on attempts whose output was thrown away. A SUBSET of
    /// `busy_ms`, never added to totals twice.
    #[serde(default)]
    pub wasted_busy_ms: u64,
    /// Unix milliseconds at which the stage's earliest timed call started (a call's start is its
    /// end stamp minus its `elapsed_ms`). `None` until a timed call is recorded.
    #[serde(default)]
    pub first_call_unix_ms: Option<u64>,
    /// Unix milliseconds at which the stage's latest timed call ended.
    #[serde(default)]
    pub last_call_unix_ms: Option<u64>,
    /// Milliseconds this session spent waiting on Message Batches rounds of the stage (from the
    /// round's submission, or from the poll a resume started, to the results being read). Kept
    /// apart from `busy_ms`: a batch row has no per-call time, and the wait is the provider's
    /// queue, not a call in flight. The rounds also move `first_call_unix_ms` and
    /// `last_call_unix_ms`. Operator-only; never exported.
    #[serde(default)]
    pub batch_wait_ms: u64,
    /// Milliseconds spent in calls that failed with no billed reply (a timeout, an HTTP error),
    /// kept apart from `busy_ms`, which belongs to calls counted in `calls`. A timed-out call
    /// that is counted at its cost ceiling (`record_unanswered`) is in `busy_ms` instead.
    #[serde(default)]
    pub failed_busy_ms: u64,
    /// Finder turns (after a piece's first) that did not read back the prefix the turn before
    /// them wrote to the prompt cache. Each one pays the cache write price for the context again.
    /// Counted for the finder stage only; zero for every other stage. Operator-only; never
    /// exported.
    #[serde(default)]
    pub cache_miss_turns: u64,
}

/// Wall-clock now, in Unix milliseconds. The one clock the run figures read.
pub fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

/// The key a call is counted under in [`StageUsage::models`]: the served model id when the
/// backend reports it (the API does), else the requested id marked `(requested)` (the CLI
/// backend echoes the id it was asked for and never says what served the call).
fn model_key(r: &LlmResponse) -> String {
    model_key_of(&r.model, &r.backend)
}

/// [`model_key`] for a call known by its model id and backend name: the one naming every record of
/// a call's model uses, so a call counted outside [`StageMeter`] (a recheck's re-asked part) is
/// named as the meter names it.
pub fn model_key_of(model: &str, backend: &str) -> String {
    if backend == "cli" {
        format!("{model} (requested)")
    } else {
        model.to_string()
    }
}

/// The key a call is counted under in [`StageUsage::modes`]: `batch` for a Message Batches row,
/// `live` for every other call.
fn mode_key(r: &LlmResponse) -> &'static str {
    mode_key_of(&r.backend)
}

/// [`mode_key`] for a call known by its backend name.
pub fn mode_key_of(backend: &str) -> &'static str {
    if backend == BATCH_BACKEND {
        MODE_BATCH
    } else {
        MODE_LIVE
    }
}

/// The key a call is counted under in [`StageUsage::efforts`] when its body carried no
/// `output_config.effort`: the model ran at its own default effort.
pub const EFFORT_DEFAULT: &str = "default";

/// The key a call through the Claude CLI is counted under in [`StageUsage::efforts`] when the
/// command named no effort: the run cannot know the CLI's own setting (PO ruling on #584,
/// 2026-12-01: the report says "the Claude CLI's default", never a guessed level).
pub const EFFORT_CLI_DEFAULT: &str = "cli_default";

/// The key a call of `stage` on `model`, served by `backend`, is counted under in
/// [`StageUsage::efforts`]: the effort its body carried. An inspection stage asks for a fixed
/// effort ([`crate::ai_audit::stage_effort`], never chosen per call), and the Anthropic wire
/// sends it, or the model's own default, by one rule ([`crate::llm::sent_effort`]); the agentic
/// finder's wire sends no request effort, only that default. The CLI command names an effort
/// only for the models of [`crate::llm::cli_effort`] (the 5.6 models); for every other it is
/// [`EFFORT_CLI_DEFAULT`]. Every other backend (OpenRouter) sends none:
/// [`EFFORT_DEFAULT`].
pub fn effort_key_of(stage: Stage, model: &str, backend: &str) -> String {
    let sent = match backend {
        "api" | BATCH_BACKEND => {
            crate::llm::sent_effort(model, crate::ai_audit::stage_effort(stage))
        }
        AGENTIC_BACKEND => crate::llm::sent_effort(model, None),
        CLI_BACKEND => {
            return crate::llm::cli_effort(model, crate::ai_audit::stage_effort(stage))
                .unwrap_or_else(|| EFFORT_CLI_DEFAULT.to_string())
        }
        _ => None,
    };
    sent.unwrap_or_else(|| EFFORT_DEFAULT.to_string())
}

/// [`effort_key_of`] for one call, or `None` for a reply that did not say which model answered:
/// the effort its body carried depends on the model, so it is left unsaid rather than counted as
/// the default.
pub fn call_effort_key(stage: Stage, model: &str, backend: &str) -> Option<String> {
    (!model.trim().is_empty()).then(|| effort_key_of(stage, model, backend))
}

/// The backend name a Claude CLI reply carries (`camerata_llm`'s CLI runner).
const CLI_BACKEND: &str = "cli";

/// The backend name the agentic finder's Anthropic turns carry (`api_agent_driver`'s wire).
const AGENTIC_BACKEND: &str = "anthropic/api/agentic";

/// The backend name a Message Batches row carries (`camerata_llm`'s batch parser).
const BATCH_BACKEND: &str = "api/batch";
/// [`StageUsage::modes`] key of a Message Batches call.
pub const MODE_BATCH: &str = "batch";
/// [`StageUsage::modes`] key of every other call.
pub const MODE_LIVE: &str = "live";

impl StageUsage {
    /// The share of billed input tokens that were cache reads: `cache_read_input_tokens /
    /// input_tokens`. `input_tokens` already INCLUDES cache read and write (see the struct doc),
    /// so the denominator is `input_tokens` alone, never `input_tokens + cache_read`. A cache
    /// write is not a hit. `None` when the stage billed no input (no division by zero), and
    /// `None` when reads exceed the input total (a call that reported cache reads but no input
    /// count): a share above 100% would be a wrong figure, not a measurement. Computed from the
    /// saved token fields, so it is never stored and every saved run yields it. Operator-only;
    /// never exported.
    pub fn cache_hit_share(&self) -> Option<f64> {
        if self.input_tokens == 0 || self.cache_read_input_tokens > self.input_tokens {
            return None;
        }
        Some(self.cache_read_input_tokens as f64 / self.input_tokens as f64)
    }

    /// True when every call in this stage reported a cost, so `cost_usd` is not an
    /// understatement. An empty stage is trivially complete.
    pub fn cost_complete(&self) -> bool {
        self.cost_reported_calls == self.calls
    }

    fn fold(&mut self, r: &LlmResponse, ended_unix_ms: u64, effort: Option<String>) {
        self.calls += 1;
        self.input_tokens += r.input_tokens.unwrap_or(0);
        self.output_tokens += r.output_tokens.unwrap_or(0);
        self.cache_read_input_tokens += r.cache_read_input_tokens;
        self.cache_creation_input_tokens += r.cache_creation_input_tokens;
        if let Some(c) = r.cost_usd {
            self.cost_usd += c;
            self.cost_reported_calls += 1;
        }
        *self.models.entry(model_key(r)).or_default() += 1;
        *self.modes.entry(mode_key(r).to_string()).or_default() += 1;
        if let Some(effort) = effort {
            *self.efforts.entry(effort).or_default() += 1;
        }
        if let Some(ms) = r.elapsed_ms {
            self.busy_ms = self.busy_ms.saturating_add(ms);
            let started = ended_unix_ms.saturating_sub(ms);
            self.first_call_unix_ms =
                Some(self.first_call_unix_ms.map_or(started, |t| t.min(started)));
            self.last_call_unix_ms = Some(
                self.last_call_unix_ms
                    .map_or(ended_unix_ms, |t| t.max(ended_unix_ms)),
            );
        }
    }

    fn fold_wasted(&mut self, r: &LlmResponse, share: f64) {
        let share = share.clamp(0.0, 1.0);
        let prorate = |tokens: Option<u64>| (tokens.unwrap_or(0) as f64 * share).round() as u64;
        self.wasted_calls += 1;
        self.wasted_input_tokens += prorate(r.input_tokens);
        self.wasted_output_tokens += prorate(r.output_tokens);
        self.wasted_cost_usd += r.cost_usd.unwrap_or(0.0) * share;
        self.wasted_busy_ms += prorate(r.elapsed_ms);
    }

    fn add(&mut self, other: &StageUsage) {
        self.calls += other.calls;
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_input_tokens += other.cache_read_input_tokens;
        self.cache_creation_input_tokens += other.cache_creation_input_tokens;
        self.cost_usd += other.cost_usd;
        self.cost_reported_calls += other.cost_reported_calls;
        self.wasted_calls += other.wasted_calls;
        self.wasted_input_tokens += other.wasted_input_tokens;
        self.wasted_output_tokens += other.wasted_output_tokens;
        self.wasted_cost_usd += other.wasted_cost_usd;
        for (model, calls) in &other.models {
            *self.models.entry(model.clone()).or_default() += calls;
        }
        for (mode, calls) in &other.modes {
            *self.modes.entry(mode.clone()).or_default() += calls;
        }
        for (effort, calls) in &other.efforts {
            *self.efforts.entry(effort.clone()).or_default() += calls;
        }
        self.busy_ms = self.busy_ms.saturating_add(other.busy_ms);
        self.wasted_busy_ms = self.wasted_busy_ms.saturating_add(other.wasted_busy_ms);
        self.batch_wait_ms = self.batch_wait_ms.saturating_add(other.batch_wait_ms);
        self.failed_busy_ms = self.failed_busy_ms.saturating_add(other.failed_busy_ms);
        self.cache_miss_turns = self.cache_miss_turns.saturating_add(other.cache_miss_turns);
        self.first_call_unix_ms = match (self.first_call_unix_ms, other.first_call_unix_ms) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        self.last_call_unix_ms = match (self.last_call_unix_ms, other.last_call_unix_ms) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (a, b) => a.or(b),
        };
    }

    /// `model xN, other xM`, in model-id order. Empty when no call recorded a model.
    pub fn render_models(&self) -> String {
        self.models
            .iter()
            .map(|(model, calls)| format!("{model} x{calls}"))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// How the fix stage ended for the findings it was given, summed over every repo in the run. The
/// give-up rate is the quality signal a cheaper fix model is judged on: a finding the model
/// answered whose fix never passed the self-check falls back to the rule's authored remediation
/// instead of a codebase-specific fix. A finding the model was never heard from on (the spend
/// limit stopped it, or every call failed in transport) says nothing about the model's quality
/// and is reported separately, never as a give-up.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixOutcome {
    /// Findings a fix call was actually made for (after carried fixes and the no-code
    /// pre-filter). A finding the spend limit refused every batch for is not in this figure.
    pub sent_to_model: u64,
    /// Of those, findings that received at least one parsed response. The give-up rate's
    /// denominator.
    #[serde(default)]
    pub answered: u64,
    /// Of the answered findings, those with no fix that passed the self-check after every retry.
    pub gave_up: u64,
    /// Findings left without a fix because the spend limit stopped the stage before any call
    /// for them was answered. Not a give-up.
    #[serde(default)]
    pub cap_stopped: u64,
    /// Findings left without a fix because every call for them failed in transport (timeout,
    /// HTTP error). Not a give-up.
    #[serde(default)]
    pub transport_failed: u64,
    /// Findings the no-code pre-filter gave the authored remediation with no model call. Not in
    /// any figure above.
    pub authored_without_model: u64,
}

impl FixOutcome {
    /// `gave_up / answered`; `None` when the model answered nothing.
    pub fn give_up_rate(&self) -> Option<f64> {
        (self.answered > 0).then(|| self.gave_up as f64 / self.answered as f64)
    }

    fn add(&mut self, other: FixOutcome) {
        self.sent_to_model += other.sent_to_model;
        self.answered += other.answered;
        self.gave_up += other.gave_up;
        self.cap_stopped += other.cap_stopped;
        self.transport_failed += other.transport_failed;
        self.authored_without_model += other.authored_without_model;
    }
}

/// How much the rule router (`scan_routing`) narrowed the scan: of the (chunk, rule) pairs an
/// un-routed scan would have sent, how many routing did NOT send. Counted over every repo of
/// the run. Operator-only, like the rest of this module.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoutingTelemetry {
    /// (chunk, rule) pairs an un-routed scan would send: every rule with every chunk.
    pub pairs_total: u64,
    /// Of those, the pairs routing did not send (language prefix and, with `applies_to_routing`
    /// on, declared `applies_to`).
    pub pairs_skipped: u64,
}

impl RoutingTelemetry {
    /// Skipped share of the total in percent; `None` when no pair was counted.
    pub fn skipped_percent(&self) -> Option<f64> {
        (self.pairs_total > 0).then(|| self.pairs_skipped as f64 * 100.0 / self.pairs_total as f64)
    }
}

/// What one (chunk, locator) evaluation of the candidate prefilter decided for a chunk
/// (token-efficiency rank 8). See `ai_audit`'s `candidate_passes`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateOutcome {
    /// The rule was sent the chunk's candidate sites instead of its whole files.
    Narrowed,
    /// The locator read every file and found no site: the rule had nothing to judge there and
    /// no pass was sent for it.
    NoSites,
    /// The sites (plus the files the locator cannot read, carried whole) were not small enough
    /// to be worth a separate prompt, so the rule stayed in the chunk's whole-file prompt.
    NotNarrowed,
    /// The locator errored, timed out or could not parse a file: the rule was sent the chunk's
    /// whole files.
    Fallback,
}

/// One rule's candidate-prefilter totals over the run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleCandidateUsage {
    /// The locator the rule names.
    pub locator: String,
    /// Chunks where the rule was sent candidate sites only.
    pub chunks_narrowed: u64,
    /// Chunks where the locator found no site and no pass was sent for the rule.
    pub chunks_without_sites: u64,
    /// Chunks where narrowing would not have saved enough, so the rule saw whole files.
    pub chunks_not_narrowed: u64,
    /// Chunks where the locator failed and the rule saw whole files (the false-negative guard).
    pub chunks_fallback: u64,
    /// Code digest bytes the rule would have been sent with whole files, over every chunk.
    pub digest_bytes_whole: u64,
    /// Code digest bytes the rule was actually sent.
    pub digest_bytes_sent: u64,
}

impl RuleCandidateUsage {
    /// Digest bytes the rule was not sent.
    pub fn bytes_saved(&self) -> u64 {
        self.digest_bytes_whole
            .saturating_sub(self.digest_bytes_sent)
    }
}

/// One fallback to whole files: which chunk, which locator, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateFallback {
    pub repo: String,
    /// The route group's label (`pass[scoped]`).
    pub group: String,
    /// 1-based chunk index within the group.
    pub chunk: usize,
    pub locator: String,
    /// What failed (names the file when one file failed to parse).
    pub reason: String,
}

/// The candidate prefilter's run totals (token-efficiency rank 8): per rule, how many chunks it
/// was narrowed in and how many digest bytes that kept out of its prompts, plus every fallback.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CandidateTelemetry {
    /// Keyed by rule id.
    pub rules: BTreeMap<String, RuleCandidateUsage>,
    /// Every chunk that fell back to whole files because its locator failed, in record order.
    pub fallbacks: Vec<CandidateFallback>,
}

impl CandidateTelemetry {
    /// Digest bytes not sent, summed over every rule.
    pub fn bytes_saved(&self) -> u64 {
        self.rules
            .values()
            .map(RuleCandidateUsage::bytes_saved)
            .sum()
    }
}

/// What one model call's repo map held (token-efficiency and scale item M1): the complete file
/// tree leads every call, and only the call's chunk files and their neighbours carry symbols.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoMapCall {
    pub repo: String,
    /// The route group's label, or the stage (`alternatives`, `resolution`).
    pub group: String,
    /// 1-based chunk index within the group.
    pub chunk: usize,
    /// Files in the repo map.
    pub files_in_map: usize,
    /// Files with a symbols line in this call.
    pub files_with_symbols: usize,
    /// Files the map did not name one by one (all of them when the tree fell back to an
    /// outline, else none).
    pub outlined_files: usize,
}

/// The file tree fell back to a directory outline for one repo: a coverage limitation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoTreeFallback {
    pub repo: String,
    pub files: usize,
    pub tree_tokens: usize,
    pub budget: usize,
}

/// How many chunks a run had to split to keep a request inside the model's context window
/// (M1): the chunks split, the parts that added, and the files split by line ranges.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestSplits {
    pub chunks_split: u64,
    pub parts_added: u64,
    pub files_split_by_lines: u64,
}

/// The repo-map telemetry of a run: one record per call, and every tree fallback.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoMapTelemetry {
    pub calls: Vec<RepoMapCall>,
    pub fallbacks: Vec<RepoTreeFallback>,
    /// Chunks split to fit the model's window. Zero when none was.
    #[serde(default)]
    pub splits: RequestSplits,
}

/// Why the detail-regeneration stage (rank 4) did not write a finding's full explanation on an
/// attempt, counted once per finding per attempt under one reason (a finding that fails three
/// rounds counts three times; a reply that gives it two entries, or none, still counts once).
/// Operator telemetry only: the client export and the failed-pass reason carry at most the
/// [`Self::total`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DetailRejections {
    /// The entry echoed a path or line that is not the finding's. Always 0 since the reply stopped
    /// echoing them (Camerata attaches the finding's own); kept so a ledger written before reads.
    pub mismatch: u64,
    /// The text dropped a path or identifier the short statement named.
    pub drops_named_token: u64,
    /// The text added an exploit precondition nobody had made.
    pub invented_precondition: u64,
    /// The finding's entry had no usable id or text, carried an id that is not the batch's or
    /// shared its id with another entry.
    pub missing_id: u64,
    /// A finding whose entry was lost to a reply cut off at the output limit.
    pub truncated: u64,
    /// A finding the reply gave no entry for at all.
    pub left_out: u64,
}

impl DetailRejections {
    /// Every counted attempt.
    pub fn total(&self) -> u64 {
        self.mismatch
            + self.drops_named_token
            + self.invented_precondition
            + self.missing_id
            + self.truncated
            + self.left_out
    }

    /// Add another tally to this one.
    pub fn add(&mut self, other: &Self) {
        self.mismatch += other.mismatch;
        self.drops_named_token += other.drops_named_token;
        self.invented_precondition += other.invented_precondition;
        self.missing_id += other.missing_id;
        self.truncated += other.truncated;
        self.left_out += other.left_out;
    }

    /// The one operator-table line.
    fn render(&self) -> String {
        format!(
            "detail entries turned down: {} ({} wrong place, {} dropped a name, {} added a \
             condition, {} missing id, {} cut off, {} left out)",
            self.total(),
            self.mismatch,
            self.drops_named_token,
            self.invented_precondition,
            self.missing_id,
            self.truncated,
            self.left_out
        )
    }
}

/// M4: how many review flags each stage recorded on rows, and of which kind. A flag is the
/// record of a wording problem the stage did not turn into a failure
/// ([`crate::review_flags`]). Counted where the flag is written, so the figures can be
/// reconciled against the flags the rows carry ([`Self::reconciles`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReviewFlagCounts {
    /// Flags the detail stage wrote.
    #[serde(default)]
    pub detail: u64,
    /// Flags the fix stage wrote.
    #[serde(default)]
    pub fix: u64,
    /// The same flags by kind (`precondition_added`, `unverified_name`, ...), the argument after
    /// a colon left off.
    #[serde(default)]
    pub by_kind: BTreeMap<String, u64>,
}

impl ReviewFlagCounts {
    /// Every flag recorded.
    pub fn total(&self) -> u64 {
        self.detail + self.fix
    }

    /// Whether the per-stage figures and the per-kind figures count the same flags.
    pub fn reconciles(&self) -> bool {
        self.total() == self.by_kind.values().sum::<u64>()
    }

    /// Count `flags` written by `stage`.
    pub fn record(&mut self, stage: crate::review_flags::FlagStage, flags: &[String]) {
        for flag in flags {
            match stage {
                crate::review_flags::FlagStage::Detail => self.detail += 1,
                crate::review_flags::FlagStage::Fix => self.fix += 1,
                // Counted on the scan ledger at seal, not by a model stage.
                crate::review_flags::FlagStage::Content => continue,
            }
            *self
                .by_kind
                .entry(crate::review_flags::kind_of(flag).to_string())
                .or_insert(0) += 1;
        }
    }

    /// Add another tally to this one.
    pub fn add(&mut self, other: &Self) {
        self.detail += other.detail;
        self.fix += other.fix;
        for (kind, n) in &other.by_kind {
            *self.by_kind.entry(kind.clone()).or_insert(0) += n;
        }
    }

    /// The one operator-table line.
    fn render(&self) -> String {
        let kinds = self
            .by_kind
            .iter()
            .map(|(kind, n)| format!("{n} {kind}"))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "review flags recorded: {} ({} detail, {} fix){}",
            self.total(),
            self.detail,
            self.fix,
            if kinds.is_empty() {
                String::new()
            } else {
                format!(": {kinds}")
            }
        )
    }
}

/// Thread-safe per-stage accumulator (scan passes run concurrently).
#[derive(Default)]
pub struct StageMeter {
    stages: Mutex<BTreeMap<Stage, StageUsage>>,
    /// `None` until a fix-generation pass reports; stays `None` on a run with no fix stage.
    fix_outcome: Mutex<Option<FixOutcome>>,
    routing: Mutex<Option<RoutingTelemetry>>,
    candidates: Mutex<Option<CandidateTelemetry>>,
    detail_rejections: Mutex<Option<DetailRejections>>,
    review_flags: Mutex<Option<ReviewFlagCounts>>,
    repo_maps: Mutex<Option<RepoMapTelemetry>>,
}

impl StageMeter {
    /// Fold one completion into `stage`.
    pub fn record(&self, stage: Stage, r: &LlmResponse) {
        self.record_at(stage, r, now_unix_ms());
    }

    /// [`Self::record`] with the call's end time given (Unix ms), so a test can state it.
    pub fn record_at(&self, stage: Stage, r: &LlmResponse, ended_unix_ms: u64) {
        let effort = call_effort_key(stage, &r.model, &r.backend);
        self.with_stage(stage, |u| u.fold(r, ended_unix_ms, effort));
    }

    /// A call of `stage` failed after `elapsed_ms` with no reply to bill: adds the wait to
    /// `failed_busy_ms`.
    pub fn record_failed_time(&self, stage: Stage, elapsed_ms: u64) {
        self.with_stage(stage, |u| {
            u.failed_busy_ms = u.failed_busy_ms.saturating_add(elapsed_ms);
        });
    }

    /// A turn after the first of a finder piece missed the prompt cache: adds one to the stage's
    /// `cache_miss_turns`.
    pub fn record_cache_miss_turn(&self, stage: Stage) {
        self.with_stage(stage, |u| {
            u.cache_miss_turns = u.cache_miss_turns.saturating_add(1)
        });
    }

    /// One Message Batches round of `stage`, from `started_unix_ms` to `ended_unix_ms` (its
    /// results read): widens the stage's first and last stamps to cover the round and adds the
    /// wait to `batch_wait_ms`. Batch rows carry no per-call time, so this is the stage's timing
    /// in batch mode.
    pub fn record_batch_round(&self, stage: Stage, started_unix_ms: u64, ended_unix_ms: u64) {
        self.with_stage(stage, |u| {
            u.batch_wait_ms = u
                .batch_wait_ms
                .saturating_add(ended_unix_ms.saturating_sub(started_unix_ms));
            u.first_call_unix_ms = Some(
                u.first_call_unix_ms
                    .map_or(started_unix_ms, |t| t.min(started_unix_ms)),
            );
            u.last_call_unix_ms = Some(
                u.last_call_unix_ms
                    .map_or(ended_unix_ms, |t| t.max(ended_unix_ms)),
            );
        });
    }

    /// Mark a completion that [`Self::record`] already counted as one whose output was thrown
    /// away. Adds to the stage's `wasted_*` fields only; the totals are untouched.
    pub fn record_wasted(&self, stage: Stage, r: &LlmResponse) {
        self.record_wasted_share(stage, r, 1.0);
    }

    /// Like [`Self::record_wasted`] for a completion only PART of whose output was thrown away
    /// (a batched fix call where some fixes passed the self-check and some did not): `share` is
    /// the discarded fraction, clamped to `0.0..=1.0`, and the tokens and cost are prorated by
    /// it. The call still counts once in `wasted_calls`.
    pub fn record_wasted_share(&self, stage: Stage, r: &LlmResponse, share: f64) {
        self.with_stage(stage, |u| u.fold_wasted(r, share));
    }

    /// Add to the run's fix give-up tally.
    pub fn record_fix_outcome(&self, outcome: FixOutcome) {
        self.fix_outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(FixOutcome::default)
            .add(outcome);
    }

    /// Add one repo's routing counts to the run's total.
    pub fn record_routing(&self, pairs_total: u64, pairs_skipped: u64) {
        let mut routing = self
            .routing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let r = routing.get_or_insert_with(RoutingTelemetry::default);
        r.pairs_total = r.pairs_total.saturating_add(pairs_total);
        r.pairs_skipped = r.pairs_skipped.saturating_add(pairs_skipped);
    }

    /// Add one regeneration run's rejection counts to the run's total.
    pub fn record_detail_rejections(&self, rejections: DetailRejections) {
        self.detail_rejections
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(DetailRejections::default)
            .add(&rejections);
    }

    /// Add the review flags a stage wrote on rows to the run's tally.
    pub fn record_review_flags(&self, stage: crate::review_flags::FlagStage, flags: &[String]) {
        if flags.is_empty() {
            return;
        }
        self.review_flags
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get_or_insert_with(ReviewFlagCounts::default)
            .record(stage, flags);
    }

    /// Add one (chunk, rule) decision of the candidate prefilter to the run's total.
    /// `whole_bytes` is the chunk's whole-file digest size, `sent_bytes` what the rule was sent.
    pub fn record_candidate(
        &self,
        rule_id: &str,
        locator: &str,
        outcome: CandidateOutcome,
        whole_bytes: u64,
        sent_bytes: u64,
    ) {
        self.with_candidates(|c| {
            let u = c.rules.entry(rule_id.to_string()).or_default();
            if u.locator.is_empty() {
                u.locator = locator.to_string();
            }
            let counter = match outcome {
                CandidateOutcome::Narrowed => &mut u.chunks_narrowed,
                CandidateOutcome::NoSites => &mut u.chunks_without_sites,
                CandidateOutcome::NotNarrowed => &mut u.chunks_not_narrowed,
                CandidateOutcome::Fallback => &mut u.chunks_fallback,
            };
            *counter = counter.saturating_add(1);
            u.digest_bytes_whole = u.digest_bytes_whole.saturating_add(whole_bytes);
            u.digest_bytes_sent = u.digest_bytes_sent.saturating_add(sent_bytes);
        });
    }

    /// Record one chunk's fallback to whole files.
    pub fn record_candidate_fallback(&self, fallback: CandidateFallback) {
        self.with_candidates(|c| c.fallbacks.push(fallback));
    }

    /// Record what one call's repo map held.
    pub fn record_repo_map(&self, call: RepoMapCall) {
        self.with_repo_maps(|m| m.calls.push(call));
    }

    /// Add one call's request splits to the run's total.
    pub fn record_request_splits(&self, splits: RequestSplits) {
        self.with_repo_maps(|m| {
            m.splits.chunks_split += splits.chunks_split;
            m.splits.parts_added += splits.parts_added;
            m.splits.files_split_by_lines += splits.files_split_by_lines;
        });
    }

    /// Record that a repo's file tree fell back to an outline.
    pub fn record_tree_fallback(&self, fallback: RepoTreeFallback) {
        self.with_repo_maps(|m| {
            if !m.fallbacks.contains(&fallback) {
                m.fallbacks.push(fallback);
            }
        });
    }

    fn with_repo_maps(&self, f: impl FnOnce(&mut RepoMapTelemetry)) {
        let mut maps = self
            .repo_maps
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(maps.get_or_insert_with(RepoMapTelemetry::default));
    }

    fn with_candidates(&self, f: impl FnOnce(&mut CandidateTelemetry)) {
        let mut candidates = self
            .candidates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        f(candidates.get_or_insert_with(CandidateTelemetry::default));
    }

    /// Snapshot, joined to the scan's counted-line total.
    pub fn snapshot(&self, counted_lines: usize) -> StageTelemetry {
        let fix_outcome = *self
            .fix_outcome
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let routing = *self
            .routing
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let candidates = self
            .candidates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let detail_rejections = *self
            .detail_rejections
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let repo_maps = self
            .repo_maps
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let review_flags = self
            .review_flags
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        let stages = self.lock();
        StageTelemetry {
            review_flags,
            counted_lines,
            repo_maps,
            efficiency: None,
            fix_outcome,
            routing,
            candidates,
            detail_rejections,
            stages: Stage::ALL
                .iter()
                .filter_map(|stage| {
                    stages
                        .get(stage)
                        .filter(|u| u.calls > 0)
                        .map(|usage| StageRecord {
                            stage: *stage,
                            usage: usage.clone(),
                        })
                })
                .collect(),
        }
    }

    fn with_stage(&self, stage: Stage, f: impl FnOnce(&mut StageUsage)) {
        f(self.lock().entry(stage).or_default());
    }

    /// Telemetry must never take the scan down: a poisoned lock still holds valid counters
    /// (every critical section is a handful of additions), so recover the guard.
    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<Stage, StageUsage>> {
        self.stages
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// One stage's row in a [`StageTelemetry`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StageRecord {
    pub stage: Stage,
    pub usage: StageUsage,
}

/// Immutable per-stage snapshot of one inspection.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct StageTelemetry {
    /// The `camerata count` line total for the scanned repo (same filter as the scan).
    pub counted_lines: usize,
    /// Only stages that made at least one call, in pipeline order.
    pub stages: Vec<StageRecord>,
    /// Which efficiency measures were on for this run ([`crate::efficiency`]), so a cost figure
    /// is never read without knowing what produced it. `None` for a record written before the
    /// switches existed.
    #[serde(default)]
    pub efficiency: Option<crate::efficiency::EfficiencyConfig>,
    /// The fix stage's give-up tally for the run. `None` when the fix stage never ran (or for a
    /// record written before this existed).
    #[serde(default)]
    pub fix_outcome: Option<FixOutcome>,
    /// How many (chunk, rule) pairs the rule router skipped, so the sweep can see the saving
    /// `applies_to_routing` buys. `None` when no repo reached the routing step.
    #[serde(default)]
    pub routing: Option<RoutingTelemetry>,
    /// What the candidate prefilter narrowed, per rule, and every fallback to whole files, so the
    /// sweep can see the saving `candidates_prefilter` buys and check the guard fired where it
    /// should. `None` when no rule with `candidates` ran.
    #[serde(default)]
    pub candidates: Option<CandidateTelemetry>,
    /// Why the detail-regeneration stage turned entries down, by reason. `None` when the stage
    /// never ran (or for a record written before this existed).
    #[serde(default)]
    pub detail_rejections: Option<DetailRejections>,
    /// M4: how many review flags the detail and fix stages recorded on rows, by stage and kind.
    /// `None` when no stage recorded one (or for a record written before this existed).
    #[serde(default)]
    pub review_flags: Option<ReviewFlagCounts>,
    /// What each call's repo map held and every fallback of the file tree to an outline. `None`
    /// when no scan call ran (or for a record written before this existed).
    #[serde(default)]
    pub repo_maps: Option<RepoMapTelemetry>,
}

impl StageTelemetry {
    /// The cache hit share of one stage ([`StageUsage::cache_hit_share`]). `None` when the stage
    /// made no call this run or billed no input.
    pub fn cache_hit_share(&self, stage: Stage) -> Option<f64> {
        self.stages
            .iter()
            .find(|s| s.stage == stage)
            .and_then(|s| s.usage.cache_hit_share())
    }

    /// All stages summed.
    pub fn total(&self) -> StageUsage {
        let mut t = StageUsage::default();
        for s in &self.stages {
            t.add(&s.usage);
        }
        t
    }

    /// Dollars per 1,000 counted lines; `None` when there are no counted lines.
    pub fn cost_per_1k_lines(&self) -> Option<f64> {
        per_1k(self.total().cost_usd, self.counted_lines)
    }

    /// The fixed-width per-stage table printed at the end of `camerata inspect`.
    pub fn render_table(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        writeln!(
            out,
            "== STAGE TELEMETRY (operator only; not part of the client export) =="
        )
        .ok();
        if let Some(efficiency) = &self.efficiency {
            writeln!(out, "  efficiency measures: {}", efficiency.render()).ok();
        }
        if let Some(routing) = &self.routing {
            let share = routing
                .skipped_percent()
                .map_or_else(String::new, |p| format!(" ({p:.1}%)"));
            writeln!(
                out,
                "  rule routing: {} of {} (chunk, rule) pairs not sent{share}",
                routing.pairs_skipped, routing.pairs_total
            )
            .ok();
        }
        if let Some(candidates) = &self.candidates {
            render_candidates(&mut out, candidates);
        }
        if let Some(maps) = &self.repo_maps {
            render_repo_maps(&mut out, maps);
        }
        if self.stages.is_empty() {
            writeln!(out, "  (no model call ran this scan)").ok();
            writeln!(out, "  counted lines: {}", self.counted_lines).ok();
            return out;
        }
        writeln!(
            out,
            "  {:<13} {:>5} {:>10} {:>9} {:>10} {:>10} {:>9} {:>11} {:>19} {:>9}",
            "stage",
            "calls",
            "input",
            "output",
            "cache-rd",
            "cache-wr",
            "cost",
            "$/1K lines",
            "wasted (in/out)",
            "cache-hit"
        )
        .ok();
        let row = |out: &mut String, name: &str, u: &StageUsage, lines: usize| {
            let partial = if u.cost_complete() { "" } else { " PARTIAL" };
            let per_1k =
                per_1k(u.cost_usd, lines).map_or_else(|| "n/a".to_string(), |v| format!("{v:.4}"));
            let hit = u
                .cache_hit_share()
                .map_or_else(|| "n/a".to_string(), |v| format!("{:.1}%", v * 100.0));
            writeln!(
                out,
                "  {:<13} {:>5} {:>10} {:>9} {:>10} {:>10} {:>9} {:>11} {:>19} {:>9}{partial}",
                name,
                u.calls,
                u.input_tokens,
                u.output_tokens,
                u.cache_read_input_tokens,
                u.cache_creation_input_tokens,
                format!("${:.4}", u.cost_usd),
                per_1k,
                format!("{}/{}", u.wasted_input_tokens, u.wasted_output_tokens),
                hit,
            )
            .ok();
        };
        for s in &self.stages {
            row(&mut out, s.stage.label(), &s.usage, self.counted_lines);
        }
        row(&mut out, "total", &self.total(), self.counted_lines);
        for s in &self.stages {
            let models = s.usage.render_models();
            if !models.is_empty() {
                writeln!(out, "  {} model: {models}", s.stage.label()).ok();
            }
            if s.stage == Stage::Finder || s.usage.cache_miss_turns > 0 {
                writeln!(
                    out,
                    "  {} cache-miss turns: {} (turns after a piece's first that did not read \
                     the conversation from the cache)",
                    s.stage.label(),
                    s.usage.cache_miss_turns
                )
                .ok();
            }
        }
        if let Some(rejections) = &self.detail_rejections {
            writeln!(out, "  {}", rejections.render()).ok();
        }
        if let Some(flags) = &self.review_flags {
            writeln!(out, "  {}", flags.render()).ok();
        }
        if let Some(fix) = &self.fix_outcome {
            let rate = fix
                .give_up_rate()
                .map_or_else(|| "n/a".to_string(), |r| format!("{:.1}%", r * 100.0));
            writeln!(
                out,
                "  fix give-up rate: {rate} ({} of the {} findings the fix model answered ended \
                 with no fix that passed the self-check; {} findings were not answered: {} \
                 stopped by the spend limit, {} failed in transport; {} used the authored \
                 remediation with no model call)",
                fix.gave_up,
                fix.answered,
                fix.cap_stopped + fix.transport_failed,
                fix.cap_stopped,
                fix.transport_failed,
                fix.authored_without_model
            )
            .ok();
        }
        writeln!(out, "  counted lines: {}", self.counted_lines).ok();
        out
    }
}

/// The repo-map lines of the stage table: how many calls carried a symbols section and how many
/// files they covered, and each fallback of the tree to an outline.
fn render_repo_maps(out: &mut String, maps: &RepoMapTelemetry) {
    use std::fmt::Write as _;
    if !maps.calls.is_empty() {
        let n = maps.calls.len();
        let with: usize = maps.calls.iter().map(|c| c.files_with_symbols).sum();
        let outlined = maps.calls.iter().filter(|c| c.outlined_files > 0).count();
        writeln!(
            out,
            "  repo map: {n} call(s); {} file(s) with symbols per call on average; {outlined} \
             call(s) carried an outline instead of the full file tree",
            with / n
        )
        .ok();
    }
    if maps.splits.parts_added > 0 {
        writeln!(
            out,
            "  window splits: {} chunk(s) were over the model's context window and became {} more \
             request(s); {} file(s) were split by line ranges",
            maps.splits.chunks_split, maps.splits.parts_added, maps.splits.files_split_by_lines
        )
        .ok();
    }
    for f in &maps.fallbacks {
        writeln!(
            out,
            "  repo map FALLBACK: {} has {} files, and its path-only tree (about {} tokens) \
             exceeds the {} token budget, so calls carried a directory outline (disclosed in the \
             report as a coverage limitation)",
            f.repo, f.files, f.tree_tokens, f.budget
        )
        .ok();
    }
}

fn per_1k(cost_usd: f64, counted_lines: usize) -> Option<f64> {
    if counted_lines == 0 {
        return None;
    }
    Some(cost_usd / (counted_lines as f64 / 1000.0))
}

/// The default regression threshold, per the spike's acceptance rule: cost per 1K counted lines
/// may not rise more than 15% against the previous sweep without a noted change.
pub const DEFAULT_COST_REGRESSION_PCT: f64 = 15.0;

/// Outcome of comparing two telemetry records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegressionVerdict {
    Within,
    Regressed,
    /// The records cannot be compared (no lines, no cost, or partial cost). Callers treat this
    /// as a failure to check, never as a pass.
    NotComparable,
}

/// One stage whose cost per 1K lines moved between the two records.
#[derive(Debug, Clone, PartialEq)]
pub struct StageCostChange {
    pub stage: Stage,
    pub baseline_per_1k: f64,
    pub current_per_1k: f64,
    pub change_pct: f64,
}

/// The result of [`cost_regression`].
#[derive(Debug, Clone, PartialEq)]
pub struct CostRegression {
    pub verdict: RegressionVerdict,
    pub threshold_pct: f64,
    pub baseline_per_1k: Option<f64>,
    pub current_per_1k: Option<f64>,
    /// Percent change of the overall cost per 1K lines (`None` when not comparable).
    pub change_pct: Option<f64>,
    /// Why the records were not comparable (empty otherwise).
    pub reason: String,
    /// Stages (present in both records) whose own cost per 1K lines rose above the threshold.
    pub stage_regressions: Vec<StageCostChange>,
}

impl CostRegression {
    pub fn is_regression(&self) -> bool {
        self.verdict == RegressionVerdict::Regressed
    }

    /// A short operator-readable verdict.
    pub fn render(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::new();
        match self.verdict {
            RegressionVerdict::NotComparable => {
                write!(
                    out,
                    "cost regression check: NOT COMPARABLE ({})",
                    self.reason
                )
                .ok();
            }
            verdict => {
                let label = if verdict == RegressionVerdict::Regressed {
                    "REGRESSION"
                } else {
                    "ok"
                };
                write!(
                    out,
                    "cost regression check: {label}: ${:.4} -> ${:.4} per 1K counted lines \
                     ({:+.1}%, threshold +{:.1}%)",
                    self.baseline_per_1k.unwrap_or(0.0),
                    self.current_per_1k.unwrap_or(0.0),
                    self.change_pct.unwrap_or(0.0),
                    self.threshold_pct,
                )
                .ok();
                for c in &self.stage_regressions {
                    write!(
                        out,
                        "\n  stage {}: ${:.4} -> ${:.4} per 1K ({:+.1}%)",
                        c.stage.label(),
                        c.baseline_per_1k,
                        c.current_per_1k,
                        c.change_pct,
                    )
                    .ok();
                }
            }
        }
        out
    }
}

/// Compare two telemetry records of the SAME fixture. Flags a regression when the current cost
/// per 1K counted lines exceeds the baseline's by more than `threshold_pct` percent.
pub fn cost_regression(
    baseline: &StageTelemetry,
    current: &StageTelemetry,
    threshold_pct: f64,
) -> CostRegression {
    let not_comparable = |reason: String| CostRegression {
        verdict: RegressionVerdict::NotComparable,
        threshold_pct,
        baseline_per_1k: baseline.cost_per_1k_lines(),
        current_per_1k: current.cost_per_1k_lines(),
        change_pct: None,
        reason,
        stage_regressions: Vec::new(),
    };
    for (name, t) in [("baseline", baseline), ("current", current)] {
        if t.counted_lines == 0 {
            return not_comparable(format!("the {name} record has no counted lines"));
        }
        let total = t.total();
        if total.calls == 0 {
            return not_comparable(format!("the {name} record made no model call"));
        }
        if !total.cost_complete() {
            return not_comparable(format!(
                "the {name} record's cost is partial (some calls reported no cost)"
            ));
        }
    }
    let (Some(base), Some(cur)) = (baseline.cost_per_1k_lines(), current.cost_per_1k_lines())
    else {
        return not_comparable("a record has no cost per 1K lines".to_string());
    };
    if base <= 0.0 {
        return not_comparable("the baseline cost is zero".to_string());
    }
    let change_pct = (cur - base) / base * 100.0;
    let stage_regressions = Stage::ALL
        .iter()
        .filter_map(|stage| {
            let b = per_1k(stage_cost(baseline, *stage)?, baseline.counted_lines)?;
            let c = per_1k(stage_cost(current, *stage)?, current.counted_lines)?;
            (b > 0.0 && (c - b) / b * 100.0 > threshold_pct).then(|| StageCostChange {
                stage: *stage,
                baseline_per_1k: b,
                current_per_1k: c,
                change_pct: (c - b) / b * 100.0,
            })
        })
        .collect();
    CostRegression {
        verdict: if change_pct > threshold_pct {
            RegressionVerdict::Regressed
        } else {
            RegressionVerdict::Within
        },
        threshold_pct,
        baseline_per_1k: Some(base),
        current_per_1k: Some(cur),
        change_pct: Some(change_pct),
        reason: String::new(),
        stage_regressions,
    }
}

fn stage_cost(t: &StageTelemetry, stage: Stage) -> Option<f64> {
    t.stages
        .iter()
        .find(|s| s.stage == stage)
        .map(|s| s.usage.cost_usd)
}

/// The candidate-prefilter lines of [`StageTelemetry::render_table`]: one summary line, one line
/// per rule, one line per fallback.
fn render_candidates(out: &mut String, c: &CandidateTelemetry) {
    use std::fmt::Write as _;
    let whole: u64 = c.rules.values().map(|u| u.digest_bytes_whole).sum();
    let share = if whole > 0 {
        format!(" ({:.1}%)", c.bytes_saved() as f64 * 100.0 / whole as f64)
    } else {
        String::new()
    };
    writeln!(
        out,
        "  candidate prefilter: {} rules, {} of {} digest bytes not sent{share}, {} fallbacks to whole files",
        c.rules.len(),
        c.bytes_saved(),
        whole,
        c.fallbacks.len()
    )
    .ok();
    for (id, u) in &c.rules {
        writeln!(
            out,
            "    {id} [{}]: narrowed {}, no sites {}, not narrowed {}, fallback {}; {} bytes saved",
            u.locator,
            u.chunks_narrowed,
            u.chunks_without_sites,
            u.chunks_not_narrowed,
            u.chunks_fallback,
            u.bytes_saved()
        )
        .ok();
    }
    for f in &c.fallbacks {
        writeln!(
            out,
            "    fallback: {} {} chunk {} [{}]: {}",
            f.repo, f.group, f.chunk, f.locator, f.reason
        )
        .ok();
    }
}

#[cfg(test)]
mod tests;
