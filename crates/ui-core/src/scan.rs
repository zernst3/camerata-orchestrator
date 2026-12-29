//! Scan-surface formatting helpers, extracted from the scan UI. Pure string/number formatting with no
//! rendering-framework dependency, unit-tested here.

use camerata_api_types::project::ProjectBackend;

pub mod ai_app;
pub mod chain_stack;
pub mod inspection_run;
pub mod stage_effort;

pub use stage_effort::RunEfforts;

/// Human-readable token count by magnitude (900 -> "900", 2_000 -> "2k", 2_000_000 -> "2.0M").
pub fn human_tokens(t: u64) -> String {
    if t >= 1_000_000 {
        format!("{:.1}M", t as f64 / 1_000_000.0)
    } else if t >= 1_000 {
        format!("{:.0}k", t as f64 / 1_000.0)
    } else {
        t.to_string()
    }
}

/// Display label for a deterministic scan tool (known tools get a friendly name; others pass through).
pub fn det_tool_label(tool: &str) -> String {
    match tool {
        "floor" => "Security floor".to_string(),
        "unrouted" => "Unrouted rules".to_string(),
        other => other.to_string(),
    }
}

/// The default triage/finding status (`"active"`).
pub fn default_finding_status() -> String {
    "active".to_string()
}

/// What the cockpit's "Spend limit (USD)" field holds when it opens: blank, which is NO limit.
/// A real inspection runs to completion whatever it costs; a limit is something the operator
/// chooses to add (the pre-flight still prints the expected cost and the ceiling). The command
/// line is the same: no `--max-cost-usd`, no limit.
pub const DEFAULT_SPEND_LIMIT_TEXT: &str = "";

/// Parse the scan settings' "spend limit" field (US dollars). Blank means no limit. A value
/// that is not a positive number is an ERROR the caller must show, never silently "no limit":
/// a typo must not remove the guard. A leading `$` and thousands commas are accepted.
pub fn parse_spend_limit(text: &str) -> Result<Option<f64>, String> {
    let cleaned: String = text
        .trim()
        .trim_start_matches('$')
        .chars()
        .filter(|c| *c != ',')
        .collect();
    if cleaned.is_empty() {
        return Ok(None);
    }
    match cleaned.parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(Some(v)),
        _ => Err(format!(
            "The spend limit \"{}\" is not a positive dollar amount. Enter a number such as 25, \
             or clear the field for no limit.",
            text.trim()
        )),
    }
}

/// The mode string [`estimate_audit_cost`] should price for the picker's `mode`. `auto` (the
/// default) and `job` (a background job, which sends `auto`) leave the choice to the server,
/// which runs a Message Batch on the API backend and real time on the CLI backend (rank 2,
/// `camerata_server::ai_audit::resolve_scan_mode`), so they are priced as that. The server can
/// have the `batch_default` switch off, which this side cannot see; then the estimate is the
/// batch price for a real-time run, an approximation like the rest of the estimate. A named
/// mode is priced as itself.
pub fn estimate_mode(mode: &str, backend: ProjectBackend) -> &str {
    match (mode, backend) {
        ("auto" | "job", ProjectBackend::Api) => "batch",
        ("auto" | "job", ProjectBackend::Cli) => "parallel",
        (other, _) => other,
    }
}

/// The mode a SHOWN cost estimate is priced in (GitHub #336): the mode the engine really runs
/// `mode` as on `backend`. [`estimate_mode`] first; then batch on the CLI backend, which cannot
/// use Message Batches and runs the scan in real time (parallel), is priced as that real-time run.
/// Every shown estimate is at API prices, so this mode is priced with the API backend's
/// arithmetic ([`cockpit_run_estimate`]); the batch discount is in the figure exactly when this
/// returns `batch`.
pub fn priced_mode(mode: &str, backend: ProjectBackend) -> &str {
    match (estimate_mode(mode, backend), backend) {
        ("batch", ProjectBackend::Cli) => "parallel",
        (other, _) => other,
    }
}

/// How many findings one detail-regeneration call covers (rank 4, `terse_output`). The server's
/// regeneration stage (`camerata_server::ai_audit::detail_regen`) takes its batch size from here,
/// so the estimate and the stage cannot drift apart.
pub const REGEN_BATCH_SIZE: usize = 10;

/// The output budget per finding of a regeneration call (the stage's `max_tokens` per finding).
/// Measured: a full detail with its JSON wrapping is about 280 output tokens, so a batch of
/// [`REGEN_BATCH_SIZE`] asks for about 4,500.
pub const REGEN_TOKENS_PER_FINDING: u32 = 450;

/// Attempts per finding: the first, a repeat in half-size batches for what the first left out or
/// failed, and a last round of one finding to a call for any straggler.
pub const REGEN_ROUNDS: usize = 3;

/// The batch size of regeneration round `round` (0-based): the full batch, half of it, then one
/// at a time. The server's stage takes its round sizes from here, and so does the estimate.
pub fn regen_round_batch_size(round: usize) -> usize {
    match round {
        0 => REGEN_BATCH_SIZE,
        1 => REGEN_BATCH_SIZE.div_ceil(2),
        _ => 1,
    }
}

/// The floor of `max_tokens` for a call that describes several items (the flat budget every
/// aggregate stage had before its budget scaled): a call of one finding is still allowed this
/// many output tokens. The server's `scaled_max_tokens` clamps to it.
pub const AGGREGATE_MAX_TOKENS_FLOOR: u32 = 4096;

/// The RUNAWAY CEILING of `max_tokens` for one call: a guard against a model stuck repeating
/// itself, not a budget (a reply that finishes costs what it generated, whatever the cap). The
/// API leg streams, so a long reply no longer races a total timeout and the ceiling can sit far
/// above any real reply (a full 15-rule scan at high effort asks for 31,200); the transport
/// clamps every request to its model's own output limit (128,000 for the 5.x models).
pub const AGGREGATE_MAX_TOKENS_CEILING: u32 = 64_000;

/// The effort the scan stage asks for (`output_config.effort`). The scan's judgment is the
/// product, so it keeps `high` on every model: never lowered without an answer-key comparison.
pub const SCAN_EFFORT: &str = "high";

/// The effort the detail-regeneration stage asks for. It rewrites a sentence the scan already
/// wrote, so `medium` is enough.
pub const DETAIL_EFFORT: &str = "medium";

/// The effort the calibration stage asks for: one verdict per finding from the finding's own
/// text, so `medium`.
pub const CALIBRATION_EFFORT: &str = "medium";

/// The effort the group-review stage (stage 2) asks for: one structured reading of a whole rule
/// group, sorting its sites by cause and choosing what the architect should look at. `medium`
/// until the model comparison (M10) says whether `high` earns its thinking tokens.
pub const GROUP_REVIEW_EFFORT: &str = "medium";

/// The effort the alternatives stage asks for: pick one documented option per rule from the
/// evidence shown, so `medium`.
pub const ALTERNATIVES_EFFORT: &str = "medium";

/// The effort the rule fit judge asks for (#616): for each finder-named id, pick one library rule
/// from a short list or none. A wrong pick mislabels a client finding, so it reads with care, and
/// the answer is one id and one sentence, so `medium`.
pub const RULE_FIT_EFFORT: &str = "medium";

/// The effort the fix stage asks for: one concrete sentence per finding, so `low`.
pub const FIX_EFFORT: &str = "low";

/// How many output tokens a model may spend THINKING before it writes, per effort, on top of the
/// reply's text. The 5.x models think adaptively and thinking counts against `max_tokens`, so a
/// cap sized for the visible text alone cuts the reply off with nothing in it. Measured from the
/// stored replies of the two efficiency runs on the supabase-portal fixture (output tokens
/// billed minus the reply text, by stage, Haiku 5.5 at its forced `high`): scan replies thought
/// 5,154 tokens on average, 7,218 at the 90th percentile and 14,864 at most; detail 865 on
/// average and 2,402 at most; the fix stage, which already ran at `low`, 382 on average, 492 at
/// the 90th percentile and 2,973 at most. Sonnet 5.5 thought far less (scan 703 on average,
/// calibration 80, detail 41). So `high` gets 12,000 (above the 90th percentile with room for
/// the long tail the headroom factor and the ceiling then cover), `medium` 4,000 (above the
/// largest detail reply) and `low` 2,000 (above the fix stage's 90th percentile by a wide
/// margin). An effort this table does not know gets the `high` figure.
pub fn thinking_allowance_tokens(effort: &str) -> u32 {
    match effort {
        "low" => 2_000,
        "medium" => 4_000,
        _ => 12_000,
    }
}

/// How many times the work's visible text a reply's cap allows. A cap is a runaway guard and not a
/// budget: the API bills the tokens a reply actually generates, so a cap of twice the expected
/// text costs exactly what a tight one does on every reply that finishes, and it is the tight cap
/// that turns a slightly long reply into a cut-off, a retry and a second payment.
pub const OUTPUT_HEADROOM_FACTOR: u32 = 2;

/// The `max_tokens` for a reply whose expected visible text is `text_tokens` and which runs at
/// `effort`: the work with headroom plus the thinking allowance,
/// `OUTPUT_HEADROOM_FACTOR x text + thinking_allowance_tokens(effort)`, within the aggregate floor
/// and the runaway ceiling.
pub fn output_cap_tokens(text_tokens: u32, effort: &str) -> u32 {
    text_tokens
        .saturating_mul(OUTPUT_HEADROOM_FACTOR)
        .saturating_add(thinking_allowance_tokens(effort))
        .clamp(AGGREGATE_MAX_TOKENS_FLOOR, AGGREGATE_MAX_TOKENS_CEILING)
}

/// The `max_tokens` a regeneration call of `findings` findings asks for: the per-finding text
/// budget with headroom plus the thinking allowance of the stage's effort ([`DETAIL_EFFORT`]),
/// within the aggregate floor and the runaway ceiling, exactly as the server sizes the request.
pub fn regen_call_max_tokens(findings: usize) -> u32 {
    regen_call_max_tokens_at(findings, DETAIL_EFFORT)
}

/// [`regen_call_max_tokens`] at `effort`: the project's saved Detail writing effort (#673).
pub fn regen_call_max_tokens_at(findings: usize, effort: &str) -> u32 {
    output_cap_tokens(
        (findings as u32).saturating_mul(REGEN_TOKENS_PER_FINDING),
        effort,
    )
}

/// Estimator assumption: input tokens per finding of a regeneration call (the finding's rule
/// directive, short statement, snippet, six lines of code either side and at most 20 excerpt
/// lines from the files it names). An estimate, not a measurement.
const REGEN_INPUT_TOKENS_PER_FINDING: f64 = 900.0;

/// Estimator assumption: the regeneration system prompt, sent once per call.
const REGEN_SYSTEM_PROMPT_TOKENS: f64 = 450.0;

/// Estimator assumption: scan output tokens per reported finding (a finding with its full detail,
/// which is what the estimator's scan output models). The finding count the regeneration term is
/// sized from is the scan output divided by this, rounded up; the lower this is the more findings
/// are assumed, so the term errs high.
pub const REGEN_SCAN_TOKENS_PER_FINDING: f64 = 300.0;

/// Stage 1 calibration is one structured call per site (the server's
/// `ai_audit::calibration`). Each call carries the same system prompt and shared prefix (about
/// 8.7 KB, 2,900 tokens) and the site's own text with its code window (about 1.7 KB, 560
/// tokens), and writes one verdict. MEASURED on the scripted 12-site fixture of
/// `calibration_tests::prompt_size_per_site_on_the_scripted_fixture`; a server test pins the
/// prefix figure to the real prompt so it cannot drift.
pub const CALIBRATION_PREFIX_TOKENS: f64 = 2_900.0;
/// See [`CALIBRATION_PREFIX_TOKENS`]: the part of a stage 1 request that is the site's own.
pub const CALIBRATION_SITE_INPUT_TOKENS: f64 = 560.0;
/// The verdict one site's reply holds; the server's cap per site is built from the same figure.
pub const CALIBRATION_OUTPUT_TOKENS_PER_SITE: f64 = 150.0;

/// What the Claude Code CLI itself adds to EVERY call it makes, on top of the stage's own prompt,
/// written to the prompt cache each time: its framing of the request. The calls go out with no
/// tools and the caller's own system prompt in place of the CLI's, so this is small now.
/// MEASURED on the two complete cli runs made since: the stage 1 calibration calls of lumen
/// (141 calls, run 20261106T233054) wrote 1,983 tokens each and of the supabase-portal fixture
/// (102 calls) 2,566 each, against a 560-token site prompt, so 1.4k to 2.0k of overhead; stage 2
/// wrote 1,397 (lumen) and 1,982 (supabase-portal) tokens a call. It was 7,500 on the runs made
/// before the change (faktura, tutorly and the first lumen run of 2026-11-05, which wrote about
/// 11,000 tokens a stage 1 call), which is why those runs cost three times what the same repos
/// cost now. The API backend pays none of it.
pub const CLI_CALL_OVERHEAD_TOKENS: f64 = 1_700.0;
/// What a prompt-cache WRITE costs on the CLI backend, as a multiple of the input price. The CLI
/// writes its cache with the one-hour lifetime, which bills at twice the input price (the API's
/// default five-minute write is 1.25 times). MEASURED: Opus 5.5 stage 1 calls billed $0.093
/// each for 11.0k written tokens at $4 per million, which is exactly twice the input price.
pub const CLI_CACHE_WRITE_MULT: f64 = 2.0;
/// The model whose rates the CLI backend bills a request for the fast model (`claude-haiku-5-5`),
/// as a stand-in for the calibration model. MEASURED, not understood: on all five complete cli
/// runs the fix stage and the clone judge, requested on `claude-haiku-5-5`, billed to the cent at
/// the Opus 5.5 rate for their tokens (lumen: 143,154 tokens written and 63,051 written out came
/// to $2.4066 at $8 and $20 per million). The estimate prices them at the calibration model's
/// rates on the CLI backend until the cause is found.
pub const CLI_FAST_MODEL_BILLED_AS_CALIBRATION: bool = true;

/// What stage 1 costs over a number of sites.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalibrationEstimate {
    /// Model calls: one per site.
    pub calls: usize,
    /// Input tokens in full-price equivalents, the shared prefix at its cache price.
    pub input_tokens: f64,
    /// Output tokens, before the model's own scale.
    pub output_tokens: f64,
}

/// Stage 1 over `sites`: one call each. The prefix is written to the prompt cache once and read
/// back at the cache price by every later call on the API backend; every CLI call is a fresh
/// subprocess with no shared cache, so each pays the write.
pub fn calibration_estimate(sites: f64, backend: ProjectBackend) -> CalibrationEstimate {
    const CACHE_WRITE_MULT: f64 = 1.25;
    const CACHE_READ_MULT: f64 = 0.10;
    let calls = sites.max(0.0) as usize;
    if calls == 0 {
        return CalibrationEstimate {
            calls: 0,
            input_tokens: 0.0,
            output_tokens: 0.0,
        };
    }
    // The system prompt and shared prefix are the same bytes on every call, so they are written
    // once and read back by the rest (on the CLI backend too, now that its calls carry no tools:
    // 2,800 of the 3,500 tokens a call read came from the cache). What each call writes is its
    // own site text; on the CLI backend also its own overhead, at the CLI's write price.
    let prefix = match backend {
        ProjectBackend::Cli => {
            CALIBRATION_PREFIX_TOKENS * CLI_CACHE_WRITE_MULT
                + CALIBRATION_PREFIX_TOKENS * CACHE_READ_MULT * (calls - 1) as f64
        }
        ProjectBackend::Api => {
            CALIBRATION_PREFIX_TOKENS * CACHE_WRITE_MULT
                + CALIBRATION_PREFIX_TOKENS * CACHE_READ_MULT * (calls - 1) as f64
        }
    };
    let per_call_own = match backend {
        ProjectBackend::Cli => {
            (CALIBRATION_SITE_INPUT_TOKENS + CLI_CALL_OVERHEAD_TOKENS) * CLI_CACHE_WRITE_MULT
        }
        ProjectBackend::Api => CALIBRATION_SITE_INPUT_TOKENS,
    };
    CalibrationEstimate {
        calls,
        input_tokens: calls as f64 * per_call_own + prefix,
        output_tokens: calls as f64 * CALIBRATION_OUTPUT_TOKENS_PER_SITE,
    }
}

/// Stage 2, the group reviewer (the server's `ai_audit::group_review`), is one real-time call per
/// rule. Each call carries the system prompt (about 5 KB of rules plus the untrusted-content
/// clause), the rule text and one line per site (path, severity, what stage 1 said, its reason, the
/// headline), and writes the summary, the rule groups by index and the few escalations. No batch
/// discount and no cache breakpoint: the architect is waiting on it. Pinned to the real prompt by
/// `group_review_tests::the_estimators_figures_cover_the_real_prompt`.
pub const GROUP_REVIEW_SYSTEM_TOKENS: f64 = 2_100.0;
/// See [`GROUP_REVIEW_SYSTEM_TOKENS`]: the repository line, the rule text and the hint header.
pub const GROUP_REVIEW_CALL_OVERHEAD_TOKENS: f64 = 400.0;
/// See [`GROUP_REVIEW_SYSTEM_TOKENS`]: one site's line, at full width (an 80-character path, a
/// 160-character headline and a 200-character stage 1 reason).
pub const GROUP_REVIEW_INPUT_TOKENS_PER_SITE: f64 = 140.0;
/// The reply's budget per site (its index in a sub-group and its share of the sub-group summaries
/// and the other entries); the server's cap per call is built from the same figure.
pub const GROUP_REVIEW_OUTPUT_TOKENS_PER_SITE: f64 = 40.0;
/// The reply's fixed part: the rule summary, a sub-group with its summary and the entries, which
/// a one-site group writes as much of as a big one. MEASURED: 90 calls of the faktura cli run
/// averaged 1,048 output tokens at about 1.3 sites each.
pub const GROUP_REVIEW_OUTPUT_TOKENS_PER_CALL: f64 = 950.0;
/// The curve stage 2's calls are quoted from. A call reads one rule, and a site lands in one
/// of the rules in play, so the rules that get a site are `rules * (1 - exp(-sites / (k * rules)))`:
/// close to one rule per site while there are few sites, and approaching the rule count (never
/// reaching it) as they pile up. A fixed number of sites to a call could not do that: it quoted
/// every rule as soon as the sites passed 1.3 times the rules, 2x to 3x over for a repo in which
/// few rules fire.
///
/// `k` is FITTED to the ledgers of five saved runs (the faktura cli run and the four accuracy
/// round runs: faktura, lumen, supabase portal, tutorly). Each gives a `k` of its own, 0.85 to
/// 1.19 (a `k` of 1 is the model where every site is equally likely to land in any rule). The
/// constant is the SMALLEST, 0.85, because a smaller `k` gives more groups: the quote is then not
/// under any of the five runs, and over them by 6 to 21 percent. It errs high on purpose, since
/// the figure gates a spend limit. The scan ledger (`GroupReviewCounts`) records each run's
/// sites, groups and rules, so the next fit reads the next runs.
pub const GROUP_REVIEW_SATURATION_K: f64 = 0.85;
/// The most sites one group reviewer call is asked about (`group_review::MAX_CHUNK_MEMBERS`).
pub const GROUP_REVIEW_MAX_CHUNK_SITES: f64 = 150.0;

/// The constants of the run estimate that are FITTED to saved runs, gathered so a fit made from
/// some of the runs can be tried on one it was not made from (the leave-one-out check in
/// `saved_runs_tests`). The tokens a stage writes per unit are the largest value any saved run
/// showed, so the quote is not under any of them; the sites per file are the median, which the
/// comment on [`RUN_FIT`] explains. The comments there name the runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RunFit {
    /// Sites stage 1 calibrates per file the scan reads.
    pub sites_per_file: f64,
    /// The most sites per file any run showed, which the ceiling beside the estimate is quoted on.
    pub sites_per_file_high: f64,
    /// Input tokens the fix stage writes per site on the CLI backend (the CLI's own prompt of each
    /// call is priced beside it).
    pub fix_cli_input_tokens_per_site: f64,
    /// Output tokens the fix stage writes per site on the CLI backend.
    pub fix_cli_output_tokens_per_site: f64,
    /// Tokens a stage 2 call writes to the cache on the CLI backend before its site lines: the
    /// rule text and the CLI's own framing.
    pub group_review_cli_tokens_per_call: f64,
    /// What the duplicate check does for a problem.
    pub duplicate_check: DuplicateCheckFit,
}

/// The fit the estimate is made with, FITTED on 2026-11-08 to the ledgers of four complete cli runs
/// of the engine as it stands (1ada6108): the supabase portal fixture (36 files, 80 sites),
/// faktura (39 files, 119 sites), tutorly (45 files, 132 sites) and the lumen run of 2026-11-06
/// (54 files, 141 sites). The tokens written per unit are the largest value any of the four showed,
/// rounded up, so the quote is not under any of them; the sites per file are their median, not the
/// largest, because repositories differ in them by more than the whole band the quote is held to
/// (80 sites for 36 files and 119 for 39, at the same code size), and the largest would quote the
/// 36-file repository 1.5 times what it cost. `saved_runs_tests` holds the runs, checks these against them and
/// leaves each run out of the fit in turn. The scan ledger records `files` beside the sites and
/// groups ([`GroupReviewCounts`] in the server crate), so the next fit reads the next runs.
pub const RUN_FIT: RunFit = RunFit {
    // 2.22, 3.05, 2.93 and 2.61 sites a file: the median is 2.77.
    sites_per_file: 2.78,
    // 300 sites over 87 files (hearth, run of 2026-11-05, engine 74d3ef07, whose calibration stage
    // finished before the run was stopped): the largest rate seen in any run. That engine
    // calibrated about 12 percent more sites than today's, so it is a high side, not an expectation.
    sites_per_file_high: 3.45,
    // The fix stage wrote 929, 955, 1,006 and 931 tokens to the cache per site beyond the CLI's own
    // prompt of each call (the old 1,200 was 20 percent over the largest).
    fix_cli_input_tokens_per_site: 1_010.0,
    // 413, 456, 446 and 447 output tokens per site (the old 600 was a third over).
    fix_cli_output_tokens_per_site: 460.0,
    // A stage 2 call wrote 1,176, 1,165, 1,174 and 1,157 tokens before its site lines (the old
    // 2,100, the rule text plus the 1,700 the CLI was thought to add, was 80 percent over).
    group_review_cli_tokens_per_call: 1_180.0,
    duplicate_check: DUPLICATE_CHECK_FIT,
};

/// What stage 2 costs over a number of sites.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GroupReviewEstimate {
    /// Model calls: one per rule with a site (never more than the rules), at least one per 150 sites.
    pub calls: usize,
    /// Input tokens in full-price equivalents (nothing is shared between calls).
    pub input_tokens: f64,
    /// Output tokens, before the model's own scale.
    pub output_tokens: f64,
}

/// Stage 2 over `sites` found by `rules` selected rules on `backend`. A group is one rule, so
/// there are never more groups than rules; a group over 150 sites is read in more than one call.
/// The CLI backend adds its own per-call prompt, written to the cache at twice the input price
/// ([`CLI_CALL_OVERHEAD_TOKENS`]); the API backend sends the prompt once at the input price.
pub fn group_review_estimate(
    sites: f64,
    rules: usize,
    backend: ProjectBackend,
) -> GroupReviewEstimate {
    group_review_estimate_with(&RUN_FIT, sites, rules, backend)
}

/// [`group_review_estimate`] with the fitted constants given, so a fit made from some of the saved
/// runs can be tried on one it was not made from.
pub fn group_review_estimate_with(
    fit: &RunFit,
    sites: f64,
    rules: usize,
    backend: ProjectBackend,
) -> GroupReviewEstimate {
    let sites = sites.max(0.0);
    if sites < 1.0 {
        return GroupReviewEstimate {
            calls: 0,
            input_tokens: 0.0,
            output_tokens: 0.0,
        };
    }
    // The curve over the rules in play, and never more groups than sites (a group needs one).
    let rules_in_play = rules.max(1) as f64;
    let groups = (rules_in_play
        * (1.0 - (-sites / (GROUP_REVIEW_SATURATION_K * rules_in_play)).exp()))
    .min(sites)
    .ceil();
    let calls = groups
        .max((sites / GROUP_REVIEW_MAX_CHUNK_SITES).ceil())
        .max(1.0);
    let per_call = GROUP_REVIEW_SYSTEM_TOKENS + GROUP_REVIEW_CALL_OVERHEAD_TOKENS;
    let prompt = calls * per_call + sites * GROUP_REVIEW_INPUT_TOKENS_PER_SITE;
    let input_tokens = match backend {
        // The system prompt is the same on every call: written once and read back by the rest
        // (1,400 to 2,000 tokens a call written, 2,400 read, in the two runs measured). What a
        // call writes is its rule text, its site lines and the CLI's overhead.
        ProjectBackend::Cli => {
            let own = calls * fit.group_review_cli_tokens_per_call
                + sites * GROUP_REVIEW_INPUT_TOKENS_PER_SITE;
            own * CLI_CACHE_WRITE_MULT
                + GROUP_REVIEW_SYSTEM_TOKENS * CLI_CACHE_WRITE_MULT
                + GROUP_REVIEW_SYSTEM_TOKENS * 0.10 * (calls - 1.0).max(0.0)
        }
        ProjectBackend::Api => prompt,
    };
    GroupReviewEstimate {
        calls: calls as usize,
        input_tokens,
        output_tokens: calls * GROUP_REVIEW_OUTPUT_TOKENS_PER_CALL
            + sites * GROUP_REVIEW_OUTPUT_TOKENS_PER_SITE,
    }
}

/// The output budget of the scan stage per rule in a rule batch, in tokens. MEASURED, not
/// guessed: a smoke run of the 152-rule library over a 36-file repository (every efficiency
/// switch on, terse output) spent 190323 scan output tokens over 20 answered rule batches of at
/// most 15 rules, which is 9516 per batch or 634 per rule (rounded up to 640), and 8 replies hit
/// the flat 8192 cap. The server sizes each scan request's `max_tokens` from this
/// (`camerata_server::ai_audit::scan_max_tokens`) and the estimator prices the scan's output from
/// it, so the cap, the estimate and the measurement cannot drift apart.
pub const SCAN_OUTPUT_TOKENS_PER_RULE: u32 = 640;

/// The output budget of the alternatives (rule-recommendation) stage per rule in its batch, in
/// tokens. Each entry carries the chosen option id, 1 to 3 sentences of reasoning, an evidence
/// `file:line`, a site count and the observed options. MEASURED from the same smoke run: the stage
/// made 2 calls and produced 8192 output tokens, every call stopped at the flat 4096 cap, and the
/// smaller of its two batches held 9 rules. A 9-rule batch that fills 4096 tokens needs at least
/// 456 per rule; 600 leaves headroom. The server sizes each request's `max_tokens` from this
/// (`camerata_server::ai_audit::alternatives_max_tokens`) and the estimator prices the stage's
/// output from it.
pub const ALTERNATIVES_OUTPUT_TOKENS_PER_RULE: u32 = 600;

/// The least a scan request is ever allowed to produce: the flat cap the scan used before it
/// scaled with the rules in the batch. A batch of a few rules keeps exactly this.
pub const SCAN_MAX_TOKENS_FLOOR: u32 = 8_192;

/// The detail-regeneration stage's share of a pre-flight estimate (rank 4, `terse_output`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegenerationEstimate {
    /// Findings the stage is assumed to write the detail of.
    pub findings: f64,
    /// Model calls, over every round the stage may run.
    pub calls: usize,
    /// Input tokens, over every round.
    pub input_tokens: f64,
    /// Output tokens, over every round.
    pub output_tokens: f64,
}

/// The EXPECTED cost of regenerating the full `detail` of the findings a scan of
/// `scan_out_tokens` output tokens implies: the usual run, where every finding comes back in the
/// first round ([`REGEN_BATCH_SIZE`] findings to a call) and each finding writes about its
/// [`REGEN_TOKENS_PER_FINDING`] output tokens. This is the figure the operator reads as the
/// estimate and the one a spend limit is checked against before the run starts;
/// [`regeneration_estimate`] is the ceiling shown beside it.
pub fn regeneration_expected(scan_out_tokens: f64) -> RegenerationEstimate {
    let findings = (scan_out_tokens / REGEN_SCAN_TOKENS_PER_FINDING)
        .ceil()
        .max(0.0);
    let calls = (findings as usize).div_ceil(REGEN_BATCH_SIZE);
    RegenerationEstimate {
        findings,
        calls,
        input_tokens: findings * REGEN_INPUT_TOKENS_PER_FINDING
            + calls as f64 * REGEN_SYSTEM_PROMPT_TOKENS,
        output_tokens: findings * f64::from(REGEN_TOKENS_PER_FINDING),
    }
}

/// The cost of regenerating the full `detail` of the findings a scan of `scan_out_tokens` output
/// tokens implies. A true UPPER bound by the stage's own limits, which is what makes it safe to
/// gate a spend limit on: the stage makes `REGEN_ROUNDS` rounds ([`regen_round_batch_size`] sizes
/// each: the full batch, half of it, then one finding to a call) and then one end-of-run second
/// try of one finding to a call. Every round is assumed to run on EVERY finding (the real repeat
/// rounds cover only what the earlier ones left out) and every call is priced at the
/// `max_tokens` it is sent with ([`regen_call_max_tokens`]: the per-finding budget, never below
/// the 4,096 aggregate floor, so a one-finding call is priced at 4,096 and not at 450). Input is
/// each finding's 900 estimated tokens plus the system prompt once per call, over every round.
///
/// It is deliberately a ceiling and not an expectation: a real run pays for the first round and
/// for the stragglers of the later ones only.
pub fn regeneration_estimate(scan_out_tokens: f64) -> RegenerationEstimate {
    let findings = (scan_out_tokens / REGEN_SCAN_TOKENS_PER_FINDING)
        .ceil()
        .max(0.0);
    let n = findings as usize;
    let mut calls = 0usize;
    let mut input_tokens = 0.0;
    let mut output_tokens = 0.0;
    // The rounds, then the second try (one finding to a call).
    let batch_sizes = (0..REGEN_ROUNDS)
        .map(regen_round_batch_size)
        .chain(std::iter::once(1));
    for batch in batch_sizes {
        let full = n / batch;
        let rest = n % batch;
        let round_calls = full + usize::from(rest > 0);
        calls += round_calls;
        output_tokens += full as f64 * f64::from(regen_call_max_tokens(batch));
        if rest > 0 {
            output_tokens += f64::from(regen_call_max_tokens(rest));
        }
        input_tokens += findings * REGEN_INPUT_TOKENS_PER_FINDING
            + round_calls as f64 * REGEN_SYSTEM_PROMPT_TOKENS;
    }
    RegenerationEstimate {
        findings,
        calls,
        input_tokens,
        output_tokens,
    }
}

/// Estimate the token + dollar cost of a governed audit run over `code_chars` of code with
/// `selected` rules, returning `(total_tokens, dollars, passes)`. PURE so the readout is
/// unit-testable without rendering. Pricing is per-million-token model rates; the mode string
/// selects `sequential` / `parallel` / `batch` pass shaping + cache/batch discounts, and the
/// `incremental` / `deep` flags scale the incremental-scope and deep-tier passes respectively.
///
/// `backend` is the project's [`ProjectBackend`] (`docs/design/2026-09-22_per-project-backend.md`)
/// — it changes how the shared repo digest's prompt-cache cost is modeled (see the "cacheable
/// prefix pricing" section below), and is the single biggest lever in closing a real gap: a
/// faktura-shaped CLI run priced ~$0.88 by the old backend-blind formula actually billed ~$3.07
/// (~3.5×), almost entirely because the old formula assumed API-style write-once/read-cheap
/// caching regardless of backend.
///
/// `multi_option_selected` is the count of SELECTED rules that offer 2+ alternative options
/// (`docs/design/2026-09-22_audit-integrated-alternatives.md`) — it drives the size of the
/// one-off alternative-recommendation pass (see below). Approximate by design: the caller
/// typically doesn't have the live per-rule selection set at estimate time, so passing the
/// count of multi-option rules in the proposed corpus is a reasonable stand-in.
///
/// No longer uniformly "biased high": on the API/batch backend the estimate still runs a bit
/// hot (see `FUDGE`), but on the CLI backend — where every call is a fresh subprocess that
/// cannot reuse another call's prompt cache — the dominant cost driver is the digest's
/// cache-WRITE surcharge paid on every single pass, not a discount. Treat this as an
/// approximation, not a quote: model output volume varies by codebase and can't be predicted
/// exactly.
///
/// `terse_output` is the server's rank 4 measure (`terse_output`): the scan writes a one-sentence
/// detail and the full one is regenerated afterwards for the findings that survive. With it on,
/// the estimate adds the regeneration stage ([`regeneration_estimate`], real time at the audit
/// model, no batch discount) so a figure used to gate a spend limit is not low by that stage. The
/// scan's own output is NOT reduced for the shorter detail (an over-estimate, which is the safe
/// side), and rank 7's `applies_to` routing is not modelled at all (it only ever sends fewer
/// pairs, so the estimate stays an over-estimate).
#[allow(clippy::too_many_arguments)]
pub fn estimate_audit_cost(
    code_chars: usize,
    selected: usize,
    mode: &str,
    audit_in: f64,
    audit_out: f64,
    calib_in: f64,
    calib_out: f64,
    incremental: bool,
    deep: bool,
    backend: ProjectBackend,
    multi_option_selected: usize,
    terse_output: bool,
) -> (u64, f64, usize) {
    estimate_audit_cost_bounds(
        code_chars,
        selected,
        mode,
        audit_in,
        audit_out,
        calib_in,
        calib_out,
        incremental,
        deep,
        backend,
        multi_option_selected,
        terse_output,
    )
    .expected
}

/// [`estimate_audit_cost`]'s expected figure and, beside it, the ceiling.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AuditCostBounds {
    /// `(tokens, dollars, model calls)`: the usual run (see [`regeneration_expected`]). What the
    /// operator reads as the estimate and what a spend limit is checked against before the run.
    pub expected: (u64, f64, usize),
    /// The dollars if every regeneration round runs on every finding at the request cap
    /// ([`regeneration_estimate`]). Equal to the expected dollars when `terse_output` is off. A
    /// limit between the two gets a warning, never a refusal: the limit is enforced per call.
    pub ceiling_usd: f64,
}

/// [`estimate_audit_cost`] with both figures. Every argument means what it does there.
#[allow(clippy::too_many_arguments)]
pub fn estimate_audit_cost_bounds(
    code_chars: usize,
    selected: usize,
    mode: &str,
    audit_in: f64,
    audit_out: f64,
    calib_in: f64,
    calib_out: f64,
    incremental: bool,
    deep: bool,
    backend: ProjectBackend,
    multi_option_selected: usize,
    terse_output: bool,
) -> AuditCostBounds {
    let with = |regen_of: fn(f64) -> RegenerationEstimate| {
        estimate_with_regeneration(
            code_chars,
            selected,
            mode,
            audit_in,
            audit_out,
            calib_in,
            calib_out,
            incremental,
            deep,
            backend,
            multi_option_selected,
            terse_output,
            regen_of,
        )
    };
    let expected = with(regeneration_expected);
    let (_, ceiling_usd, _) = with(regeneration_estimate);
    AuditCostBounds {
        expected,
        ceiling_usd,
    }
}

/// The arithmetic of [`estimate_audit_cost`], with the regeneration stage priced by `regen_of`
/// (the expected figure or the ceiling) when `terse_output` is on.
#[allow(clippy::too_many_arguments)]
fn estimate_with_regeneration(
    code_chars: usize,
    selected: usize,
    mode: &str,
    audit_in: f64,
    audit_out: f64,
    calib_in: f64,
    calib_out: f64,
    incremental: bool,
    deep: bool,
    backend: ProjectBackend,
    multi_option_selected: usize,
    terse_output: bool,
    regen_of: fn(f64) -> RegenerationEstimate,
) -> (u64, f64, usize) {
    const CHUNK_DIGEST_CHARS: usize = 350_000;
    const RULE_BATCH_SIZE: usize = 15;
    const CHARS_PER_TOKEN: f64 = 4.0;
    // Per-pass overhead (rules block + system prompt) that varies per batch and is never
    // cached. The digest + repo map form the cached prefix, so only this remainder is
    // re-sent at full price for subsequent batches.
    const OVERHEAD_CHARS_PER_PASS: usize = 10_000;
    // Output is findings: a baseline per pass plus a term that scales with code scanned (so a
    // findings-dense or large scan isn't under-counted on the half that bites most). Widened
    // from the original 2_200 / 0.02: a real findings-heavy run showed the recommendation,
    // resolution, and calibration passes ALL emitting substantially more prose than a single
    // bare violation pass, and the narrower constants under-counted that volume.
    const OUT_TOKENS_PER_PASS: f64 = 2_600.0;
    const OUTPUT_PER_CODE_TOKEN: f64 = 0.022;
    // General conservatism only now — the resolution round used to be folded entirely into
    // this fudge factor; it's now priced explicitly below (see `resolution_calls`), so this
    // constant shrank accordingly rather than double-counting it.
    const FUDGE: f64 = 1.0;
    // Prompt-cache pricing multipliers (Anthropic list pricing as of 2024-07):
    //   write: 1.25× input
    //   read:  0.10× input
    const CACHE_WRITE_MULT: f64 = 1.25;
    const CACHE_READ_MULT: f64 = 0.10;
    // Deep tier (#55): three EXTRA whole-repo passes (SOC-2 gap, deep security, threat model).
    // Each reads the full code once and emits a long prose report. Priced at the audit model.
    const DEEP_PASSES: f64 = 3.0;
    // A deep pass emits far more prose than a per-rule finding pass (full report per lens).
    const DEEP_OUT_TOKENS_PER_PASS: f64 = 8_000.0;
    // Alternative-recommendation pass (`docs/design/2026-09-22_audit-integrated-alternatives.md`):
    // ONE dedicated real-time call (never batched — see `recommend_alternatives` in
    // `ai_audit.rs`) that hands the model the repo map plus every selected multi-option rule's
    // full option set, and gets back one recommended option per rule.
    const REC_BASE_CHARS: usize = 6_000;
    const REC_CHARS_PER_RULE: usize = 600;
    // Resolution round (`ai_audit.rs`'s "Resolution round"): a SINGLE bounded extra real-time
    // pass-group (never batched, regardless of scan mode) that re-audits the small handful of
    // files (typically 1-5) whose cross-file rule judgment an earlier pass deferred, against
    // the FULL selected rule set — i.e. the same rule-batch count as the main scan, but over a
    // much smaller file digest.
    const RESOLUTION_FILES_CHARS: usize = 25_000;

    // Batch mode (#61): the Anthropic Message Batches API charges a flat 50% discount on
    // ALL input and output tokens for the SCAN passes (which are submitted as a batch).
    // The calibration, recommendation, and resolution passes always run real-time (never
    // batched), so their pricing is NOT discounted.
    let batch_discount = if mode == "batch" { 0.5 } else { 1.0 };
    let (eff_audit_in, eff_audit_out) = (audit_in * batch_discount, audit_out * batch_discount);
    // Calibration is real-time even in batch mode: one call over the aggregated findings.
    let (eff_calib_in, eff_calib_out) = (calib_in, calib_out);

    let chunks = code_chars.div_ceil(CHUNK_DIGEST_CHARS).max(1);
    let batches = if mode == "sequential" {
        1
    } else {
        selected.div_ceil(RULE_BATCH_SIZE).max(1)
    };
    let passes = chunks * batches;
    let code_tokens = code_chars as f64 / CHARS_PER_TOKEN;

    // ── Cacheable-prefix pricing, BACKEND-AWARE ──────────────────────────────────────────
    //
    // API/batch: the Messages API prompt cache persists ACROSS calls within the same
    // scan run, so of `calls` calls sharing an identical prefix, the first pays the 1.25×
    // cache-WRITE surcharge and the remaining `calls - 1` read it back cheaply at 0.1×. A
    // lone call has no reuse to amortize, so it is priced at plain 1.0× with no surcharge.
    //
    // CLI: every `claude` invocation is spawned as its own fresh subprocess
    // (`tokio::process::Command::new("claude")` per call) with no shared conversation state
    // — there is NO cross-call cache reuse. EVERY one of the `calls` calls independently
    // re-creates and pays the 1.25× cache-WRITE surcharge; none of them get the 0.1× read
    // discount. This was the dominant source of the pre-existing estimate running ~3.5× low
    // on CLI-backed projects (a real run showed 138k tokens written vs. only 19k read).
    let cacheable_pass_tokens = |chars_per_call: f64, calls: usize| -> f64 {
        if calls == 0 {
            return 0.0;
        }
        let tokens = chars_per_call / CHARS_PER_TOKEN;
        match backend {
            ProjectBackend::Cli => tokens * CACHE_WRITE_MULT * calls as f64,
            ProjectBackend::Api => {
                if calls <= 1 {
                    tokens
                } else {
                    tokens * CACHE_WRITE_MULT + tokens * CACHE_READ_MULT * (calls - 1) as f64
                }
            }
        }
    };

    // ── Scan passes, priced at the AUDIT model (with batch discount applied) ──
    //
    // Overhead tokens (rules block, system prompt) are always sent at full price since they
    // vary per batch and are never part of the cached prefix.
    let chars_per_chunk = code_chars as f64 / chunks as f64;
    let scan_in_digest = cacheable_pass_tokens(chars_per_chunk, batches) * chunks as f64;
    let overhead_cost = OVERHEAD_CHARS_PER_PASS as f64 / CHARS_PER_TOKEN * passes as f64;
    let scan_in = scan_in_digest + overhead_cost;
    // The findings the scan reports: a baseline per pass plus a term that scales with the code.
    // Calibration and the detail regeneration are sized from this volume.
    let findings_out =
        OUT_TOKENS_PER_PASS * passes as f64 + OUTPUT_PER_CODE_TOKEN * code_tokens * batches as f64;
    // What the scan stage itself writes: the measured per-rule budget, plus the code-density term
    // (which carries the repository's size, so the rule term is NOT also multiplied by the chunk
    // count: a rule reports what the code holds once, not once per chunk, and the measurement was
    // taken on a one-chunk repository). This is what the server's `max_tokens` scales with, so a
    // scan the estimate passes is a scan whose replies fit their cap.
    let scan_out = f64::from(SCAN_OUTPUT_TOKENS_PER_RULE) * selected as f64
        + OUTPUT_PER_CODE_TOKEN * code_tokens * batches as f64;

    // ── Calibration: stage 1 is one call per finding (site), priced at the CALIBRATION model,
    // each with the cached system prefix and the site's own text; see [`calibration_estimate`].
    // Real time even in batch mode. ──
    let sites = if selected > 0 {
        (findings_out / REGEN_SCAN_TOKENS_PER_FINDING)
            .ceil()
            .max(0.0)
    } else {
        0.0
    };
    let calibration = calibration_estimate(sites, backend);
    let cal_in = calibration.input_tokens;
    let cal_out = calibration.output_tokens;

    // ── Deep tier: three EXTRA whole-repo prose passes at the AUDIT model. Each reads the
    // full code (no per-rule batching, no caching discount — distinct prompts per lens) and
    // emits a long prose report. This is the dominant cost when enabled, which is why deep is
    // surfaced as the priciest option in the readout. Batch discount does NOT apply (these run
    // real-time as part of the deep lens flow, not in the scan batch).
    let (deep_in, deep_out) = if deep {
        let full_code_tokens = code_chars as f64 / CHARS_PER_TOKEN;
        let din = full_code_tokens * DEEP_PASSES;
        let dout = DEEP_OUT_TOKENS_PER_PASS * DEEP_PASSES;
        (din, dout)
    } else {
        (0.0, 0.0)
    };

    // ── Alternative-recommendation pass: one real-time call (no batch discount), priced at
    // the audit model. Zero when no selected rule offers alternatives.
    let rec_calls = if multi_option_selected > 0 { 1 } else { 0 };
    let rec_chars = (REC_BASE_CHARS + REC_CHARS_PER_RULE * multi_option_selected) as f64;
    let rec_in = cacheable_pass_tokens(rec_chars, rec_calls);
    let rec_out = f64::from(ALTERNATIVES_OUTPUT_TOKENS_PER_RULE) * multi_option_selected as f64;

    // ── Resolution round: one bounded real-time pass-group (no batch discount) over a small
    // deferred-file subset, against the full selected rule set (same rule-batch count as the
    // main scan). Zero when nothing is selected (nothing to defer/resolve).
    let resolution_calls = if selected > 0 { batches } else { 0 };
    let resolution_in = cacheable_pass_tokens(RESOLUTION_FILES_CHARS as f64, resolution_calls);
    let resolution_out = OUT_TOKENS_PER_PASS * resolution_calls as f64;

    // ── Detail regeneration (rank 4, `terse_output`): real time at the audit model, no batch
    // discount, sized from the scan's output (the findings it implies). Zero with the switch off.
    let regen = if terse_output {
        regen_of(findings_out)
    } else {
        RegenerationEstimate {
            findings: 0.0,
            calls: 0,
            input_tokens: 0.0,
            output_tokens: 0.0,
        }
    };

    // Incremental scope (only changed files actually billed) would lower the scan portion, but
    // the client has no changed-file token breakdown today (see fn doc + followup), so we keep
    // the full-scan price and let the readout flag incremental as an over-estimate. Bind the
    // flag so its role is explicit even though the number is unchanged here.
    let _ = incremental;

    let dollars = ((scan_in * eff_audit_in + scan_out * eff_audit_out)
        + (cal_in * eff_calib_in + cal_out * eff_calib_out)
        + (deep_in * audit_in + deep_out * audit_out)
        + (rec_in * audit_in + rec_out * audit_out)
        + (resolution_in * audit_in + resolution_out * audit_out)
        + (regen.input_tokens * audit_in + regen.output_tokens * audit_out))
        / 1_000_000.0
        * FUDGE;
    let total_tokens = ((scan_in
        + scan_out
        + cal_in
        + cal_out
        + deep_in
        + deep_out
        + rec_in
        + rec_out
        + resolution_in
        + resolution_out
        + regen.input_tokens
        + regen.output_tokens)
        * FUDGE) as u64;
    // The scan-side model calls; stage 1's one call per site is priced above and counted by the
    // run estimate ([`estimate_run_cost_bounds`]), which is the figure the readout shows.
    let total_passes = passes + rec_calls + resolution_calls + regen.calls;
    (total_tokens, dollars, total_passes)
}

/// What one repo contributes to a multi-repo estimate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoEstimateInput {
    pub repo: String,
    /// Characters of code the scan will read from this repo.
    pub code_chars: usize,
    /// Rules selected for this repo.
    pub selected: usize,
    /// Of those, how many offer 2+ alternatives.
    pub multi_option_selected: usize,
}

/// One repo's line of a multi-repo estimate: [`estimate_audit_cost`]'s result for that repo.
#[derive(Clone, Debug, PartialEq)]
pub struct RepoEstimate {
    pub repo: String,
    pub tokens: u64,
    pub dollars: f64,
    pub passes: usize,
    /// The ceiling beside `dollars` (see [`AuditCostBounds::ceiling_usd`]).
    pub ceiling_usd: f64,
}

/// A multi-repo estimate: one row per repo and their sum.
#[derive(Clone, Debug, PartialEq)]
pub struct AuditEstimate {
    pub rows: Vec<RepoEstimate>,
    pub tokens: u64,
    pub dollars: f64,
    pub passes: usize,
    /// The ceiling beside `dollars`, summed over the rows.
    pub ceiling_usd: f64,
}

/// [`estimate_audit_cost`] for a project of several repos: one estimate PER REPO, summed.
///
/// The scan digests, chunks and calibrates each repo on its own (`ai_audit`), so pricing the
/// project as one stream of code under-counts: eleven repos of 360,000 characters each are two
/// chunks apiece (22 passes), not one stream of 3,960,000 characters (12 chunks). Every other
/// argument means what it does for [`estimate_audit_cost`].
#[allow(clippy::too_many_arguments)]
pub fn estimate_audit_cost_by_repo(
    repos: &[RepoEstimateInput],
    mode: &str,
    audit_in: f64,
    audit_out: f64,
    calib_in: f64,
    calib_out: f64,
    incremental: bool,
    deep: bool,
    backend: ProjectBackend,
    terse_output: bool,
) -> AuditEstimate {
    let rows: Vec<RepoEstimate> = repos
        .iter()
        .map(|r| {
            let bounds = estimate_audit_cost_bounds(
                r.code_chars,
                r.selected,
                mode,
                audit_in,
                audit_out,
                calib_in,
                calib_out,
                incremental,
                deep,
                backend,
                r.multi_option_selected,
                terse_output,
            );
            let (tokens, dollars, passes) = bounds.expected;
            RepoEstimate {
                repo: r.repo.clone(),
                tokens,
                dollars,
                passes,
                ceiling_usd: bounds.ceiling_usd,
            }
        })
        .collect();
    AuditEstimate {
        tokens: rows.iter().map(|r| r.tokens).sum(),
        dollars: rows.iter().map(|r| r.dollars).sum(),
        passes: rows.iter().map(|r| r.passes).sum(),
        ceiling_usd: rows.iter().map(|r| r.ceiling_usd).sum(),
        rows,
    }
}

// ═══════════════════════════════════════════════════════════════════════════════════════
// THE RUN ESTIMATE: what the run actually does (retry fixes F2, P9)
// ═══════════════════════════════════════════════════════════════════════════════════════
//
// [`estimate_audit_cost`] priced the scan, one calibration call, one alternatives call, the
// resolution round and the detail regeneration, all as TEXT, on one model. Against the two
// recorded runs of `supabase-portal-fixture` (every efficiency switch on, real time, API backend:
// Haiku 5.5 spent $0.414 and Sonnet 5.5 $1.543) it said $0.13 and $2.60: 68 percent low for Haiku
// and 69 percent high for Sonnet. What broke, from the runs' stage telemetry:
//
// * the fix stage and the clone judge were not in it (27 percent of the Haiku run's dollars);
// * rule routing split the repo into groups, each with its own rule batches;
// * the alternatives stage re-sends the repo's digest with every batch, uncached;
// * a pass's prompt is far more than the digest: the repo map and the rules block ride with it
//   (about 16,000 input tokens a pass against the 2,500 overhead the estimate assumed);
// * output was priced as the text the constants describe. Sonnet 5.5 writes about a third of
//   them; Haiku 5.5 at its forced `high` effort wrote about twice them (thinking, and the cut-off
//   replies the thinking caused). The model decides, so the model's scale is a number measured
//   from the stage telemetry, per model.
//
// The functions below price all of it. They are the estimate the pre-flight prints and the
// cockpit shows; the older functions above are kept for callers that have no model ids.

/// The repo map and signatures that ride in every pass's cached prefix, as a share of the code
/// digest. Measured: a pass of the fixture sent about 11,000 cached input tokens for a 6,636-token
/// digest.
const REPO_MAP_PER_CODE: f64 = 0.66;

/// Input tokens of one scan pass that are not part of the cached prefix: the system prompt, the
/// rules block and the task. Measured: a pass sent about 16,000 input tokens, 11,000 of them
/// cached.
const PASS_OVERHEAD_TOKENS: f64 = 5_000.0;

/// Input tokens the alternatives stage adds per rule on top of the digest it re-sends with every
/// batch (the rule's option set and rationale), and per call for its instructions.
const ALTERNATIVES_INPUT_TOKENS_PER_RULE: f64 = 800.0;
const ALTERNATIVES_INPUT_TOKENS_PER_CALL: f64 = 3_000.0;

/// Findings per alternatives call, the server's `ALTERNATIVES_BATCH_SIZE`.
const ALTERNATIVES_BATCH_RULES: usize = 25;

/// The fix stage, per finding: input tokens (the finding's evidence window on the solo path plus
/// the batched rounds that came first) and output tokens (the sentence, with its thinking at
/// `low`). Measured on both runs: 3.2k and 4.2k input, 0.7k and 1.0k output per finding.
const FIX_INPUT_TOKENS_PER_FINDING: f64 = 3_000.0;
const FIX_OUTPUT_TOKENS_PER_FINDING: f64 = 800.0;
// The same on the CLI backend: see `RUN_FIT` (`fix_cli_input_tokens_per_site`, which writes what
// it sends to the CLI's cache at `CLI_CACHE_WRITE_MULT`, and `fix_cli_output_tokens_per_site`).

/// The clone judge: two calls on a fast model (measured: $0.009 on Haiku 4.5).
const CLONE_JUDGE_CALLS: f64 = 2.0;
const CLONE_JUDGE_INPUT_TOKENS: f64 = 2_000.0;
const CLONE_JUDGE_OUTPUT_TOKENS: f64 = 500.0;

/// The rule fit judge (#616) asks about at most this many invented ids in one call
/// (`camerata_server::rule_fit::judge::IDS_PER_CALL`). Every assumed problem is priced as one
/// invented id, an upper bound: a call is only made for an id the finder named itself, and one id
/// may cover several findings.
pub const RULE_FIT_IDS_PER_CALL: usize = 10;
/// Input tokens one rule fit judge call sends: ten ids keep a call near eleven thousand input
/// tokens (the judge's module docs). The estimate prices every assumed problem as one id, so it
/// never counts fewer calls than the finder can make.
pub const RULE_FIT_INPUT_TOKENS_PER_CALL: f64 = 11_000.0;
/// Output tokens one rule fit judge call writes: its reply stays under a thousand tokens at ten
/// ids (the judge's module docs). Priced per call, never less for a partly filled call.
pub const RULE_FIT_OUTPUT_TOKENS_PER_CALL: f64 = 1_000.0;
/// Input tokens one call sends that checks the rules the judge proposed against their full text.
/// Read off the prompt's own limits, for ten ids of one finding each: the finding's headline,
/// explanation and code at their longest (2,600 characters, 650 tokens), the rule's text (2,280
/// characters, 570 tokens, on average over the library's 466 inspectable rules, with when the rule
/// applies) and the instructions (about 700 tokens a call). One check follows each judge call and is priced full, an upper bound: an id the judge
/// proposes no rule for is not in it, and a call that proposes none has no check at all.
pub const RULE_FIT_CHECK_INPUT_TOKENS_PER_CALL: f64 = 14_000.0;
/// Output tokens one such check writes: ten ids, each with a verdict, the words of the rule that
/// decide and one sentence (the check's output budget is 140 tokens an id).
pub const RULE_FIT_CHECK_OUTPUT_TOKENS_PER_CALL: f64 = 1_400.0;
/// The share of rule fit calls that are followed by a second call about the items the reply left
/// open. A fixed allowance, not a fit: a reply with an unusable item was seen five times in about
/// 290 test inspections, near 2 in 100, and items with two different answers are asked again too,
/// so it is rounded up to 5 in 100. The second call holds only the open items and is priced as a
/// whole one.
pub const RULE_FIT_SECOND_CALL_SHARE: f64 = 0.05;
/// The possible-duplicate check asks about at most this many candidate pairs in one call
/// (`camerata_server::possible_duplicate::check::MAX_PAIRS_PER_CALL`). Every assumed problem is
/// priced by [`DUPLICATE_CHECK_FIT`].
pub const DUPLICATE_CHECK_PAIRS_PER_CALL: usize = 20;
/// The longest headline one row shows in a duplicate check call, in characters
/// (`camerata_server::possible_duplicate::check::MAX_HEADLINE_CHARS`).
pub const DUPLICATE_CHECK_HEADLINE_CHARS: usize = 200;
/// The longest what-and-why text one row shows in a duplicate check call, in characters
/// (`camerata_server::possible_duplicate::check::MAX_DETAIL_CHARS`).
pub const DUPLICATE_CHECK_DETAIL_CHARS: usize = 700;
/// The longest code quote one row shows in a duplicate check call, in characters
/// (`camerata_server::possible_duplicate::check::MAX_SNIPPET_CHARS`).
pub const DUPLICATE_CHECK_SNIPPET_CHARS: usize = 400;
/// What the duplicate check does for an assumed problem, FITTED on 2026-12-25 to 21 complete
/// recorded runs. The estimate used to price one full call (20 pairs at every clip limit, 13,000
/// input and 2,000 output tokens) for every problem, many times what any of these runs paid.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuplicateCheckFit {
    /// Calls per problem. A call goes out for each file that holds a candidate pair.
    pub calls_per_problem: f64,
    /// Input tokens a call sends, the prompt of the CLI included.
    pub input_tokens_per_call: f64,
    /// Output tokens a call writes.
    pub output_tokens_per_call: f64,
}

/// All runs together: 2.2 calls for each batch of up to 25 problems the fix stage wrote (so 0.09 a
/// problem when every batch was full, and rounded up), 4,004 input and 246 output tokens a call.
pub const DUPLICATE_CHECK_FIT: DuplicateCheckFit = DuplicateCheckFit {
    calls_per_problem: 0.1,
    input_tokens_per_call: 4_100.0,
    output_tokens_per_call: 250.0,
};

/// The highest of each figure in any one run: 3.25 calls a batch, 6,517 and 436 tokens a call. The
/// ceiling beside the estimate is quoted on it.
pub const DUPLICATE_CHECK_FIT_HIGH: DuplicateCheckFit = DuplicateCheckFit {
    calls_per_problem: 0.15,
    input_tokens_per_call: 6_600.0,
    output_tokens_per_call: 440.0,
};

impl DuplicateCheckFit {
    /// The calls priced for `problems`: at least one, because one pair is enough for a call.
    pub fn calls(&self, problems: usize) -> usize {
        if problems == 0 {
            return 0;
        }
        ((problems as f64 * self.calls_per_problem).ceil() as usize).max(1)
    }
}

/// How much output a model writes against the text the estimate's constants describe, THINKING
/// INCLUDED, measured from the stage telemetry of the two recorded runs of the fixture (actual
/// output tokens over the older estimate's output tokens, the repeats and cut-off replies those
/// runs paid for included):
///
/// * `claude-sonnet-5-5`: 0.35. It writes about a third of what the constants describe and
///   thinks little (scan 703 tokens a call, calibration 80, detail 41).
/// * `claude-haiku-5-5`: 2.2. The same text plus 5,000 tokens of thinking a scan call at the
///   `high` effort it was forced to, and the cut-off replies that thinking caused. Measured
///   before the per-stage efforts of retry fixes F2 (P5), which lower detail, calibration and
///   alternatives to `medium`; re-measure after the next real run.
///
/// A model nobody has measured gets 1.0, the constants as written.
pub fn output_scale(model_id: &str) -> f64 {
    match model_id {
        "claude-sonnet-5-5" => 0.35,
        "claude-opus-5-5" => 1.25,
        "claude-haiku-5-5" => 2.2,
        _ => 1.0,
    }
}

/// A model a stage calls, with its list prices in US dollars per million tokens.
#[derive(Clone, Copy, Debug)]
pub struct PricedModel<'a> {
    pub id: &'a str,
    pub price_in: f64,
    pub price_out: f64,
}

/// Every model the run calls. `group_review` is `None` when the caller does not price stage 2;
/// `rule_fit` and `duplicate_check` are `None` when the caller does not price those stages; `fix`
/// is `None` when the fix stage does not run; `clone_judge` is `None` when no clone rule is
/// selected.
#[derive(Clone, Copy, Debug)]
pub struct RunModels<'a> {
    pub scan: PricedModel<'a>,
    pub calibration: PricedModel<'a>,
    /// The group reviewer (stage 2). `None` leaves it out of the figure, for a caller that does
    /// not know the model.
    pub group_review: Option<PricedModel<'a>>,
    /// The rule fit judge (#616). `None` leaves it out of the figure.
    pub rule_fit: Option<PricedModel<'a>>,
    /// The possible-duplicate check. `None` leaves it out of the figure.
    pub duplicate_check: Option<PricedModel<'a>>,
    pub fix: Option<PricedModel<'a>>,
    pub clone_judge: Option<PricedModel<'a>>,
}

/// What one repo contributes to a run estimate: [`RepoEstimateInput`] plus the number of routing
/// groups the scan splits it into (`scan_routing::plan_routes`; 1 when nothing is routed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunRepoInput {
    pub repo: String,
    pub code_chars: usize,
    /// Files the scan will read from the repo (0 when the caller does not know: the stage 1 site
    /// count is then sized from the code, as it was before files were an input).
    pub files: usize,
    pub selected: usize,
    pub multi_option_selected: usize,
    pub routing_groups: usize,
}

/// The flags of the run that shape its cost, as for [`estimate_audit_cost`].
#[derive(Clone, Copy, Debug)]
pub struct RunFlags {
    pub deep: bool,
    pub backend: ProjectBackend,
    pub terse_output: bool,
    /// The effort each stage runs at (#866): a stage above its default is priced with the more
    /// thinking each of its calls may do ([`stage_effort`]).
    pub efforts: RunEfforts,
}

/// How many findings (sites) the run estimate assumes the scan reports, and so how many stage 1
/// calls it prices.
/// The sites the ceiling beside the estimate is quoted on: the files times the highest rate seen.
pub fn estimated_ceiling_sites(repo: &RunRepoInput, mode: &str, _backend: ProjectBackend) -> usize {
    run_findings(&ceiling_fit(), repo, mode).1 as usize
}

/// [`RUN_FIT`] with the sites quoted on the highest rate seen, for the ceiling.
fn ceiling_fit() -> RunFit {
    RunFit {
        sites_per_file: RUN_FIT.sites_per_file_high,
        duplicate_check: DUPLICATE_CHECK_FIT_HIGH,
        ..RUN_FIT
    }
}

/// The sites do not depend on the backend (they are what the scan reports, not how the calls are
/// sent); the argument stays so a caller names the run it is quoting.
pub fn estimated_sites(repo: &RunRepoInput, mode: &str, _backend: ProjectBackend) -> usize {
    run_findings(&RUN_FIT, repo, mode).1 as usize
}

/// The scan's output volume in tokens (before the model's scale) and the findings it implies, for
/// the run estimate: the arithmetic the scan and calibration terms are sized from.
fn run_findings(fit: &RunFit, repo: &RunRepoInput, mode: &str) -> (f64, f64) {
    const CHUNK_DIGEST_CHARS: usize = 350_000;
    const RULE_BATCH_SIZE: usize = 15;
    const CHARS_PER_TOKEN: f64 = 4.0;
    const OUT_TOKENS_PER_PASS: f64 = 2_600.0;
    const OUTPUT_PER_CODE_TOKEN: f64 = 0.022;
    // The files the scan reads, when the caller knows them: the sites stage 1 calibrates follow
    // them (2.2 to 3.1 a file in four runs), where the code size and the rule batches the older
    // sizing used gave the same figure to a 36-file repository that calibrated 80 sites and a
    // 39-file one that calibrated 119. The same on both backends: the site count is what the scan
    // reports, not how its calls are sent (only the per-site token costs differ by backend).
    if repo.files > 0 && repo.selected > 0 {
        let sites = (fit.sites_per_file * repo.files as f64).ceil();
        return (sites * REGEN_SCAN_TOKENS_PER_FINDING, sites);
    }
    let chunks = repo.code_chars.div_ceil(CHUNK_DIGEST_CHARS).max(1);
    let groups = repo.routing_groups.max(1);
    let batches_per_group = if mode == "sequential" {
        1
    } else {
        repo.selected.div_ceil(groups * RULE_BATCH_SIZE).max(1)
    };
    let calls_per_chunk = groups * batches_per_group;
    let passes = chunks * calls_per_chunk;
    let code_tokens = repo.code_chars as f64 / CHARS_PER_TOKEN;
    let findings_out = OUT_TOKENS_PER_PASS * passes as f64
        + OUTPUT_PER_CODE_TOKEN * code_tokens * calls_per_chunk as f64;
    let findings = (findings_out / REGEN_SCAN_TOKENS_PER_FINDING)
        .ceil()
        .max(0.0);
    (findings_out, findings)
}

/// [`estimate_audit_cost_bounds`] for the run as it is executed: see the section comment above.
/// `mode` is the scan mode string (`sequential`, `parallel`, `batch`).
pub fn estimate_run_cost_bounds(
    repo: &RunRepoInput,
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
) -> AuditCostBounds {
    let expected = estimate_run_with_regeneration(
        &RUN_FIT,
        repo,
        mode,
        models,
        flags,
        regeneration_expected,
        true,
    );
    let (_, ceiling_usd, _) = estimate_run_with_regeneration(
        &ceiling_fit(),
        repo,
        mode,
        models,
        flags,
        regeneration_estimate,
        false,
    );
    AuditCostBounds {
        expected,
        ceiling_usd,
    }
}

/// [`estimate_audit_cost_by_repo`] for the run as it is executed: one estimate per repo, summed.
pub fn estimate_run_cost_by_repo(
    repos: &[RunRepoInput],
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
) -> AuditEstimate {
    let rows: Vec<RepoEstimate> = repos
        .iter()
        .map(|r| {
            let bounds = estimate_run_cost_bounds(r, mode, models, flags);
            let (tokens, dollars, passes) = bounds.expected;
            RepoEstimate {
                repo: r.repo.clone(),
                tokens,
                dollars,
                passes,
                ceiling_usd: bounds.ceiling_usd,
            }
        })
        .collect();
    AuditEstimate {
        tokens: rows.iter().map(|r| r.tokens).sum(),
        dollars: rows.iter().map(|r| r.dollars).sum(),
        passes: rows.iter().map(|r| r.passes).sum(),
        ceiling_usd: rows.iter().map(|r| r.ceiling_usd).sum(),
        rows,
    }
}

/// The cockpit's pre-audit estimate: [`estimate_run_cost_by_repo`] over the repos the cockpit
/// knows, at the models it shows: the scan and calibration models, and the group reviewer, the
/// rule fit judge, the duplicate check and the fix stage when the cockpit's model list prices
/// them. The cockpit has no file list, so it cannot run the rule router: each repo counts as ONE
/// routing group (the command line's pre-flight, which has the files, counts the real groups), and
/// the clone judge (two small calls) is not priced. Both make the cockpit's figure a little under
/// the command line's for the same run; the arithmetic is the same. The figure is at API prices
/// whatever the project's backend (GitHub #336): priced in [`priced_mode`] with the API backend's
/// arithmetic, so a CLI backend project is shown what the same run costs on the API, never the
/// CLI's own call overhead and cache writes.
pub fn cockpit_run_estimate(
    repos: &[RunRepoInput],
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
) -> AuditEstimate {
    // GitHub #336: a shown estimate is at API prices, with the batch discount and the prompt
    // cache the engine really applies, never at the CLI backend's own prices.
    let mode = priced_mode(mode, flags.backend);
    let flags = RunFlags {
        backend: ProjectBackend::Api,
        ..flags
    };
    estimate_run_cost_by_repo(repos, mode, models, flags)
}

/// One repository's share of the stages after the Agent finder's pieces, in US dollars. `None`
/// for a stage whose model is not priced: the screen names it as not priced, never as free.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AgentLaterStageDollars {
    pub group_review: Option<f64>,
    pub rule_fit: Option<f64>,
    pub duplicate_check: Option<f64>,
    pub fix: Option<f64>,
    pub clone_judge: Option<f64>,
}

/// One repository's share of the stages after the Agent finder's pieces (#891): the group review,
/// the rule fit judge, the duplicate check and the fix stage, priced by the same arithmetic as the
/// Engine finder's figure over the sites the run estimate expects for the files read, at each
/// stage's effort, as the command line's pre-flight prices them. At API prices, as
/// [`cockpit_run_estimate`] is. The Agent finder writes each finding whole, so there is no detail
/// step.
pub fn agent_later_stages(
    repo: &RunRepoInput,
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
) -> AgentLaterStageDollars {
    let mode = priced_mode(mode, flags.backend);
    let flags = RunFlags {
        backend: ProjectBackend::Api,
        terse_output: false,
        deep: false,
        ..flags
    };
    let d = estimate_run_stage_dollars(repo, mode, models, flags);
    AgentLaterStageDollars {
        group_review: models.group_review.map(|_| d.group_review),
        rule_fit: models.rule_fit.map(|_| d.rule_fit),
        duplicate_check: models.duplicate_check.map(|_| d.duplicate_check),
        fix: models.fix.map(|_| d.fix),
        clone_judge: models.clone_judge.map(|_| d.clone_judge),
    }
}

/// The arithmetic of [`estimate_run_cost_bounds`], with the regeneration stage priced by
/// `regen_of` (the expected figure or the ceiling).
fn estimate_run_with_regeneration(
    fit: &RunFit,
    repo: &RunRepoInput,
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
    regen_of: fn(f64) -> RegenerationEstimate,
    scale_regen_output: bool,
) -> (u64, f64, usize) {
    let (tokens, stages, passes) = estimate_run_stages_with_regeneration(
        fit,
        repo,
        mode,
        models,
        flags,
        regen_of,
        scale_regen_output,
    );
    (tokens, stages.total(), passes)
}

/// The dollars a run estimate puts on each stage, named as the run's telemetry table names them
/// (the scan row includes the resolution round).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunStageDollars {
    pub scan: f64,
    pub alternatives: f64,
    pub detail: f64,
    pub calibration: f64,
    pub group_review: f64,
    /// The rule fit judge (#616), priced from the assumed problems.
    pub rule_fit: f64,
    /// The possible-duplicate check, priced from the assumed problems.
    pub duplicate_check: f64,
    pub fix: f64,
    pub deep: f64,
    pub clone_judge: f64,
}

impl RunStageDollars {
    /// The estimate's expected dollars: every stage together.
    pub fn total(&self) -> f64 {
        self.scan
            + self.alternatives
            + self.detail
            + self.calibration
            + self.group_review
            + self.rule_fit
            + self.duplicate_check
            + self.fix
            + self.deep
            + self.clone_judge
    }
}

/// [`estimate_run_cost_bounds`]'s expected figure, split by stage.
pub fn estimate_run_stage_dollars(
    repo: &RunRepoInput,
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
) -> RunStageDollars {
    estimate_run_stage_dollars_with(&RUN_FIT, repo, mode, models, flags)
}

/// [`estimate_run_stage_dollars`] with the fitted constants given.
pub fn estimate_run_stage_dollars_with(
    fit: &RunFit,
    repo: &RunRepoInput,
    mode: &str,
    models: &RunModels<'_>,
    flags: RunFlags,
) -> RunStageDollars {
    estimate_run_stages_with_regeneration(
        fit,
        repo,
        mode,
        models,
        flags,
        regeneration_expected,
        true,
    )
    .1
}

#[allow(clippy::too_many_arguments)]
fn estimate_run_stages_with_regeneration<'a>(
    fit: &RunFit,
    repo: &RunRepoInput,
    mode: &str,
    models: &RunModels<'a>,
    flags: RunFlags,
    regen_of: fn(f64) -> RegenerationEstimate,
    scale_regen_output: bool,
) -> (u64, RunStageDollars, usize) {
    const CHUNK_DIGEST_CHARS: usize = 350_000;
    const RULE_BATCH_SIZE: usize = 15;
    const CHARS_PER_TOKEN: f64 = 4.0;
    const OUT_TOKENS_PER_PASS: f64 = 2_600.0;
    const OUTPUT_PER_CODE_TOKEN: f64 = 0.022;
    const CACHE_WRITE_MULT: f64 = 1.25;
    const CACHE_READ_MULT: f64 = 0.10;
    const DEEP_PASSES: f64 = 3.0;
    const DEEP_OUT_TOKENS_PER_PASS: f64 = 8_000.0;
    const FIX_BATCH_FINDINGS: usize = 25;
    // What the CLI's own prompt adds to every call, in full-price equivalents (zero on the API).
    let cli_call = match flags.backend {
        ProjectBackend::Cli => CLI_CALL_OVERHEAD_TOKENS * CLI_CACHE_WRITE_MULT,
        ProjectBackend::Api => 0.0,
    };

    let selected = repo.selected;
    let (scan_in_price, scan_out_price) = (models.scan.price_in, models.scan.price_out);
    let (cal_in_price, cal_out_price) = (models.calibration.price_in, models.calibration.price_out);
    let scan_scale = output_scale(models.scan.id);
    let cal_scale = output_scale(models.calibration.id);
    // The thinking each call of a stage adds when its effort is above the default its figures
    // were measured at (#866). Not scaled by the model: it is the allowance of the request's cap.
    let extra = |stage| flags.efforts.extra_tokens_per_call(stage);
    use camerata_api_types::limits::InspectionStage as Effort;
    let batch_discount = if mode == "batch" { 0.5 } else { 1.0 };

    // ── Passes: per chunk, per routing group, per rule batch of that group. ──
    let chunks = repo.code_chars.div_ceil(CHUNK_DIGEST_CHARS).max(1);
    let groups = repo.routing_groups.max(1);
    let batches_per_group = if mode == "sequential" {
        1
    } else {
        selected.div_ceil(groups * RULE_BATCH_SIZE).max(1)
    };
    let calls_per_chunk = groups * batches_per_group;
    let passes = chunks * calls_per_chunk;
    let code_tokens = repo.code_chars as f64 / CHARS_PER_TOKEN;
    let chunk_code_tokens = code_tokens / chunks as f64;
    // The cached prefix of a pass: the chunk's digest and the repo map.
    let prefix_tokens = chunk_code_tokens * (1.0 + REPO_MAP_PER_CODE);

    // The prefix as billed over `calls` calls that share it, in input-token equivalents.
    let prefix_billed = |calls: usize| -> f64 {
        if calls == 0 {
            return 0.0;
        }
        match flags.backend {
            ProjectBackend::Cli => prefix_tokens * CLI_CACHE_WRITE_MULT * calls as f64,
            ProjectBackend::Api => {
                prefix_tokens * CACHE_WRITE_MULT
                    + prefix_tokens * CACHE_READ_MULT * (calls - 1) as f64
            }
        }
    };

    // ── Scan passes (batch discount applies) and the resolution round (it never does). ──
    // The pass's own prompt (system prompt, rules block, task) is written to the cache with the
    // prefix on the CLI backend, at the CLI's write price.
    let pass_overhead = match flags.backend {
        ProjectBackend::Cli => PASS_OVERHEAD_TOKENS * CLI_CACHE_WRITE_MULT,
        ProjectBackend::Api => PASS_OVERHEAD_TOKENS,
    };
    let scan_in = (prefix_billed(calls_per_chunk)
        + calls_per_chunk as f64 * (pass_overhead + cli_call))
        * chunks as f64;
    let resolution_calls = if selected > 0 { passes } else { 0 };
    let resolution_in =
        resolution_calls as f64 * (prefix_tokens * CACHE_READ_MULT + pass_overhead + cli_call);
    let scan_out = (f64::from(SCAN_OUTPUT_TOKENS_PER_RULE) * selected as f64
        + OUTPUT_PER_CODE_TOKEN * code_tokens * calls_per_chunk as f64)
        * scan_scale
        + passes as f64 * extra(Effort::ScanPass);
    let resolution_out = OUT_TOKENS_PER_PASS * resolution_calls as f64 * scan_scale
        + resolution_calls as f64 * extra(Effort::ScanPass);

    // The findings the scan reports, from its output volume (text, before the model's scale).
    let (findings_out, findings) = run_findings(fit, repo, mode);

    // ── Calibration: stage 1 is one call per finding (site), each with the cached system prefix
    // and the site's own text; see [`calibration_estimate`]. ──
    // Nothing is scanned without rules, so nothing is calibrated.
    let sites = if selected > 0 { findings } else { 0.0 };
    let calibration = calibration_estimate(sites, flags.backend);
    let cal_in = calibration.input_tokens;
    let cal_out = calibration.output_tokens * cal_scale
        + calibration.calls as f64 * extra(Effort::Calibration);

    // ── Group review: stage 2 reads each rule once, in real time, on its own model. ──
    let (gr_in, gr_out, gr_dollars, gr_calls) = match models.group_review {
        Some(m) => {
            let e = group_review_estimate_with(fit, sites, repo.selected, flags.backend);
            let gr_scale = output_scale(m.id);
            let gout = e.output_tokens * gr_scale + e.calls as f64 * extra(Effort::GroupReview);
            (
                e.input_tokens,
                gout,
                (e.input_tokens * m.price_in + gout * m.price_out) / 1_000_000.0,
                e.calls,
            )
        }
        None => (0.0, 0.0, 0.0, 0),
    };

    // ── Alternatives: one call per batch of rules, each re-sending the digest and repo map
    // (never cached) with that batch's option sets. ──
    let multi = repo.multi_option_selected;
    let alt_calls = multi.div_ceil(ALTERNATIVES_BATCH_RULES);
    let alt_own = if multi > 0 {
        multi as f64 * ALTERNATIVES_INPUT_TOKENS_PER_RULE + ALTERNATIVES_INPUT_TOKENS_PER_CALL
    } else {
        0.0
    };
    let alt_in = match flags.backend {
        // Everything the call sends is written to the CLI's cache, at the CLI's write price.
        ProjectBackend::Cli => {
            (alt_calls as f64 * (prefix_tokens + CLI_CALL_OVERHEAD_TOKENS) + alt_own)
                * CLI_CACHE_WRITE_MULT
        }
        ProjectBackend::Api => alt_calls as f64 * prefix_tokens + alt_own,
    };
    // Not scaled by the model: the reply fills its per-rule allowance (6,800 output tokens a call
    // for 17 rules in the lumen run, 4,300 in the supabase-portal fixture's), where the model
    // scale was measured on the scan's replies.
    let alt_out = f64::from(ALTERNATIVES_OUTPUT_TOKENS_PER_RULE) * multi as f64
        + alt_calls as f64 * extra(Effort::Alternatives);

    // ── Detail regeneration (terse_output): audit model, no batch discount. ──
    let regen = if flags.terse_output {
        regen_of(findings_out)
    } else {
        RegenerationEstimate {
            findings: 0.0,
            calls: 0,
            input_tokens: 0.0,
            output_tokens: 0.0,
        }
    };
    // The expected figure is the usual run's text; the model's scale applies to it. The ceiling
    // (every repeat round at the request cap) is already an upper bound and is not scaled.
    let regen_in = match flags.backend {
        ProjectBackend::Cli => {
            (regen.input_tokens + regen.calls as f64 * CLI_CALL_OVERHEAD_TOKENS)
                * CLI_CACHE_WRITE_MULT
        }
        ProjectBackend::Api => regen.input_tokens,
    };
    let regen_out = if scale_regen_output {
        regen.output_tokens * scan_scale
    } else {
        regen.output_tokens
    } + regen.calls as f64 * extra(Effort::DetailRegeneration);

    // The rates the fix stage and the clone judge are billed at: their own model's, except on the
    // CLI backend, where the fast model was billed at the calibration model's rates in every run
    // measured ([`CLI_FAST_MODEL_BILLED_AS_CALIBRATION`]).
    let billed_as = |m: PricedModel<'a>| -> PricedModel<'a> {
        if flags.backend == ProjectBackend::Cli
            && CLI_FAST_MODEL_BILLED_AS_CALIBRATION
            && m.id.contains("haiku")
        {
            PricedModel {
                id: m.id,
                price_in: models.calibration.price_in,
                price_out: models.calibration.price_out,
            }
        } else {
            m
        }
    };
    // ── Fix stage: one sentence per finding on the fix model. ──
    let (fix_in, fix_out, fix_dollars, fix_calls) = match models.fix.map(billed_as) {
        Some(m) if findings > 0.0 => {
            let batches = (findings as usize).div_ceil(FIX_BATCH_FINDINGS) as f64;
            let fix_extra = batches * extra(Effort::FixGeneration);
            let (fin, fout) = match flags.backend {
                ProjectBackend::Cli => (
                    (findings * fit.fix_cli_input_tokens_per_site
                        + batches * CLI_CALL_OVERHEAD_TOKENS)
                        * CLI_CACHE_WRITE_MULT,
                    findings * fit.fix_cli_output_tokens_per_site + fix_extra,
                ),
                ProjectBackend::Api => (
                    findings * FIX_INPUT_TOKENS_PER_FINDING + batches * cli_call,
                    findings * FIX_OUTPUT_TOKENS_PER_FINDING + fix_extra,
                ),
            };
            (
                fin,
                fout,
                (fin * m.price_in + fout * m.price_out) / 1_000_000.0,
                (findings as usize).div_ceil(FIX_BATCH_FINDINGS),
            )
        }
        _ => (0.0, 0.0, 0.0, 0),
    };

    // ── Rule fit judge and the possible-duplicate check: priced from the assumed problems. ──
    // Every assumed problem is priced as one invented id for the rule fit judge (at most
    // RULE_FIT_IDS_PER_CALL a call). The duplicate check is priced by what recorded runs needed for a
    // problem. The stage has no cap on candidate pairs per run, so a report with many rows close
    // together in many files can cost more than that.
    let assumed_problems = if selected > 0 {
        findings.ceil().max(0.0) as usize
    } else {
        0
    };
    let (rf_in, rf_out, rf_dollars, rf_calls) = match models.rule_fit.map(billed_as) {
        Some(m) if assumed_problems > 0 => {
            // Each call that proposes rules is followed by one that checks them against their
            // full text, and a small share of both by a second call about the items left open.
            let pairs = assumed_problems.div_ceil(RULE_FIT_IDS_PER_CALL);
            let priced = pairs as f64 * (1.0 + RULE_FIT_SECOND_CALL_SHARE);
            let sent = RULE_FIT_INPUT_TOKENS_PER_CALL + RULE_FIT_CHECK_INPUT_TOKENS_PER_CALL;
            let tin = match flags.backend {
                ProjectBackend::Cli => {
                    priced * (sent + 2.0 * CLI_CALL_OVERHEAD_TOKENS) * CLI_CACHE_WRITE_MULT
                }
                ProjectBackend::Api => priced * sent,
            };
            let tout = priced
                * (RULE_FIT_OUTPUT_TOKENS_PER_CALL
                    + RULE_FIT_CHECK_OUTPUT_TOKENS_PER_CALL
                    + 2.0 * extra(Effort::RuleFit));
            (
                tin,
                tout,
                (tin * m.price_in + tout * m.price_out) / 1_000_000.0,
                (2.0 * priced).ceil() as usize,
            )
        }
        _ => (0.0, 0.0, 0.0, 0),
    };
    let (dup_in, dup_out, dup_dollars, dup_calls) = match models.duplicate_check.map(billed_as) {
        Some(m) if assumed_problems > 0 => {
            let calls = fit.duplicate_check.calls(assumed_problems);
            // The fit was read from runs on the CLI, so the prompt of the CLI is in it.
            let written = match flags.backend {
                ProjectBackend::Cli => CLI_CACHE_WRITE_MULT,
                ProjectBackend::Api => 1.0,
            };
            let tin = calls as f64 * fit.duplicate_check.input_tokens_per_call * written;
            let tout = calls as f64 * fit.duplicate_check.output_tokens_per_call;
            (
                tin,
                tout,
                (tin * m.price_in + tout * m.price_out) / 1_000_000.0,
                calls,
            )
        }
        _ => (0.0, 0.0, 0.0, 0),
    };

    // ── Clone judge: two small calls. ──
    let (judge_tokens, judge_dollars, judge_calls) = match models.clone_judge.map(billed_as) {
        Some(m) => {
            let tin = match flags.backend {
                ProjectBackend::Cli => {
                    CLONE_JUDGE_CALLS
                        * (CLONE_JUDGE_INPUT_TOKENS + CLI_CALL_OVERHEAD_TOKENS)
                        * CLI_CACHE_WRITE_MULT
                }
                ProjectBackend::Api => CLONE_JUDGE_CALLS * CLONE_JUDGE_INPUT_TOKENS,
            };
            let tout = CLONE_JUDGE_CALLS * CLONE_JUDGE_OUTPUT_TOKENS;
            (
                tin + tout,
                (tin * m.price_in + tout * m.price_out) / 1_000_000.0,
                CLONE_JUDGE_CALLS as usize,
            )
        }
        None => (0.0, 0.0, 0),
    };

    // ── Deep tier: three whole-repo prose passes at the audit model. ──
    let (deep_in, deep_out) = if flags.deep {
        (
            code_tokens * DEEP_PASSES,
            DEEP_OUT_TOKENS_PER_PASS * DEEP_PASSES,
        )
    } else {
        (0.0, 0.0)
    };

    // The dollars of each stage, in the stage names the run's telemetry table uses (the
    // resolution round is part of the scan row there), so a saved run's table can be set beside
    // them stage by stage.
    let stages = RunStageDollars {
        scan: ((scan_in * scan_in_price + scan_out * scan_out_price) * batch_discount
            + (resolution_in * scan_in_price + resolution_out * scan_out_price))
            / 1_000_000.0,
        alternatives: (alt_in * scan_in_price + alt_out * scan_out_price) / 1_000_000.0,
        detail: (regen_in * scan_in_price + regen_out * scan_out_price) / 1_000_000.0,
        calibration: (cal_in * cal_in_price + cal_out * cal_out_price) / 1_000_000.0,
        group_review: gr_dollars,
        rule_fit: rf_dollars,
        duplicate_check: dup_dollars,
        fix: fix_dollars,
        deep: (deep_in * scan_in_price + deep_out * scan_out_price) / 1_000_000.0,
        clone_judge: judge_dollars,
    };
    let total_tokens = (scan_in
        + scan_out
        + resolution_in
        + resolution_out
        + cal_in
        + cal_out
        + alt_in
        + alt_out
        + deep_in
        + deep_out
        + regen_in
        + regen_out
        + gr_in
        + gr_out
        + rf_in
        + rf_out
        + dup_in
        + dup_out
        + fix_in
        + fix_out
        + judge_tokens) as u64;
    let total_passes = passes
        + resolution_calls
        + usize::from(alt_calls > 0) * alt_calls
        + regen.calls
        + gr_calls
        + rf_calls
        + dup_calls
        + fix_calls
        + judge_calls
        + calibration.calls;
    (total_tokens, stages, total_passes)
}

/// One repo's line under the pre-audit estimate:
/// `acme/api: 360,000 characters in 41 file(s), about $1.20 (4 model calls)`.
pub fn repo_estimate_line(
    repo: &str,
    files: usize,
    code_chars: usize,
    row: &RepoEstimate,
) -> String {
    let dollars = if row.dollars < 0.01 {
        "<$0.01".to_string()
    } else {
        format!("about ${:.2}", row.dollars)
    };
    format!(
        "{repo}: {code_chars} characters in {files} file(s), {dollars} ({} model calls)",
        row.passes
    )
}

/// The line for a repo whose rule choice is not known yet. It is left out of the estimate rather
/// than priced on a guessed number of rules.
pub fn unknown_rules_repo_line(repo: &str) -> String {
    format!(
        "{repo}: rules chosen: unknown. Open this repo's rule list to include it in the estimate."
    )
}

/// The line for a repo that could not be read. It is left out of the estimate, and the line says
/// so: a repo missing from the figure must not read as a cheap one.
pub fn unreadable_repo_line(repo: &str, why: &str) -> String {
    format!("{repo}: could not be read ({why}). It is not in this estimate.")
}

// ── The agent finder's estimate (design section 7) ─────────────────────────────────────────────
//
// The estimate is a TOKEN fit priced at the finder model's API prices (GitHub #693, #715). For
// each of the four kinds of token a piece uses (fresh input, cache reads, cache writes, output)
// the fit holds tokens for each 1,000 counted lines and tokens for each piece. The fits are made on
// the recorded fixture runs of the keyed fixtures that are not hold-outs; the data, the method,
// the bar a model must clear for a fit of its own and every piece's error are in
// `crates/server/tests/agent_finder_rate_fit.rs`, which fails when a constant here is no longer
// the fit. A price change needs no refit: the prices come from the model registry at the time of
// the estimate. The joints figure is a starting guess in dollars: the recorded runs keep no joints
// usage, so the fitted figure excludes joints calls. These names live here and nowhere else: the
// command line estimate, the per-piece spend ceiling, the cockpit and the tests all read them.

/// Tokens of the four kinds a finder piece uses. A fitted figure, so it is a whole number of
/// tokens held as `f64`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinderTokens {
    /// Fresh input: input tokens neither read from nor written to the prompt cache.
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

/// A token fit: the tokens of each kind for each 1,000 counted lines of a piece, and for each
/// piece (the checklist, the context and the opening turns).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentFinderTokenFit {
    pub per_1000_lines: FinderTokens,
    pub per_piece: FinderTokens,
}

/// The pooled token fit: every recorded piece, whatever model ran it. A model with no fit of its
/// own in [`AGENT_FINDER_MODEL_FITS`] is priced on this fit at its own prices, and its estimate
/// says it is less certain.
pub const AGENT_FINDER_POOLED_FIT: AgentFinderTokenFit = AgentFinderTokenFit {
    per_1000_lines: FinderTokens {
        input: 5.0,
        cache_read: 382_146.0,
        cache_write: 49_396.0,
        output: 25_431.0,
    },
    per_piece: FinderTokens {
        input: 13.0,
        cache_read: 174_657.0,
        cache_write: 110_884.0,
        output: 51_554.0,
    },
};

/// The models with enough recorded pieces of their own for a fit of their own (the bar is in the
/// fit record), each with its token fit.
pub const AGENT_FINDER_MODEL_FITS: [(&str, AgentFinderTokenFit); 1] = [(
    "claude-fable-5-2",
    AgentFinderTokenFit {
        per_1000_lines: FinderTokens {
            input: 3.0,
            cache_read: 315_178.0,
            cache_write: 44_884.0,
            output: 24_400.0,
        },
        per_piece: FinderTokens {
            input: 12.0,
            cache_read: 172_695.0,
            cache_write: 115_120.0,
            output: 53_612.0,
        },
    },
)];

/// Dollars for each joints call (one for a repository that was cut into two or more pieces).
pub const AGENT_FINDER_USD_PER_JOINTS_CALL: f64 = 1.50;

/// What the comparison of an app with its server (#1776) adds to a piece: each one also writes a
/// list of its calls and addresses, in one more turn. NOT fitted, because no recorded run has it
/// on: calculated from the size of such a list for the test pair (51 entries in 2,392 lines, about
/// 1,900 output tokens for each 1,000 lines) and set to twice that, so the estimate errs high.
pub const AGENT_FINDER_COMPARISON_LISTS: AgentFinderTokenFit = AgentFinderTokenFit {
    per_1000_lines: FinderTokens {
        input: 0.0,
        cache_read: 0.0,
        cache_write: 4_000.0,
        output: 4_000.0,
    },
    per_piece: FinderTokens {
        input: 0.0,
        cache_read: 150_000.0,
        cache_write: 1_000.0,
        output: 500.0,
    },
};
/// One call of the second look, which reads the code of every difference again. NOT fitted either:
/// twenty differences, with the files they stand in, read in about twenty turns.
pub const AGENT_FINDER_COMPARISON_CALL: FinderTokens = FinderTokens {
    input: 0.0,
    cache_read: 2_000_000.0,
    cache_write: 100_000.0,
    output: 20_000.0,
};
/// How many counted lines of a repository one call of the second look is expected to serve.
pub const AGENT_FINDER_LINES_PER_COMPARISON_CALL: usize = 10_000;
/// One call that traces open questions. NOT fitted, because no recorded run has it on: calculated
/// for six questions, each followed through about four files, in about twenty-five turns.
pub const AGENT_FINDER_TRACE_CALL: FinderTokens = FinderTokens {
    input: 0.0,
    cache_read: 1_500_000.0,
    cache_write: 100_000.0,
    output: 18_000.0,
};
/// The call behind it, in which a second agent looks for a way round the answers that would take a
/// finding off the list or lower its rating. NOT fitted: calculated for three findings, each
/// followed through about five files, in about twenty turns, and priced for every tracing call.
pub const AGENT_FINDER_SECOND_READER_CALL: FinderTokens = FinderTokens {
    input: 0.0,
    cache_read: 1_000_000.0,
    cache_write: 75_000.0,
    output: 9_000.0,
};
/// How many questions one such call is given (`camerata_server::trace_questions::PER_SHEET`).
pub const AGENT_FINDER_QUESTIONS_PER_TRACE_CALL: usize = 6;
/// How many open questions a run leaves for each problem it finds, the places nobody looked at
/// among them. NOT fitted: set by judgement until runs with the step on are recorded.
pub const AGENT_FINDER_QUESTIONS_PER_PROBLEM: f64 = 0.08;
/// The low end of the shown range, as a multiple of the expected figure.
pub const AGENT_FINDER_LOW_FACTOR: f64 = 0.6;
/// The high end of the shown range, as a multiple of the expected figure.
pub const AGENT_FINDER_HIGH_FACTOR: f64 = 1.8;

/// One model's API prices in US dollars per token, for the four kinds of token. Cache writes are
/// at the API's five minute cache price (the finder's API loop writes its cache with it).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FinderTokenPrices {
    pub input: f64,
    pub cache_read: f64,
    pub cache_write: f64,
    pub output: f64,
}

impl FinderTokens {
    /// What these tokens cost at `prices`.
    pub fn usd(&self, prices: &FinderTokenPrices) -> f64 {
        self.input * prices.input
            + self.cache_read * prices.cache_read
            + self.cache_write * prices.cache_write
            + self.output * prices.output
    }
}

/// `id` without a trailing `-YYYYMMDD` date, when it has one.
fn undated(id: &str) -> Option<&str> {
    let (base, suffix) = id.rsplit_once('-')?;
    (suffix.len() == 8 && suffix.bytes().all(|b| b.is_ascii_digit())).then_some(base)
}

/// The token fit of `model`, when it has one of its own.
pub fn agent_finder_model_fit(model: &str) -> Option<&'static AgentFinderTokenFit> {
    AGENT_FINDER_MODEL_FITS
        .iter()
        // A dated snapshot id has its base model's fit, as it has its base model's prices
        // (`camerata_llm::model_registry::registry_entry_for`).
        .find(|(id, _)| *id == model.trim() || Some(*id) == undated(model.trim()))
        .map(|(_, fit)| fit)
}

/// What the agent finder's estimate is priced for: the finder model and its API prices. The server
/// builds it from the model registry (`camerata_server::preflight::agent_finder_pricing`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AgentFinderPricing<'a> {
    /// The finder model whose own token fit is used, when it has one. `None` (a caller that does
    /// not know the model) uses the pooled fit.
    pub model: Option<&'a str>,
    /// The prices the tokens are priced at.
    pub prices: FinderTokenPrices,
}

impl AgentFinderPricing<'_> {
    /// The token fit this estimate uses, and whether it is the model's own.
    pub fn fit(&self) -> (&'static AgentFinderTokenFit, bool) {
        match self.model.and_then(agent_finder_model_fit) {
            Some(fit) => (fit, true),
            None => (&AGENT_FINDER_POOLED_FIT, false),
        }
    }

    /// True when the model has too few recorded pieces for a fit of its own, so the figure is the
    /// pooled fit at its prices and is less certain.
    pub fn less_certain(&self) -> bool {
        !self.fit().1
    }

    /// Dollars for each 1,000 counted lines in a piece.
    pub fn usd_per_1000_lines(&self) -> f64 {
        self.fit().0.per_1000_lines.usd(&self.prices)
    }

    /// Dollars of fixed cost for each piece.
    pub fn usd_per_piece(&self) -> f64 {
        self.fit().0.per_piece.usd(&self.prices)
    }

    /// The estimate of one piece of `lines` counted lines (no joints call): the figure the piece's
    /// spend ceiling is four times.
    pub fn piece_usd(&self, lines: usize) -> f64 {
        self.usd_per_piece() + lines as f64 / 1_000.0 * self.usd_per_1000_lines()
    }
}

/// One piece as the estimate needs it: its unit, how many files and how many lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFinderPieceSize {
    pub unit: String,
    pub files: usize,
    pub lines: usize,
}

/// One row of the pieces table: a unit with its pieces, files and lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentFinderUnitRow {
    pub unit: String,
    pub pieces: usize,
    pub files: usize,
    pub lines: usize,
}

/// The agent finder's pre-flight figures for one repository.
#[derive(Clone, Debug, PartialEq)]
pub struct AgentFinderEstimate {
    /// One row for each unit, in the order the units first appear.
    pub rows: Vec<AgentFinderUnitRow>,
    pub pieces: usize,
    /// 1 when the repository is cut into two or more pieces, else 0.
    pub joints_calls: usize,
    /// The calls that look at the differences between an app and its server again, 0 while the
    /// comparison is off ([`Self::with_comparison`]).
    pub comparison_calls: usize,
    /// What those calls cost, a part of `expected_usd`.
    pub comparison_calls_usd: f64,
    /// The calls that compare the app with its database, for the differences the code shows now.
    pub database_calls: usize,
    pub database_calls_usd: f64,
    /// The calls that trace the questions the pieces leave open, each with the call of its second
    /// reader, 0 while that is off
    /// ([`Self::with_open_questions`]).
    pub trace_calls: usize,
    pub trace_calls_usd: f64,
    pub expected_usd: f64,
    pub low_usd: f64,
    pub high_usd: f64,
    /// The finder model has no token fit of its own ([`AgentFinderPricing::less_certain`]).
    pub less_certain: bool,
    /// The prices are the default finder model's because the registry has no prices for the
    /// model that was asked for ([`AgentFinderPricing::model`] is `None`).
    pub default_prices: bool,
}

/// The agent finder's estimate for the pieces of ONE repository, priced by `pricing`: for each
/// 1,000 counted lines, for each piece, and for the joints call a repository cut into two or more
/// pieces needs.
pub fn estimate_agent_finder(
    pieces: &[AgentFinderPieceSize],
    pricing: &AgentFinderPricing<'_>,
) -> AgentFinderEstimate {
    let mut rows: Vec<AgentFinderUnitRow> = Vec::new();
    for p in pieces {
        match rows.iter_mut().find(|r| r.unit == p.unit) {
            Some(row) => {
                row.pieces += 1;
                row.files += p.files;
                row.lines += p.lines;
            }
            None => rows.push(AgentFinderUnitRow {
                unit: p.unit.clone(),
                pieces: 1,
                files: p.files,
                lines: p.lines,
            }),
        }
    }
    let lines: usize = pieces.iter().map(|p| p.lines).sum();
    let joints_calls = usize::from(pieces.len() >= 2);
    let expected_usd = lines as f64 / 1_000.0 * pricing.usd_per_1000_lines()
        + pieces.len() as f64 * pricing.usd_per_piece()
        + joints_calls as f64 * AGENT_FINDER_USD_PER_JOINTS_CALL;
    AgentFinderEstimate {
        rows,
        pieces: pieces.len(),
        joints_calls,
        comparison_calls: 0,
        comparison_calls_usd: 0.0,
        database_calls: 0,
        database_calls_usd: 0.0,
        trace_calls: 0,
        trace_calls_usd: 0.0,
        expected_usd,
        low_usd: expected_usd * AGENT_FINDER_LOW_FACTOR,
        high_usd: expected_usd * AGENT_FINDER_HIGH_FACTOR,
        less_certain: pricing.less_certain(),
        default_prices: pricing.model.is_none(),
    }
}

impl AgentFinderEstimate {
    /// The same estimate for a run that also compares the app with its server (#1776): the longer
    /// answers of the pieces, and the calls of the second look. Whether a repository calls a
    /// server is not known before the run, so every repository is priced as if it did.
    pub fn with_comparison(mut self, pricing: &AgentFinderPricing<'_>) -> Self {
        if self.pieces == 0 {
            return self;
        }
        let lines: usize = self.rows.iter().map(|r| r.lines).sum();
        let lists = &AGENT_FINDER_COMPARISON_LISTS;
        self.comparison_calls = lines
            .div_ceil(AGENT_FINDER_LINES_PER_COMPARISON_CALL)
            .max(1);
        self.comparison_calls_usd =
            self.comparison_calls as f64 * AGENT_FINDER_COMPARISON_CALL.usd(&pricing.prices);
        self.expected_usd += lines as f64 / 1_000.0 * lists.per_1000_lines.usd(&pricing.prices)
            + self.pieces as f64 * lists.per_piece.usd(&pricing.prices)
            + self.comparison_calls_usd;
        self.with_range()
    }

    /// The same estimate for a run that also compares the app with its database (#1776): reading
    /// both sides costs nothing, so only the `calls` of the second look are priced.
    pub fn with_database_calls(mut self, calls: usize, pricing: &AgentFinderPricing<'_>) -> Self {
        self.database_calls = calls;
        self.database_calls_usd = calls as f64 * AGENT_FINDER_COMPARISON_CALL.usd(&pricing.prices);
        self.expected_usd += self.database_calls_usd;
        self.with_range()
    }

    /// The same estimate for a run that also traces open questions. How many there are is not known
    /// before the run, so they are taken from the problems the files are expected to have.
    pub fn with_open_questions(mut self, pricing: &AgentFinderPricing<'_>) -> Self {
        let files: usize = self.rows.iter().map(|r| r.files).sum();
        let questions = files as f64 * RUN_FIT.sites_per_file * AGENT_FINDER_QUESTIONS_PER_PROBLEM;
        let batches = (questions / AGENT_FINDER_QUESTIONS_PER_TRACE_CALL as f64).ceil() as usize;
        self.trace_calls = 2 * batches;
        self.trace_calls_usd = batches as f64
            * (AGENT_FINDER_TRACE_CALL.usd(&pricing.prices)
                + AGENT_FINDER_SECOND_READER_CALL.usd(&pricing.prices));
        self.expected_usd += self.trace_calls_usd;
        self.with_range()
    }

    fn with_range(mut self) -> Self {
        self.low_usd = self.expected_usd * AGENT_FINDER_LOW_FACTOR;
        self.high_usd = self.expected_usd * AGENT_FINDER_HIGH_FACTOR;
        self
    }
}

/// The sum of several repositories' estimates (rows are kept apart; the figures add).
pub fn sum_agent_finder(parts: &[AgentFinderEstimate]) -> AgentFinderEstimate {
    AgentFinderEstimate {
        rows: parts.iter().flat_map(|p| p.rows.clone()).collect(),
        pieces: parts.iter().map(|p| p.pieces).sum(),
        joints_calls: parts.iter().map(|p| p.joints_calls).sum(),
        comparison_calls: parts.iter().map(|p| p.comparison_calls).sum(),
        comparison_calls_usd: parts.iter().map(|p| p.comparison_calls_usd).sum(),
        database_calls: parts.iter().map(|p| p.database_calls).sum(),
        database_calls_usd: parts.iter().map(|p| p.database_calls_usd).sum(),
        trace_calls: parts.iter().map(|p| p.trace_calls).sum(),
        trace_calls_usd: parts.iter().map(|p| p.trace_calls_usd).sum(),
        expected_usd: parts.iter().map(|p| p.expected_usd).sum(),
        low_usd: parts.iter().map(|p| p.low_usd).sum(),
        high_usd: parts.iter().map(|p| p.high_usd).sum(),
        less_certain: parts.iter().any(|p| p.less_certain),
        default_prices: parts.iter().any(|p| p.default_prices),
    }
}

/// The finder stage's line under the pre-audit estimate when the project's finder is the agent:
/// `acme/api: finder stage about $4.20 (range $2.52 to $7.56), 3 piece(s)`. The figures are the
/// ones [`estimate_agent_finder`] produced (the server sends them per repo); there is no second
/// estimate.
pub fn agent_finder_repo_line(
    repo: &str,
    pieces: usize,
    expected_usd: f64,
    low_usd: f64,
    high_usd: f64,
) -> String {
    format!(
        "{repo}: finder stage about ${expected_usd:.2} (range ${low_usd:.2} to ${high_usd:.2}), \
         {pieces} piece(s)"
    )
}

/// The pieces table as lines of text: a heading, then one line for each unit.
pub fn agent_finder_table_lines(estimate: &AgentFinderEstimate) -> Vec<String> {
    let width = estimate
        .rows
        .iter()
        .map(|r| r.unit.chars().count())
        .max()
        .unwrap_or(0)
        .max("unit".len());
    let mut lines = vec![format!(
        "{:<width$}  {:>6}  {:>6}  {:>8}",
        "unit", "pieces", "files", "lines"
    )];
    for r in &estimate.rows {
        lines.push(format!(
            "{:<width$}  {:>6}  {:>6}  {:>8}",
            r.unit, r.pieces, r.files, r.lines
        ));
    }
    lines
}

#[cfg(test)]
mod saved_runs_tests;

#[cfg(test)]
mod agent_finder_estimate_tests;

#[cfg(test)]
mod stage_effort_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_per_repo_lines_say_what_each_repo_costs_and_name_a_missing_one() {
        let row = RepoEstimate {
            repo: "acme/api".into(),
            tokens: 1000,
            dollars: 1.234,
            passes: 4,
            ceiling_usd: 1.234,
        };
        assert_eq!(
            repo_estimate_line("acme/api", 41, 360_000, &row),
            "acme/api: 360000 characters in 41 file(s), about $1.23 (4 model calls)"
        );
        let cheap = RepoEstimate {
            dollars: 0.001,
            ..row
        };
        assert!(repo_estimate_line("acme/api", 1, 10, &cheap).contains("<$0.01"));
        let unknown = unknown_rules_repo_line("acme/jobs");
        assert!(unknown.starts_with("acme/jobs: ") && unknown.contains("unknown"));
        assert!(!unknown.contains('\u{2014}'));
        let gone = unreadable_repo_line("acme/web", "no local folder set");
        assert!(gone.contains("not in this estimate") && gone.starts_with("acme/web: "));
        assert!(!gone.contains('\u{2014}'));
    }

    /// M1: the scan chunks each repo on its own, so the estimate must too. Eleven repos of
    /// 360,000 characters are 22 chunks of scan, not the 12 a single 3,960,000-character stream
    /// gives.
    #[test]
    fn a_multi_repo_estimate_chunks_each_repo_separately() {
        let repos: Vec<RepoEstimateInput> = (0..11)
            .map(|i| RepoEstimateInput {
                repo: format!("acme/svc-{i}"),
                code_chars: 360_000,
                selected: 1,
                multi_option_selected: 0,
            })
            .collect();
        let est = estimate_audit_cost_by_repo(
            &repos,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            false,
        );
        assert_eq!(est.rows.len(), 11, "one row per repo");
        let merged = estimate_audit_cost(
            11 * 360_000,
            1,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            est.passes > merged.2,
            "per repo {} passes vs one stream {}",
            est.passes,
            merged.2
        );
        assert!(est.dollars > merged.1, "{} vs {}", est.dollars, merged.1);
        // The total is the sum of the rows, exactly.
        assert_eq!(est.passes, est.rows.iter().map(|r| r.passes).sum::<usize>());
        assert_eq!(est.tokens, est.rows.iter().map(|r| r.tokens).sum::<u64>());
        // Two repos with the same file name and the same size are two rows, not one.
        assert_eq!(est.rows[0].repo, "acme/svc-0");
        assert_eq!(est.rows[10].repo, "acme/svc-10");
    }

    /// One repo prices exactly as `estimate_audit_cost` does (the single-repo path is unchanged).
    #[test]
    fn a_single_repo_estimate_equals_the_plain_estimate() {
        let one = [RepoEstimateInput {
            repo: "acme/a".into(),
            code_chars: 500_000,
            selected: 20,
            multi_option_selected: 3,
        }];
        let est = estimate_audit_cost_by_repo(
            &one,
            "batch",
            3.0,
            15.0,
            3.0,
            15.0,
            true,
            false,
            ProjectBackend::Api,
            true,
        );
        let plain = estimate_audit_cost(
            500_000,
            20,
            "batch",
            3.0,
            15.0,
            3.0,
            15.0,
            true,
            false,
            ProjectBackend::Api,
            3,
            true,
        );
        assert_eq!((est.tokens, est.dollars, est.passes), plain);
    }

    #[test]
    fn the_default_mode_is_priced_as_batch_on_the_api_backend_only() {
        assert_eq!(estimate_mode("auto", ProjectBackend::Api), "batch");
        assert_eq!(estimate_mode("job", ProjectBackend::Api), "batch");
        assert_eq!(estimate_mode("auto", ProjectBackend::Cli), "parallel");
        assert_eq!(estimate_mode("parallel", ProjectBackend::Api), "parallel");
        assert_eq!(
            estimate_mode("sequential", ProjectBackend::Api),
            "sequential"
        );
        assert_eq!(estimate_mode("batch", ProjectBackend::Cli), "batch");
    }

    #[test]
    fn human_tokens_formats_by_magnitude() {
        assert_eq!(human_tokens(900), "900");
        assert_eq!(human_tokens(2_000), "2k");
        assert_eq!(human_tokens(350_000), "350k");
        assert_eq!(human_tokens(2_000_000), "2.0M");
    }

    #[test]
    fn det_tool_label_maps_known_and_passes_through_unknown() {
        assert_eq!(det_tool_label("floor"), "Security floor");
        assert_eq!(det_tool_label("unrouted"), "Unrouted rules");
        assert_eq!(det_tool_label("clippy"), "clippy");
        // (the "ruff" passthrough case was a duplicate test in cockpit.rs; merged here.)
        assert_eq!(det_tool_label("ruff"), "ruff");
    }

    #[test]
    fn spend_limit_blank_is_no_limit_and_a_bad_value_is_an_error_not_no_limit() {
        assert_eq!(parse_spend_limit(""), Ok(None));
        assert_eq!(parse_spend_limit("   "), Ok(None));
        assert_eq!(parse_spend_limit("25"), Ok(Some(25.0)));
        assert_eq!(parse_spend_limit(" $1,250.50 "), Ok(Some(1250.5)));
        for bad in ["0", "-5", "abc", "NaN", "inf", "12 dollars"] {
            let err = parse_spend_limit(bad).expect_err(bad);
            assert!(err.contains("positive dollar amount"), "{err}");
        }
    }

    /// Zach's decision (2026-10-29): "whatever it costs to get TRUE OUTPUT is just what it
    /// costs". A real inspection runs with NO run-wide cost limit unless the operator sets one,
    /// so the field the cockpit opens with parses to no limit.
    #[test]
    fn the_cockpits_spend_limit_field_opens_blank_which_is_no_limit() {
        assert_eq!(DEFAULT_SPEND_LIMIT_TEXT, "");
        assert_eq!(parse_spend_limit(DEFAULT_SPEND_LIMIT_TEXT), Ok(None));
    }

    #[test]
    fn default_finding_status_is_active() {
        assert_eq!(default_finding_status(), "active");
    }

    // ── estimate_audit_cost — pricing model. Moved from the cockpit + scan UI; all
    // assertions preserved. Pure math, no VirtualDom. ─────────────────────────────

    /// Sequential mode (1 batch per chunk) has no caching reuse across batches — the
    /// estimate must match the pre-caching math (full digest price every pass).
    #[test]
    fn sequential_mode_no_cache_discount() {
        // Small repo: 100k chars, 0 rules, sequential.
        let (toks, dollars, passes) = estimate_audit_cost(
            100_000,
            0,
            "sequential",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(passes, 1, "0 rules + sequential = one pass");
        assert!(toks > 0, "some tokens");
        assert!(dollars > 0.0, "some cost");
    }

    /// Parallel mode with multiple batches should cost LESS than the naive per-batch full
    /// price because subsequent batches read the digest from cache at ~0.1×.
    #[test]
    fn parallel_multi_batch_cheaper_than_sequential_sum() {
        // 30 rules -> ceil(30/15)=2 batches; 350k chars = 1 chunk. Passes = 2 main scan passes
        // + 2 resolution-round passes (the resolution round now runs the SAME rule-batch count
        // as the main scan — see the fn doc's "Resolution round" section) = 4.
        let (_, dollars_parallel, passes_parallel) = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(
            passes_parallel, 4,
            "2 scan batches + 2 resolution-round passes for 30 rules"
        );

        // If we ran sequential with 30 rules we get 1 pass; run twice to simulate
        // the naive "pay full price twice" baseline.
        let (_, dollars_seq_single, _) = estimate_audit_cost(
            350_000,
            30,
            "sequential",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let naive_two_passes = dollars_seq_single * 2.0;

        assert!(
            dollars_parallel < naive_two_passes,
            "caching makes 2 parallel batches cheaper than naive 2× sequential: {dollars_parallel:.4} < {naive_two_passes:.4}"
        );
    }

    /// Single-batch parallel (1 rule, or 0 rules) has nothing to cache — no second batch
    /// to amortise over, so the discount path is not taken.
    #[test]
    fn parallel_single_batch_no_discount() {
        // 1 rule -> 1 batch in parallel mode.
        let (toks1, dollars1, passes1) = estimate_audit_cost(
            350_000,
            1,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (toks_seq, dollars_seq, passes_seq) = estimate_audit_cost(
            350_000,
            1,
            "sequential",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        // 1 main pass + 1 resolution-round pass (selected > 0, so the bounded resolution round
        // fires — see the fn doc's "Resolution round" section) = 2 for both modes (1 rule needs
        // only 1 rule-batch either way).
        assert_eq!(passes1, 2);
        assert_eq!(passes_seq, 2);
        // Token counts should be in the same ballpark (both are 1 pass over the same chunk).
        // The cache-write surcharge on the parallel path makes it *slightly* higher than
        // sequential, but they should be within 30% of each other.
        let ratio = toks1 as f64 / toks_seq as f64;
        assert!(
            ratio < 1.3,
            "single-batch parallel not much more expensive than sequential: ratio={ratio:.2}"
        );
        let _ = (dollars1, dollars_seq); // exercise the values without asserting exact amounts
    }

    /// Batch mode applies a flat 50% discount to the SCAN passes vs. parallel on the same
    /// config. Calibration is NOT discounted (it always runs real-time). The pass count
    /// is identical (same chunking + rule-batching).
    #[test]
    fn batch_mode_cheaper_than_parallel_due_to_scan_discount() {
        // 30 rules, 350k chars = 1 chunk, 2 rule-batches. Calibration = same model.
        let (_, dollars_parallel, passes_parallel) = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (_, dollars_batch, passes_batch) = estimate_audit_cost(
            350_000,
            30,
            "batch",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(
            passes_parallel, passes_batch,
            "same pass count in parallel and batch (only pricing differs)"
        );
        // Batch must be cheaper than parallel (scan discount applied), but the ratio is
        // not exactly 0.5 because calibration is priced at full rate in both modes.
        assert!(
            dollars_batch < dollars_parallel,
            "batch is cheaper than parallel: {dollars_batch:.4} < {dollars_parallel:.4}"
        );
        // The discount is at least 25% overall (scan dominates in a 2-batch, 1-chunk case).
        let ratio = dollars_batch / dollars_parallel;
        assert!(
            ratio < 0.75,
            "batch should be at least 25% cheaper than parallel: ratio={ratio:.4}"
        );
    }

    /// Batch mode with 0 rules (free-form, 1 pass per chunk): calibration cost is
    /// identical in both modes; scan cost is halved. Total must be cheaper in batch mode.
    #[test]
    fn batch_mode_zero_rules_cheaper_than_parallel() {
        let (_, dollars_parallel, _) = estimate_audit_cost(
            200_000,
            0,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (_, dollars_batch, _) = estimate_audit_cost(
            200_000,
            0,
            "batch",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            dollars_batch < dollars_parallel,
            "batch cheaper even with 0 rules: {dollars_batch:.4} < {dollars_parallel:.4}"
        );
    }

    /// Deep tier (three extra whole-repo passes) must ADD to the dollar figure, and it must be
    /// the single priciest option vs. full-vs-incremental on the same config.
    #[test]
    fn deep_tier_costs_more_and_is_the_priciest_option() {
        let base = |deep: bool| {
            estimate_audit_cost(
                350_000,
                30,
                "parallel",
                3.0,
                15.0,
                3.0,
                15.0,
                false,
                deep,
                ProjectBackend::Api,
                0,
                false,
            )
            .1
        };
        let standard = base(false);
        let deep = base(true);
        assert!(deep > standard, "deep adds cost: {deep:.4} > {standard:.4}");
    }

    /// The incremental flag is plumbed through but, with no changed-file breakdown available
    /// client-side, prices the same full-scan figure (over-estimate by design). It must not
    /// blow up the estimate and must equal the full-scan number for the same inputs.
    #[test]
    fn incremental_flag_prices_same_as_full_today() {
        let full = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let incremental = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            true,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(
            full.1, incremental.1,
            "incremental prices the full set today (no changed-file data): {} vs {}",
            full.1, incremental.1
        );
    }

    /// When AI scan is off (run_ai_review=false), the UI passes 0.0 for all model prices.
    /// estimate_audit_cost must return $0 in that case (no LLM calls, no token spend).
    #[test]
    fn ai_scan_off_zero_prices_yields_zero_dollars() {
        // Simulate the UI's behaviour when run_ai_review() is false: both model prices
        // are clamped to (0.0, 0.0) before calling estimate_audit_cost.
        let (toks, dollars, _passes) = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            0.0,
            0.0,
            0.0,
            0.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(
            dollars, 0.0,
            "zero prices must produce $0 estimate (AI scan off): got {dollars}"
        );
        // Token count is still computed (for informational display) even at $0.
        assert!(
            toks > 0,
            "token count should still be non-zero even when prices are zero"
        );
    }

    /// A free OpenRouter model has price_in=0.0 and price_out=0.0.  Passing those values
    /// must produce a $0 estimate (the model is free, so no cost regardless of token count).
    #[test]
    fn free_model_zero_prices_yields_zero_dollars() {
        let (_, dollars, _) = estimate_audit_cost(
            200_000,
            15,
            "parallel",
            0.0,
            0.0,
            0.0,
            0.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(
            dollars, 0.0,
            "free model (price_in=price_out=0) must yield $0 estimate: got {dollars}"
        );
    }

    /// A paid model with known registry prices must produce a non-zero estimate, and the
    /// estimate must scale with price: doubling the model price doubles the dollar figure.
    #[test]
    fn paid_model_registry_prices_produce_nonzero_and_scale_linearly() {
        let (_, dollars_base, _) = estimate_audit_cost(
            200_000,
            15,
            "parallel",
            1.0,
            5.0,
            1.0,
            5.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (_, dollars_double, _) = estimate_audit_cost(
            200_000,
            15,
            "parallel",
            2.0,
            10.0,
            2.0,
            10.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            dollars_base > 0.0,
            "paid model must yield non-zero estimate: {dollars_base}"
        );
        // Doubling prices must double the dollar figure (the function is linear in price).
        let ratio = dollars_double / dollars_base;
        assert!(
            (ratio - 2.0).abs() < 0.001,
            "doubling model prices must double the estimate: ratio={ratio:.4}"
        );
    }

    /// Sonnet 5 registry prices ($3/$15 per M) produce a meaningful estimate for a
    /// medium-sized repo scan — sanity-checks the default fallback used by the UI.
    #[test]
    fn sonnet_registry_price_estimate_is_positive() {
        // Sonnet 5 list price: $3 in / $15 out per million tokens.
        let (_, dollars, _) = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            dollars > 0.0,
            "Sonnet-priced estimate must be positive for a 350k-char, 30-rule scan: {dollars}"
        );
    }

    // ── Property / monotonicity tests ────────────────────────────────────────────────────────────
    // These sweep representative inputs to verify invariants that are hard to cover with point
    // tests. All use hand-rolled loops — no new crate dependency.

    /// Property 1 — MONOTONIC IN CODE SIZE: holding everything else fixed, increasing code_chars
    /// never decreases tokens and never decreases dollars.
    ///
    /// We sweep code_chars in order and assert each step is >= the previous. We include sizes
    /// that straddle chunk boundaries (CHUNK_DIGEST_CHARS = 350_000) so the property is verified
    /// across both single-chunk and multi-chunk inputs.
    #[test]
    fn prop_monotonic_in_code_size() {
        let sizes: &[usize] = &[50_000, 200_000, 350_000, 351_000, 700_000, 1_400_000];
        for &selected in &[0usize, 1, 15, 30, 60] {
            for &mode in &["sequential", "parallel", "batch"] {
                for &deep in &[false, true] {
                    let mut prev_toks = 0u64;
                    let mut prev_dollars = 0.0f64;
                    for &code_chars in sizes {
                        let (toks, dollars, _passes) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            false,
                            deep,
                            ProjectBackend::Api,
                            0,
                            false,
                        );
                        assert!(
                            toks >= prev_toks,
                            "tokens must be non-decreasing in code_chars: \
                                 code_chars={code_chars} selected={selected} mode={mode} \
 deep={deep} \
                                 prev_toks={prev_toks} toks={toks}"
                        );
                        assert!(
                            dollars >= prev_dollars,
                            "dollars must be non-decreasing in code_chars: \
                                 code_chars={code_chars} selected={selected} mode={mode} \
 deep={deep} \
                                 prev_dollars={prev_dollars:.6} dollars={dollars:.6}"
                        );
                        prev_toks = toks;
                        prev_dollars = dollars;
                    }
                }
            }
        }
    }

    /// Property 2 — MONOTONIC IN RULE COUNT (parallel): in "parallel" mode, increasing `selected`
    /// never decreases `passes` and never decreases `dollars`. Passes increase in steps of
    /// ceil(selected/15), so equality is expected within each 15-rule batch tier.
    #[test]
    fn prop_parallel_monotonic_in_rule_count() {
        let rule_counts: &[usize] = &[0, 1, 14, 15, 16, 30, 31, 60];
        for &code_chars in &[50_000usize, 200_000, 700_000] {
            let mut prev_passes = 0usize;
            let mut prev_dollars = 0.0f64;
            for &selected in rule_counts {
                let (_toks, dollars, passes) = estimate_audit_cost(
                    code_chars,
                    selected,
                    "parallel",
                    3.0,
                    15.0,
                    3.0,
                    15.0,
                    false,
                    false,
                    ProjectBackend::Api,
                    0,
                    false,
                );
                assert!(
                    passes >= prev_passes,
                    "passes must be non-decreasing in selected (parallel): \
                     code_chars={code_chars} selected={selected} \
                     prev_passes={prev_passes} passes={passes}"
                );
                assert!(
                    dollars >= prev_dollars,
                    "dollars must be non-decreasing in selected (parallel): \
                     code_chars={code_chars} selected={selected} \
                     prev_dollars={prev_dollars:.6} dollars={dollars:.6}"
                );
                prev_passes = passes;
                prev_dollars = dollars;
            }
        }
    }

    /// Property 3 — BATCH IS CHEAPER THAN PARALLEL: for non-zero audit prices, "batch" dollars
    /// are strictly less than "parallel" dollars on the same config. Passes are identical because
    /// chunking and rule-batching are mode-independent.
    ///
    /// We use non-zero audit prices (3.0/15.0) so the scan discount actually saves money.
    /// If audit prices were 0 the scan portion would contribute $0 in both modes and the totals
    /// would be equal; that edge-case is explicitly tested as ai_scan_off_zero_prices_yields_zero_dollars.
    #[test]
    fn prop_batch_cheaper_than_parallel() {
        for &code_chars in &[50_000usize, 200_000, 350_000, 700_000, 1_400_000] {
            for &selected in &[0usize, 1, 15, 30, 60] {
                let (_tp, dp, passes_p) = estimate_audit_cost(
                    code_chars,
                    selected,
                    "parallel",
                    3.0,
                    15.0,
                    3.0,
                    15.0,
                    false,
                    false,
                    ProjectBackend::Api,
                    0,
                    false,
                );
                let (_tb, db, passes_b) = estimate_audit_cost(
                    code_chars,
                    selected,
                    "batch",
                    3.0,
                    15.0,
                    3.0,
                    15.0,
                    false,
                    false,
                    ProjectBackend::Api,
                    0,
                    false,
                );
                assert_eq!(
                    passes_p, passes_b,
                    "passes must be equal for parallel vs batch: \
                         code_chars={code_chars} selected={selected}"
                );
                assert!(
                    db < dp,
                    "batch must be cheaper than parallel (scan discount): \
                         code_chars={code_chars} selected={selected} \
                         batch_dollars={db:.6} parallel_dollars={dp:.6}"
                );
            }
        }
    }

    /// Property 4 — DEEP ADDS COST: deep=true dollars are strictly greater than deep=false across
    /// the sweep, with the offending inputs in the failure message.
    #[test]
    fn prop_deep_is_the_priciest_lever() {
        for &code_chars in &[50_000usize, 200_000, 350_000, 700_000, 1_400_000] {
            for &selected in &[0usize, 1, 15, 30, 60] {
                for &mode in &["sequential", "parallel", "batch"] {
                    let base = |deep: bool| {
                        estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            false,
                            deep,
                            ProjectBackend::Api,
                            0,
                            false,
                        )
                        .1
                    };
                    let standard = base(false);
                    let with_deep = base(true);

                    assert!(
                        with_deep > standard,
                        "deep=true must cost more than deep=false: \
                         code_chars={code_chars} selected={selected} mode={mode} \
                         deep={with_deep:.6} standard={standard:.6}"
                    );
                }
            }
        }
    }

    /// Property 6 — ZERO PRICES => ZERO DOLLARS: for ANY combination of code/rules/mode/flags,
    /// if all four price args are 0.0 then dollars == 0.0. Token count may still be > 0 (it's
    /// computed for informational display regardless of price).
    #[test]
    fn prop_zero_prices_yield_zero_dollars() {
        for &code_chars in &[50_000usize, 200_000, 350_000, 700_000, 1_400_000] {
            for &selected in &[0usize, 1, 15, 30, 60] {
                for &mode in &["sequential", "parallel", "batch"] {
                    for &incremental in &[false, true] {
                        for &deep in &[false, true] {
                            let (toks, dollars, _) = estimate_audit_cost(
                                code_chars,
                                selected,
                                mode,
                                0.0,
                                0.0,
                                0.0,
                                0.0,
                                incremental,
                                deep,
                                ProjectBackend::Api,
                                0,
                                false,
                            );
                            assert_eq!(
                                dollars, 0.0,
                                "all-zero prices must yield $0: \
                                     code_chars={code_chars} selected={selected} mode={mode} \
 incremental={incremental} deep={deep} \
                                     got dollars={dollars}"
                            );
                            // Tokens are still computed (non-zero for non-trivial inputs).
                            let _ = toks;
                        }
                    }
                }
            }
        }
    }

    /// Property 7 — LINEAR IN PRICE: doubling all four price args exactly doubles dollars
    /// (within a tight relative tolerance of 1e-9). The function is linear in all price
    /// parameters, so this must hold exactly up to floating-point rounding.
    #[test]
    fn prop_linear_in_price() {
        for &code_chars in &[50_000usize, 200_000, 350_000, 700_000, 1_400_000] {
            for &selected in &[0usize, 1, 15, 30, 60] {
                for &mode in &["sequential", "parallel", "batch"] {
                    for &deep in &[false, true] {
                        let (_, dollars_base, _) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            false,
                            deep,
                            ProjectBackend::Api,
                            0,
                            false,
                        );
                        let (_, dollars_double, _) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            6.0,
                            30.0,
                            6.0,
                            30.0,
                            false,
                            deep,
                            ProjectBackend::Api,
                            0,
                            false,
                        );
                        // Doubling all prices must double the dollar figure.
                        let expected = dollars_base * 2.0;
                        let rel_err = if expected.abs() > f64::EPSILON {
                            ((dollars_double - expected) / expected).abs()
                        } else {
                            // Both are ~0 (e.g. zero prices); equality is the right check.
                            (dollars_double - expected).abs()
                        };
                        assert!(
                            rel_err < 1e-9,
                            "doubling prices must double dollars (relative error < 1e-9): \
                                 code_chars={code_chars} selected={selected} mode={mode} \
 deep={deep} \
                                 base={dollars_base:.10} doubled={dollars_double:.10} \
                                 expected={expected:.10} rel_err={rel_err:.2e}"
                        );
                    }
                }
            }
        }
    }

    /// Property 8 — INCREMENTAL IS A NO-OP TODAY: the `incremental` flag never changes the
    /// returned dollars for otherwise-identical inputs. The function binds the flag but does not
    /// use it in any computation (over-estimate by design; see fn doc).
    #[test]
    fn prop_incremental_is_noop() {
        for &code_chars in &[50_000usize, 200_000, 350_000, 700_000, 1_400_000] {
            for &selected in &[0usize, 1, 15, 30, 60] {
                for &mode in &["sequential", "parallel", "batch"] {
                    for &deep in &[false, true] {
                        let (toks_f, dollars_f, passes_f) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            false,
                            deep,
                            ProjectBackend::Api,
                            0,
                            false,
                        );
                        let (toks_i, dollars_i, passes_i) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            true,
                            deep,
                            ProjectBackend::Api,
                            0,
                            false,
                        );
                        assert_eq!(
                            dollars_f, dollars_i,
                            "incremental flag must not change dollars: \
                                 code_chars={code_chars} selected={selected} mode={mode} \
 deep={deep} \
                                 non_incremental={dollars_f:.10} incremental={dollars_i:.10}"
                        );
                        assert_eq!(toks_f, toks_i, "incremental must not change token count");
                        assert_eq!(passes_f, passes_i, "incremental must not change pass count");
                    }
                }
            }
        }
    }

    // The following three (from the scan UI) assert monotonicity at a distinct input point
    // (400k chars / 20 rules), complementing the cockpit cases above.

    #[test]
    fn estimate_cost_returns_passes_and_nonzero_dollars() {
        let (tokens, dollars, passes) = estimate_audit_cost(
            400_000,
            20,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(tokens > 0, "tokens estimated");
        assert!(dollars > 0.0, "dollars estimated");
        assert!(passes >= 1, "at least one pass");
    }

    #[test]
    fn estimate_cost_batch_mode_is_cheaper_than_parallel() {
        let (_, parallel, _) = estimate_audit_cost(
            400_000,
            20,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (_, batch, _) = estimate_audit_cost(
            400_000,
            20,
            "batch",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            batch < parallel,
            "batch (50% scan discount) must cost less; batch={batch} parallel={parallel}"
        );
    }

    #[test]
    fn estimate_cost_deep_tier_adds_cost() {
        let (_, without, _) = estimate_audit_cost(
            400_000,
            20,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (_, with_deep, _) = estimate_audit_cost(
            400_000,
            20,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            true,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            with_deep > without,
            "deep tier must increase the estimate; deep={with_deep} base={without}"
        );
    }

    // ── Backend-awareness (docs/design/2026-09-22_per-project-backend.md) ─────────────────
    //
    // The CLI backend spawns a fresh `claude` subprocess per call with no shared prompt
    // cache, so it can never get the API's write-once/read-cheap discount — every pass pays
    // the 1.25x cache-WRITE surcharge. These tests pin that behavior down.

    /// Even the simplest possible scan (0 rules, 1 chunk, 1 call either way) costs MORE on
    /// CLI than API: the lone call still pays CLI's per-call write surcharge, while a lone
    /// API call has no reuse to amortize and is priced at plain 1.0x. This isolates the
    /// backend effect from the multi-batch caching machinery entirely.
    #[test]
    fn backend_cli_costs_more_than_api_even_for_a_single_call() {
        let (_, dollars_cli, passes_cli) = estimate_audit_cost(
            350_000,
            0,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Cli,
            0,
            false,
        );
        let (_, dollars_api, passes_api) = estimate_audit_cost(
            350_000,
            0,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(
            passes_cli, passes_api,
            "same pass shape; only pricing differs"
        );
        assert!(
            dollars_cli > dollars_api,
            "CLI must cost more than API even for a single call (write surcharge, no reuse \
             to discount): cli={dollars_cli:.6} api={dollars_api:.6}"
        );
        assert!(
            dollars_cli > 0.0 && dollars_api > 0.0,
            "both estimates plausible/non-zero"
        );
    }

    /// With multiple rule-batches sharing one chunk's digest, the API backend gets a REAL
    /// caching discount (write once, read cheap for the rest) while CLI pays the write
    /// surcharge on every single batch. The CLI/API cost gap must be substantially larger
    /// here than in the single-call case above — this is "the single biggest lever" the
    /// backend-aware fix is meant to capture.
    #[test]
    fn backend_cli_meaningfully_more_expensive_with_multiple_batches() {
        // 350k chars = 1 chunk, 30 rules -> 2 batches.
        let (_, dollars_cli, passes_cli) = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Cli,
            0,
            false,
        );
        let (_, dollars_api, passes_api) = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(passes_cli, passes_api);
        assert!(
            dollars_cli > dollars_api,
            "cli={dollars_cli:.6} api={dollars_api:.6}"
        );
        // The gap should be MEANINGFUL (not a rounding artifact) — require at least 30% more
        // expensive on CLI for a scan with real multi-batch caching to give up.
        let ratio = dollars_cli / dollars_api;
        assert!(
            ratio > 1.3,
            "CLI should be meaningfully (>=30%) pricier than API when there's real caching \
             upside for API to capture: ratio={ratio:.3}"
        );
    }

    /// Property — CLI IS NEVER CHEAPER THAN API: across a sweep of shapes, the CLI estimate
    /// is always >= the API estimate for identical inputs (equality only possible in
    /// degenerate all-zero-price cases). CLI never benefits from cross-call cache reuse, so
    /// it can never be pricing something MORE cheaply than a model that sometimes can.
    #[test]
    fn prop_cli_never_cheaper_than_api() {
        for &code_chars in &[50_000usize, 200_000, 350_000, 700_000, 1_400_000] {
            for &selected in &[0usize, 1, 15, 30, 60, 96] {
                for &mode in &["sequential", "parallel", "batch"] {
                    for &multi_option in &[0usize, 5, 20] {
                        let (_, dollars_cli, _) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            false,
                            false,
                            ProjectBackend::Cli,
                            multi_option.min(selected),
                            false,
                        );
                        let (_, dollars_api, _) = estimate_audit_cost(
                            code_chars,
                            selected,
                            mode,
                            3.0,
                            15.0,
                            3.0,
                            15.0,
                            false,
                            false,
                            ProjectBackend::Api,
                            multi_option.min(selected),
                            false,
                        );
                        assert!(
                            dollars_cli >= dollars_api,
                            "CLI must never be cheaper than API: code_chars={code_chars} \
                             selected={selected} mode={mode} multi_option={multi_option} \
                             cli={dollars_cli:.6} api={dollars_api:.6}"
                        );
                    }
                }
            }
        }
    }

    // ── Recommendation pass (docs/design/2026-09-22_audit-integrated-alternatives.md) ─────

    /// Selecting at least one multi-option rule adds exactly ONE extra priced pass (the
    /// dedicated recommendation call) and increases the dollar estimate, vs. an otherwise
    /// identical run with no multi-option rules selected.
    #[test]
    fn recommendation_pass_adds_one_call_and_increases_cost() {
        let (_, dollars_none, passes_none) = estimate_audit_cost(
            200_000,
            15,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        let (_, dollars_some, passes_some) = estimate_audit_cost(
            200_000,
            15,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            5,
            false,
        );
        assert_eq!(
            passes_some,
            passes_none + 1,
            "one multi-option rule or a hundred: still exactly ONE dedicated recommendation \
             call (never batched)"
        );
        assert!(
            dollars_some > dollars_none,
            "adding multi-option rules must increase the estimate: \
             none={dollars_none:.6} some={dollars_some:.6}"
        );
    }

    /// Regardless of HOW MANY multi-option rules are selected, the recommendation pass is
    /// still exactly one call (it covers every rule's options in a single dedicated
    /// prompt) — but the dollar cost keeps growing with the rule count (bigger prompt,
    /// more per-rule recommendations to emit). This is the "multi-option-rule-heavy input
    /// costs more than the old formula" requirement: the OLD formula had no notion of
    /// multi-option rules at all, so this whole axis of cost was invisible to it.
    #[test]
    fn prop_recommendation_cost_grows_with_multi_option_rule_count_but_stays_one_call() {
        let counts: &[usize] = &[0, 1, 5, 15, 30];
        let mut prev_dollars = 0.0f64;
        for &multi_option in counts {
            let (_, dollars, passes) = estimate_audit_cost(
                200_000,
                30,
                "parallel",
                3.0,
                15.0,
                3.0,
                15.0,
                false,
                false,
                ProjectBackend::Api,
                multi_option,
                false,
            );
            let expected_extra_pass = if multi_option > 0 { 1 } else { 0 };
            let (_, _, passes_baseline) = estimate_audit_cost(
                200_000,
                30,
                "parallel",
                3.0,
                15.0,
                3.0,
                15.0,
                false,
                false,
                ProjectBackend::Api,
                0,
                false,
            );
            assert_eq!(
                passes,
                passes_baseline + expected_extra_pass,
                "multi_option={multi_option} must add at most one pass"
            );
            assert!(
                dollars >= prev_dollars,
                "dollars must be non-decreasing in multi_option_selected: \
                 multi_option={multi_option} prev={prev_dollars:.6} got={dollars:.6}"
            );
            prev_dollars = dollars;
        }
        // And strictly more expensive end-to-end (30 multi-option rules vs. none).
        let (_, dollars_max, _) = estimate_audit_cost(
            200_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            30,
            false,
        );
        let (_, dollars_zero, _) = estimate_audit_cost(
            200_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert!(
            dollars_max > dollars_zero,
            "a multi-option-rule-heavy input costs strictly more"
        );
    }

    // ── Resolution round (`ai_audit.rs`'s "Resolution round") ──────────────────────────────

    /// The resolution round fires whenever ANY rule is selected (there is something to
    /// defer/resolve), adding exactly `batches` extra priced passes — the same rule-batch
    /// count as the main scan, since the round re-runs the FULL selected rule set. Selecting
    /// zero rules must NOT add a resolution round (nothing to resolve).
    #[test]
    fn resolution_round_adds_batches_worth_of_passes_when_rules_are_selected() {
        // 45 rules -> ceil(45/15) = 3 batches; 350k chars = 1 chunk.
        let (_, _, passes) = estimate_audit_cost(
            350_000,
            45,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        // main = chunks(1) * batches(3) = 3; resolution = batches(3); rec = 0. Total = 6.
        assert_eq!(
            passes, 6,
            "3 main + 3 resolution passes for 45 rules (3 rule-batches)"
        );

        // Zero rules: no resolution round (nothing selected to defer/resolve).
        let (_, _, passes_zero) = estimate_audit_cost(
            350_000,
            0,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        );
        assert_eq!(passes_zero, 1, "0 rules: 1 main pass, no resolution round");
    }

    /// The resolution round measurably increases the dollar estimate vs. a (hypothetical)
    /// formula that didn't price it — i.e. it isn't free. We can't directly instantiate "the
    /// old formula" anymore, but we CAN show that scaling the rule count up (which scales the
    /// resolution round's pass count 1:1 with the main scan's rule-batches) increases cost
    /// faster than scaling would if only the main scan's `selected.div_ceil(15)` batches term
    /// applied — i.e. cost includes a real, separate contribution from resolution.
    #[test]
    fn resolution_round_is_priced_not_free() {
        let with_prices = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        )
        .1;
        // A run with the SAME shape but $0 audit/calib prices must be $0 regardless of the
        // resolution round (sanity: pricing is still price-gated, not a hidden flat fee).
        let zero_priced = estimate_audit_cost(
            350_000,
            30,
            "parallel",
            0.0,
            0.0,
            0.0,
            0.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            false,
        )
        .1;
        assert!(with_prices > 0.0);
        assert_eq!(
            zero_priced, 0.0,
            "zero prices still yield $0 even with the resolution round priced in"
        );
    }

    // ── Faktura-shaped regression (the motivating real-world bug) ──────────────────────────
    //
    // A real CLI-backed audit of a ~38-file / ~110k-token / 96-rule repo priced ~$0.88 by the
    // old backend-blind formula but actually billed ~$3.07 (~3.5x low), almost entirely
    // because the old formula assumed API-style write-once/read-cheap caching regardless of
    // backend. Exactness is impossible (model output volume varies by codebase), but the
    // fixed estimator must land in the same ballpark, not still be ~3.5x off.
    const FAKTURA_ACTUAL_USD: f64 = 3.07;
    const FAKTURA_CODE_CHARS: usize = 110_000 * 4; // ~110k tokens of code, 4 chars/token
    const FAKTURA_SELECTED_RULES: usize = 96;
    const FAKTURA_MULTI_OPTION_RULES: usize = 20;

    /// The CLI-backed estimate for a faktura-shaped run must no longer be ~3.5x UNDER the
    /// real bill — it must land within ~2x of it (in EITHER direction; exactness is
    /// impossible since the estimator still doesn't model per-rule domain routing, a
    /// pre-existing and separately-tracked limitation — see `scan_routing.rs`).
    #[test]
    fn faktura_shaped_cli_estimate_no_longer_3x_under() {
        // The bill is of a run before stage 1 was one call per site, so the regression pins the
        // scan side: calibration is left unpriced here and is tested on its own.
        let (_, dollars, _passes) = estimate_audit_cost(
            FAKTURA_CODE_CHARS,
            FAKTURA_SELECTED_RULES,
            "parallel",
            3.0,
            15.0,
            0.0,
            0.0,
            false,
            false,
            ProjectBackend::Cli,
            FAKTURA_MULTI_OPTION_RULES,
            false,
        );
        let ratio = dollars / FAKTURA_ACTUAL_USD;
        // The OLD (backend-blind) formula for this shape was ~3.5x UNDER (ratio ~0.29). The
        // fixed formula must be dramatically closer to 1.0 — allow up to ~2x in EITHER
        // direction as the "exactness is impossible" tolerance the task calls out.
        assert!(
            ratio > 0.5 && ratio < 2.0,
            "faktura-shaped CLI estimate must land within ~2x of the real ${FAKTURA_ACTUAL_USD} \
             bill (was ~3.5x UNDER before this fix): dollars={dollars:.4} ratio={ratio:.3}"
        );
        // It must specifically no longer be UNDER by anything close to the old ~3.5x factor.
        assert!(
            ratio > 1.0 / 3.5 * 2.0,
            "must have closed most of the old ~3.5x gap, not just nudged it: ratio={ratio:.3}"
        );
    }

    /// For the identical faktura-shaped input, the API/batch backend's estimate must be
    /// LOWER than the CLI backend's — the API backend gets real cross-call cache reuse that
    /// CLI structurally cannot.
    #[test]
    fn faktura_shaped_api_estimate_is_lower_than_cli() {
        let (_, dollars_cli, _) = estimate_audit_cost(
            FAKTURA_CODE_CHARS,
            FAKTURA_SELECTED_RULES,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Cli,
            FAKTURA_MULTI_OPTION_RULES,
            false,
        );
        let (_, dollars_api, _) = estimate_audit_cost(
            FAKTURA_CODE_CHARS,
            FAKTURA_SELECTED_RULES,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            FAKTURA_MULTI_OPTION_RULES,
            false,
        );
        assert!(
            dollars_api < dollars_cli,
            "API backend must estimate lower than CLI for the same faktura-shaped scan: \
             api={dollars_api:.4} cli={dollars_cli:.4}"
        );
        // The API estimate should also be a PLAUSIBLE figure (not degenerate/zero) and in a
        // sane neighborhood of the real bill.
        assert!(dollars_api > 0.5 && dollars_api < FAKTURA_ACTUAL_USD * 2.0);
    }

    // ── rank 4 (`terse_output`): the detail-regeneration term ───────────────────────────

    /// `estimate_audit_cost` with the regeneration switch as given; everything else fixed at a
    /// small API/batch scan: no code, 15 rules, so exactly one scan pass, no multi-option rules.
    fn terse_estimate(mode: &str, terse_output: bool) -> (u64, f64, usize) {
        estimate_audit_cost(
            0,
            15,
            mode,
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            terse_output,
        )
    }

    /// With the switch on the estimate includes a regeneration term, and it is exactly the term
    /// [`regeneration_expected`] computes for the findings the scan's output implies (the usual
    /// run; the ceiling is carried beside it), priced at the audit model with NO batch discount
    /// (the stage is real time).
    #[test]
    fn terse_output_on_adds_the_regeneration_term_and_off_leaves_it_out() {
        for mode in ["parallel", "batch"] {
            let (tokens_off, dollars_off, passes_off) = terse_estimate(mode, false);
            let (tokens_on, dollars_on, passes_on) = terse_estimate(mode, true);
            // One pass, no code: the scan writes OUT_TOKENS_PER_PASS (2_600) tokens of findings.
            let regen = regeneration_expected(2_600.0);
            assert!(regen.findings >= 1.0 && regen.calls >= 1, "{regen:?}");
            assert_eq!(passes_on, passes_off + regen.calls, "{mode}");
            let added = tokens_on as i64 - tokens_off as i64;
            let term = (regen.input_tokens + regen.output_tokens) as i64;
            assert!(
                (added - term).abs() <= 1,
                "{mode}: the added tokens ({added}) are the regeneration term ({term})"
            );
            let expected = (regen.input_tokens * 3.0 + regen.output_tokens * 15.0) / 1_000_000.0;
            assert!(
                (dollars_on - dollars_off - expected).abs() < 1e-9,
                "{mode}: on {dollars_on} off {dollars_off} term {expected}"
            );
        }
    }

    /// The term is a true upper bound by the regeneration stage's own limits: every round on every
    /// finding, the second try as well, and each call priced at the `max_tokens` it is sent with.
    #[test]
    fn the_regeneration_term_is_an_upper_bound_by_the_stages_own_limits() {
        // The worst case in calls is n/10 + n/5 + n for the three rounds, and n more for the
        // end-of-run second try.
        for scan_out in [0.0, 300.0, 2_600.0, 50_000.0, 5_000_000.0] {
            let r = regeneration_estimate(scan_out);
            let n = r.findings as usize;
            let expected_calls =
                n.div_ceil(REGEN_BATCH_SIZE) + n.div_ceil(REGEN_BATCH_SIZE.div_ceil(2)) + n + n;
            assert_eq!(r.calls, expected_calls, "{n} findings");
            // No call can produce more than its own request cap, so the output is bounded by it.
            assert!(
                r.output_tokens
                    >= r.findings * f64::from(REGEN_TOKENS_PER_FINDING) * REGEN_ROUNDS as f64,
                "never below the old per-finding figure"
            );
        }
        // 86 findings (the size of a real run), exactly, each call at twice its text budget plus
        // the 4,000-token thinking allowance of the stage's medium effort: round 1 is 8 full
        // calls of 10 findings (13,000 tokens each) and one of 6 (9,400); round 2 is 17 calls of
        // 5 (8,500) and one of 1 (4,900); rounds 3 and 4 are 86 single-finding calls each
        // (4,900).
        let r = regeneration_estimate(86.0 * REGEN_SCAN_TOKENS_PER_FINDING);
        assert_eq!(r.findings, 86.0);
        assert_eq!(r.calls, 9 + 18 + 86 + 86);
        assert_eq!(
            r.output_tokens,
            f64::from(8 * 13_000 + 9_400 + 17 * 8_500 + 4_900 + 2 * 86 * 4_900)
        );
        let none = regeneration_estimate(0.0);
        assert_eq!(
            (none.calls, none.input_tokens, none.output_tokens),
            (0, 0.0, 0.0)
        );
        // More scan output never means a smaller term.
        assert!(
            regeneration_estimate(50_000.0).output_tokens
                >= regeneration_estimate(2_600.0).output_tokens
        );
    }

    /// The request size the estimate prices is the one the stage sends: the per-finding text
    /// budget plus the detail stage's (medium effort) thinking allowance of 4,000 tokens.
    #[test]
    fn a_regeneration_call_is_priced_at_the_max_tokens_it_is_sent_with() {
        assert_eq!(thinking_allowance_tokens(DETAIL_EFFORT), 4_000);
        assert_eq!(
            regen_call_max_tokens(1),
            2 * REGEN_TOKENS_PER_FINDING + 4_000
        );
        assert_eq!(
            regen_call_max_tokens(5),
            2 * 5 * REGEN_TOKENS_PER_FINDING + 4_000
        );
        assert_eq!(
            regen_call_max_tokens(REGEN_BATCH_SIZE),
            2 * REGEN_BATCH_SIZE as u32 * REGEN_TOKENS_PER_FINDING + 4_000
        );
        assert!(regen_call_max_tokens(1) >= AGGREGATE_MAX_TOKENS_FLOOR);
        assert_eq!(regen_round_batch_size(0), REGEN_BATCH_SIZE);
        assert_eq!(regen_round_batch_size(1), REGEN_BATCH_SIZE.div_ceil(2));
        assert_eq!(regen_round_batch_size(2), 1);
    }

    /// The thinking allowance per effort is the measured one, an unknown effort gets the largest,
    /// and a cap never leaves the floor and ceiling.
    #[test]
    fn the_thinking_allowance_follows_the_effort_and_the_cap_stays_within_its_bounds() {
        assert_eq!(thinking_allowance_tokens("low"), 2_000);
        assert_eq!(thinking_allowance_tokens("medium"), 4_000);
        assert_eq!(thinking_allowance_tokens("high"), 12_000);
        assert_eq!(thinking_allowance_tokens("xhigh"), 12_000);
        assert_eq!(output_cap_tokens(0, "low"), AGGREGATE_MAX_TOKENS_FLOOR);
        assert_eq!(output_cap_tokens(9_600, "high"), 31_200);
        assert_eq!(
            output_cap_tokens(u32::MAX, "high"),
            AGGREGATE_MAX_TOKENS_CEILING
        );
        // The stages' efforts: the scan keeps high, the fix stage runs at low.
        assert_eq!(SCAN_EFFORT, "high");
        assert_eq!(
            (DETAIL_EFFORT, CALIBRATION_EFFORT, ALTERNATIVES_EFFORT),
            ("medium", "medium", "medium")
        );
        assert_eq!(FIX_EFFORT, "low");
    }
    /// Two figures, not one: the expected cost (the usual run, where every finding comes back in
    /// the first round, priced at the per-finding budget) is what the operator reads and what the
    /// spend-limit gate refuses on; the ceiling (every round on every finding at the request cap)
    /// is a warning. With `terse_output` off there is no regeneration and the two are equal.
    #[test]
    fn the_estimate_is_the_expected_cost_and_the_ceiling_is_carried_beside_it() {
        let scan_out = 86.0 * REGEN_SCAN_TOKENS_PER_FINDING;
        let expected = regeneration_expected(scan_out);
        assert_eq!(expected.findings, 86.0);
        assert_eq!(expected.calls, 86usize.div_ceil(REGEN_BATCH_SIZE));
        assert_eq!(
            expected.output_tokens,
            86.0 * f64::from(REGEN_TOKENS_PER_FINDING)
        );
        assert_eq!(
            expected.input_tokens,
            86.0 * REGEN_INPUT_TOKENS_PER_FINDING
                + expected.calls as f64 * REGEN_SYSTEM_PROMPT_TOKENS
        );
        let ceiling = regeneration_estimate(scan_out);
        assert!(ceiling.output_tokens > 5.0 * expected.output_tokens);
        assert!(ceiling.calls > expected.calls);

        let bounds = |terse: bool| {
            estimate_audit_cost_bounds(
                400_000,
                30,
                "parallel",
                3.0,
                15.0,
                3.0,
                15.0,
                false,
                false,
                ProjectBackend::Api,
                0,
                terse,
            )
        };
        let on = bounds(true);
        assert!(on.ceiling_usd > on.expected.1, "{on:?}");
        let off = bounds(false);
        assert_eq!(off.ceiling_usd, off.expected.1, "{off:?}");
        // The one-figure estimator is the expected cost, never the ceiling.
        let (tokens, dollars, passes) = estimate_audit_cost(
            400_000,
            30,
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            0,
            true,
        );
        assert_eq!((tokens, dollars, passes), on.expected);
        assert!(
            dollars > off.expected.1,
            "terse_output still adds its stage"
        );
        // The multi-repo estimate carries the ceiling too.
        let by_repo = estimate_audit_cost_by_repo(
            &[RepoEstimateInput {
                repo: "acme/api".into(),
                code_chars: 400_000,
                selected: 30,
                multi_option_selected: 0,
            }],
            "parallel",
            3.0,
            15.0,
            3.0,
            15.0,
            false,
            false,
            ProjectBackend::Api,
            true,
        );
        assert_eq!(by_repo.dollars, on.expected.1);
        assert_eq!(by_repo.ceiling_usd, on.ceiling_usd);
        assert_eq!(by_repo.rows[0].ceiling_usd, on.ceiling_usd);
    }

    /// The scan stage's output budget per rule is measured, not guessed, and the estimator prices
    /// the scan's output from it: each further rule in the same batch adds exactly that many
    /// output tokens (only the audit model's output is priced here, per million tokens, so the
    /// dollar figure is the token figure).
    #[test]
    fn the_scan_output_estimate_follows_the_per_rule_budget() {
        let output_tokens = |rules: usize| {
            let (_, dollars, _) = estimate_audit_cost(
                0,
                rules,
                "parallel",
                0.0,
                1.0,
                0.0,
                0.0,
                false,
                false,
                ProjectBackend::Api,
                0,
                false,
            );
            dollars * 1_000_000.0
        };
        // Five and ten rules are both one rule batch, so the resolution term is the same.
        let extra = output_tokens(10) - output_tokens(5);
        assert!(
            (extra - 5.0 * f64::from(SCAN_OUTPUT_TOKENS_PER_RULE)).abs() < 1e-6,
            "five more rules priced at {extra} output tokens"
        );
    }

    /// The alternatives stage's output is priced from the same per-rule budget the server sizes
    /// its request cap from: each further multi-option rule adds exactly that many output tokens.
    #[test]
    fn the_alternatives_output_estimate_follows_the_per_rule_budget() {
        let output_tokens = |multi: usize| {
            let (_, dollars, _) = estimate_audit_cost(
                0,
                0,
                "parallel",
                0.0,
                1.0,
                0.0,
                0.0,
                false,
                false,
                ProjectBackend::Api,
                multi,
                false,
            );
            dollars * 1_000_000.0
        };
        let extra = output_tokens(10) - output_tokens(5);
        assert!(
            (extra - 5.0 * f64::from(ALTERNATIVES_OUTPUT_TOKENS_PER_RULE)).abs() < 1e-6,
            "five more multi-option rules priced at {extra} output tokens"
        );
        const {
            assert!(ALTERNATIVES_OUTPUT_TOKENS_PER_RULE >= 456);
        }
    }

    /// The budget covers what the smoke run measured: 190323 scan output tokens over 20 answered
    /// rule batches of at most 15 rules is 9516 per batch, 634 per rule. A full batch must not be
    /// capped below that, and the cap must never be lower than the flat 8192 it replaces.
    #[test]
    fn the_per_rule_scan_budget_covers_the_measured_batch() {
        const {
            assert!(SCAN_OUTPUT_TOKENS_PER_RULE >= 634);
            assert!(SCAN_OUTPUT_TOKENS_PER_RULE * 15 >= 9_516);
            assert!(SCAN_MAX_TOKENS_FLOOR == 8_192);
        }
    }

    // ── The run estimate (retry fixes F2, P9) ────────────────────────────────────────────

    /// `supabase-portal-fixture`: 26,544 characters of code in 36 files, 152 rules selected (34
    /// with alternatives), one chunk, four routing groups. The two recorded runs of it (every
    /// efficiency switch on, real time, API backend): Haiku 5.5 spent $0.414 and Sonnet 5.5
    /// $1.543. Prices per million tokens: Sonnet 5.5 $2 / $10, Haiku 5.5 $0.10 / $0.50, Haiku 4.5
    /// (the clone judge) $1 / $5.
    fn fixture() -> RunRepoInput {
        RunRepoInput {
            repo: "supabase-portal-fixture".into(),
            code_chars: 26_544,
            files: 0,
            selected: 152,
            multi_option_selected: 34,
            routing_groups: 4,
        }
    }

    const SONNET: PricedModel<'static> = PricedModel {
        id: "claude-sonnet-5-5",
        price_in: 2.0,
        price_out: 10.0,
    };
    const HAIKU: PricedModel<'static> = PricedModel {
        id: "claude-haiku-5-5",
        price_in: 0.10,
        price_out: 0.50,
    };
    const JUDGE: PricedModel<'static> = PricedModel {
        id: "claude-haiku-4-5-20251001",
        price_in: 1.0,
        price_out: 5.0,
    };

    fn flags() -> RunFlags {
        RunFlags {
            deep: false,
            backend: ProjectBackend::Api,
            terse_output: true,
            efforts: RunEfforts::default(),
        }
    }

    // ── Stage 2 is one call per rule ───────────────────────────────────────────────────────

    #[test]
    fn group_review_is_priced_as_one_call_per_rule_group() {
        let api = ProjectBackend::Api;
        let none = group_review_estimate(0.0, 152, api);
        assert_eq!(
            (none.calls, none.input_tokens, none.output_tokens),
            (0, 0.0, 0.0)
        );
        // 78 sites over 152 rules land in about 69 rules on the curve; each carries the
        // system prompt and its overhead, and the reply's fixed part.
        let e = group_review_estimate(78.0, 152, api);
        assert_eq!(e.calls, 69);
        let expected_in = 69.0 * (GROUP_REVIEW_SYSTEM_TOKENS + GROUP_REVIEW_CALL_OVERHEAD_TOKENS)
            + 78.0 * GROUP_REVIEW_INPUT_TOKENS_PER_SITE;
        assert!((e.input_tokens - expected_in).abs() < 1e-6, "{e:?}");
        let expected_out =
            69.0 * GROUP_REVIEW_OUTPUT_TOKENS_PER_CALL + 78.0 * GROUP_REVIEW_OUTPUT_TOKENS_PER_SITE;
        assert!((e.output_tokens - expected_out).abs() < 1e-6, "{e:?}");
        // A single site is still one call.
        assert_eq!(group_review_estimate(1.0, 152, api).calls, 1);
        // A group is one rule: there are never more calls than rules.
        assert_eq!(group_review_estimate(3_000.0, 152, api).calls, 152);
        // And a group over 150 sites is read in more than one call.
        assert_eq!(group_review_estimate(3_000.0, 5, api).calls, 20);
        // On the CLI the system prompt is written once and read by the other 68 calls; each call
        // writes its rule text and the CLI's framing (1,180 tokens in the four runs fitted to,
        // where the 2,100 it was thought to write was 80 percent over) and its site lines, at
        // twice the price.
        let cli = group_review_estimate(78.0, 152, ProjectBackend::Cli);
        let own = 69.0 * RUN_FIT.group_review_cli_tokens_per_call
            + 78.0 * GROUP_REVIEW_INPUT_TOKENS_PER_SITE;
        let want_cli = own * CLI_CACHE_WRITE_MULT
            + GROUP_REVIEW_SYSTEM_TOKENS * CLI_CACHE_WRITE_MULT
            + GROUP_REVIEW_SYSTEM_TOKENS * 0.10 * 68.0;
        assert!((cli.input_tokens - want_cli).abs() < 1e-6, "{cli:?}");
    }

    #[test]
    fn the_run_estimate_prices_stage_2_at_its_own_model_and_leaves_it_out_when_unpriced() {
        let sites = estimated_sites(&fixture(), "parallel", ProjectBackend::Api);
        let free = PricedModel {
            id: "unmeasured-model",
            price_in: 0.0,
            price_out: 0.0,
        };
        let fable = PricedModel {
            id: "unmeasured-model",
            price_in: 10.0,
            price_out: 50.0,
        };
        let models = |group_review| RunModels {
            scan: free,
            calibration: free,
            group_review,
            rule_fit: None,
            duplicate_check: None,
            fix: None,
            clone_judge: None,
        };
        let without = estimate_run_cost_bounds(&fixture(), "parallel", &models(None), flags());
        let with = estimate_run_cost_bounds(&fixture(), "parallel", &models(Some(fable)), flags());
        let e = group_review_estimate(sites as f64, fixture().selected, ProjectBackend::Api);
        let dollars = with.expected.1 - without.expected.1;
        let want = (e.input_tokens * 10.0 + e.output_tokens * 50.0) / 1_000_000.0;
        assert!(want > 0.0, "{e:?}");
        assert!((dollars - want).abs() < 1e-6, "{dollars} vs {want}");
        assert_eq!(
            with.expected.2,
            without.expected.2 + e.calls,
            "one call per rule"
        );
        // The ceiling carries it too.
        assert!(with.ceiling_usd > without.ceiling_usd);
    }

    // ── Stage 1 is one call per site ───────────────────────────────────────────────────────

    #[test]
    fn calibration_is_priced_as_one_call_per_site_with_a_cached_system_prefix() {
        let api = calibration_estimate(100.0, ProjectBackend::Api);
        assert_eq!(api.calls, 100, "one call per site");
        assert_eq!(
            api.output_tokens,
            100.0 * CALIBRATION_OUTPUT_TOKENS_PER_SITE
        );
        // The prefix is written once and read 99 times; each site adds its own text.
        let expected_api = 100.0 * CALIBRATION_SITE_INPUT_TOKENS
            + CALIBRATION_PREFIX_TOKENS * 1.25
            + CALIBRATION_PREFIX_TOKENS * 0.10 * 99.0;
        assert!((api.input_tokens - expected_api).abs() < 1e-6, "{api:?}");
        // On the CLI the shared prefix is written once (at the one-hour write price) and read 99
        // times, as on the API; each call also writes its own site text and the CLI's overhead,
        // at the write price.
        let cli = calibration_estimate(100.0, ProjectBackend::Cli);
        let expected_cli = 100.0
            * ((CALIBRATION_SITE_INPUT_TOKENS + CLI_CALL_OVERHEAD_TOKENS) * CLI_CACHE_WRITE_MULT)
            + CALIBRATION_PREFIX_TOKENS * CLI_CACHE_WRITE_MULT
            + CALIBRATION_PREFIX_TOKENS * 0.10 * 99.0;
        assert!((cli.input_tokens - expected_cli).abs() < 1e-6, "{cli:?}");
        assert!(cli.input_tokens > api.input_tokens);
        // No sites, no calls, no cost.
        let none = calibration_estimate(0.0, ProjectBackend::Api);
        assert_eq!(
            (none.calls, none.input_tokens, none.output_tokens),
            (0, 0.0, 0.0)
        );
        // Each further site adds its own text and a cached read of the prefix, not a batch.
        let one = calibration_estimate(1.0, ProjectBackend::Api);
        let ten = calibration_estimate(10.0, ProjectBackend::Api);
        let per_site = CALIBRATION_SITE_INPUT_TOKENS + CALIBRATION_PREFIX_TOKENS * 0.10;
        assert!((ten.input_tokens - one.input_tokens - 9.0 * per_site).abs() < 1e-6);
    }

    /// The run estimate prices the calibration of exactly the findings it assumes, one call each:
    /// with only the calibration model priced, the dollars are the calibration estimate of that
    /// many sites, and the calls include them.
    #[test]
    fn the_run_estimate_prices_one_calibration_call_per_estimated_site() {
        let sites = estimated_sites(&fixture(), "parallel", ProjectBackend::Api);
        assert!(sites > 10, "the fixture reports findings: {sites}");
        let free = PricedModel {
            id: "unmeasured-model",
            price_in: 0.0,
            price_out: 0.0,
        };
        let cal = PricedModel {
            id: "unmeasured-model",
            price_in: 1.0,
            price_out: 1.0,
        };
        let models = |calibration| RunModels {
            scan: free,
            calibration,
            group_review: None,
            rule_fit: None,
            duplicate_check: None,
            fix: None,
            clone_judge: None,
        };
        let with = estimate_run_cost_bounds(&fixture(), "parallel", &models(cal), flags());
        let without = estimate_run_cost_bounds(&fixture(), "parallel", &models(free), flags());
        let est = calibration_estimate(sites as f64, ProjectBackend::Api);
        let dollars = with.expected.1 - without.expected.1;
        assert!(
            (dollars * 1_000_000.0 - (est.input_tokens + est.output_tokens)).abs() < 1.0,
            "{dollars} vs {est:?}"
        );
        assert_eq!(
            with.expected.2, without.expected.2,
            "same calls whatever the price"
        );
        // The calls include one per site: a one-rule repo with nothing else switched on makes
        // one scan pass, one resolution pass and one stage 1 call per site.
        let small = RunRepoInput {
            repo: "small".into(),
            code_chars: 2_000,
            files: 0,
            selected: 1,
            multi_option_selected: 0,
            routing_groups: 1,
        };
        let no_regen = RunFlags {
            terse_output: false,
            ..flags()
        };
        let small_sites = estimated_sites(&small, "parallel", ProjectBackend::Api);
        assert!(small_sites > 0);
        let small_run = estimate_run_cost_bounds(&small, "parallel", &models(cal), no_regen);
        assert_eq!(small_run.expected.2, 2 + small_sites);
    }

    fn within(estimate: f64, actual: f64, share: f64) -> bool {
        (estimate - actual).abs() <= actual * share
    }

    /// The estimate lands within 25 percent of BOTH recorded actuals. The older estimate was 68
    /// percent low for Haiku ($0.13) and 69 percent high for Sonnet ($2.60): neither could be
    /// fixed by one constant, because the model decides how much a stage writes.
    #[test]
    fn the_estimate_for_the_fixture_lands_within_25_percent_of_both_recorded_runs() {
        let sonnet = estimate_run_cost_bounds(
            &fixture(),
            "parallel",
            &RunModels {
                scan: SONNET,
                calibration: SONNET,
                group_review: None,
                rule_fit: None,
                duplicate_check: None,
                fix: Some(HAIKU),
                clone_judge: Some(JUDGE),
            },
            flags(),
        );
        let haiku = estimate_run_cost_bounds(
            &fixture(),
            "parallel",
            &RunModels {
                scan: HAIKU,
                calibration: HAIKU,
                group_review: None,
                rule_fit: None,
                duplicate_check: None,
                fix: Some(HAIKU),
                clone_judge: Some(JUDGE),
            },
            flags(),
        );
        let (_, sonnet_usd, sonnet_calls) = sonnet.expected;
        let (_, haiku_usd, haiku_calls) = haiku.expected;
        eprintln!(
            "run estimate for the fixture: Sonnet 5.5 ${sonnet_usd:.3} ({sonnet_calls} calls, \
             ceiling ${:.2}) against $1.543 spent; Haiku 5.5 ${haiku_usd:.3} ({haiku_calls} calls, \
             ceiling ${:.2}) against $0.414 spent",
            sonnet.ceiling_usd, haiku.ceiling_usd
        );
        assert!(
            within(sonnet_usd, 1.543, 0.25),
            "Sonnet 5.5: estimated ${sonnet_usd:.3} against $1.543 spent"
        );
        assert!(
            within(haiku_usd, 0.414, 0.25),
            "Haiku 5.5: estimated ${haiku_usd:.3} against $0.414 spent"
        );
        // The ceiling is never below the expected figure.
        assert!(sonnet.ceiling_usd >= sonnet_usd);
        assert!(haiku.ceiling_usd >= haiku_usd);
        // The calls: the recorded Sonnet run made 119 (22 scan, 2 alternatives, 3 calibration,
        // 30 detail, 60 fix, 2 judge), most of them the repeats retry fixes F1 removed; a clean
        // run makes far fewer, and the estimate counts the stages, not the repeats.
        // One stage 1 call per site replaces the 3 calibration calls of the recorded run.
        let sites = estimated_sites(&fixture(), "parallel", ProjectBackend::Api);
        assert!(
            sonnet_calls > 30 && sonnet_calls < 119 - 3 + sites,
            "{sonnet_calls}"
        );
        assert!(haiku_calls > 30, "{haiku_calls}");
    }

    /// What the older estimate left out is now in it: the fix stage and the clone judge cost
    /// money, and so does each routing group's own rule batches.
    #[test]
    fn the_fix_stage_the_clone_judge_and_every_routing_group_are_priced() {
        let models = |fix, judge| RunModels {
            scan: SONNET,
            calibration: SONNET,
            group_review: None,
            rule_fit: None,
            duplicate_check: None,
            fix,
            clone_judge: judge,
        };
        let usd = |m: &RunModels<'_>, r: &RunRepoInput| {
            estimate_run_cost_bounds(r, "parallel", m, flags())
                .expected
                .1
        };
        let base = usd(&models(None, None), &fixture());
        let with_fix = usd(&models(Some(HAIKU), None), &fixture());
        let with_judge = usd(&models(None, Some(JUDGE)), &fixture());
        assert!(with_fix > base + 0.03, "fix: {base} -> {with_fix}");
        assert!(
            (with_judge - base - 0.009).abs() < 0.001,
            "judge: {base} -> {with_judge}"
        );
        // The fix stage is priced at the FIX model: the same stage on Sonnet costs far more.
        let fix_on_sonnet = usd(&models(Some(SONNET), None), &fixture());
        assert!(
            fix_on_sonnet > with_fix + 0.2,
            "{with_fix} vs {fix_on_sonnet}"
        );
        // Routing: four groups of a 152-rule selection make 12 passes, not 11 (each group's
        // last batch is partial), and the passes are priced.
        let unrouted = RunRepoInput {
            routing_groups: 1,
            ..fixture()
        };
        let routed = estimate_run_cost_bounds(&fixture(), "parallel", &models(None, None), flags());
        let plain = estimate_run_cost_bounds(&unrouted, "parallel", &models(None, None), flags());
        assert!(routed.expected.2 > plain.expected.2, "{routed:?} {plain:?}");
        assert!(routed.expected.1 > plain.expected.1);
        // A repo with no multi-option rules makes no alternatives call, so the digest is not
        // re-sent; with them it is, once per batch of 25 rules.
        let none = RunRepoInput {
            multi_option_selected: 0,
            ..fixture()
        };
        let one_batch = RunRepoInput {
            multi_option_selected: 25,
            ..fixture()
        };
        let two_batches = RunRepoInput {
            multi_option_selected: 26,
            ..fixture()
        };
        let m = models(None, None);
        let (a, b, c) = (usd(&m, &none), usd(&m, &one_batch), usd(&m, &two_batches));
        assert!(a < b && b < c, "{a} {b} {c}");
    }

    /// The model's scale: Sonnet 5.5 writes about a third of the constants, Haiku 5.5 at its
    /// forced `high` more than twice them, a model nobody has measured gets the constants as
    /// written. Both measured figures come from the recorded runs' stage telemetry.
    #[test]
    fn each_model_has_its_own_measured_output_scale() {
        assert_eq!(output_scale("claude-sonnet-5-5"), 0.35);
        assert_eq!(output_scale("claude-haiku-5-5"), 2.2);
        // Opus 5.5's calibration verdicts: 186 and 187 output tokens a site in the two complete
        // cli runs against the 150 the constant describes.
        assert_eq!(output_scale("claude-opus-5-5"), 1.25);
        assert_eq!(output_scale("anything-else"), 1.0);
        // Same prices, different model: the scale alone moves the estimate.
        let priced = |id: &'static str| PricedModel {
            id,
            price_in: 2.0,
            price_out: 10.0,
        };
        let usd = |id| {
            let m = priced(id);
            estimate_run_cost_bounds(
                &fixture(),
                "parallel",
                &RunModels {
                    scan: m,
                    calibration: m,
                    group_review: None,
                    rule_fit: None,
                    duplicate_check: None,
                    fix: None,
                    clone_judge: None,
                },
                flags(),
            )
            .expected
            .1
        };
        assert!(usd("claude-haiku-5-5") > usd("claude-opus-5-5"));
        assert!(usd("claude-opus-5-5") > usd("claude-sonnet-5-5"));
    }

    /// Batch mode halves the scan passes' price, the CLI
    /// backend pays the cache write on every call: the run estimate keeps all three behaviours
    /// of the older one.
    #[test]
    fn batch_and_the_cli_backend_still_move_the_estimate() {
        let m = RunModels {
            scan: SONNET,
            calibration: SONNET,
            group_review: None,
            rule_fit: None,
            duplicate_check: None,
            fix: None,
            clone_judge: None,
        };
        let usd =
            |mode: &str, f: RunFlags| estimate_run_cost_bounds(&fixture(), mode, &m, f).expected.1;
        assert!(usd("batch", flags()) < usd("parallel", flags()));
        let cli = RunFlags {
            backend: ProjectBackend::Cli,
            ..flags()
        };
        assert!(usd("parallel", cli) > usd("parallel", flags()));
        let deep = RunFlags {
            deep: true,
            ..flags()
        };
        assert!(usd("parallel", deep) > usd("parallel", flags()));
    }

    /// The cockpit shows the SAME estimate the command line prints, from the inputs the cockpit
    /// has: the fix stage at its default model when the model list prices it, each repo as one
    /// routing group (the cockpit has no file list to route) and no clone judge. For the fixture
    /// on Sonnet 5.5 the figure is within 25 percent of the recorded run; the older cockpit
    /// arithmetic said $2.60.
    #[test]
    fn the_cockpit_estimate_is_the_run_estimate_over_the_inputs_the_cockpit_has() {
        let unrouted = RunRepoInput {
            routing_groups: 1,
            ..fixture()
        };
        let shown = |fix| RunModels {
            scan: SONNET,
            calibration: SONNET,
            group_review: None,
            rule_fit: None,
            duplicate_check: None,
            fix,
            clone_judge: None,
        };
        let est = cockpit_run_estimate(
            std::slice::from_ref(&unrouted),
            "parallel",
            &shown(Some(HAIKU)),
            flags(),
        );
        let same = estimate_run_cost_by_repo(
            std::slice::from_ref(&unrouted),
            "parallel",
            &RunModels {
                scan: SONNET,
                calibration: SONNET,
                group_review: None,
                rule_fit: None,
                duplicate_check: None,
                fix: Some(HAIKU),
                clone_judge: None,
            },
            flags(),
        );
        assert_eq!(est.rows.len(), 1);
        assert!((est.dollars - same.dollars).abs() < 1e-9);
        assert_eq!(est.passes, same.passes);
        assert!(
            within(est.dollars, 1.543, 0.25),
            "cockpit: ${:.3} against $1.543 spent",
            est.dollars
        );
        // With no priced fix model the stage is left out, as the command line leaves it out.
        let bare = cockpit_run_estimate(
            std::slice::from_ref(&unrouted),
            "parallel",
            &shown(None),
            flags(),
        );
        assert!(bare.dollars < est.dollars);
    }

    /// A multi-repo run is the sum of its repos, as for the older estimate.
    #[test]
    fn a_multi_repo_run_estimate_is_the_sum_of_its_repos() {
        let m = RunModels {
            scan: SONNET,
            calibration: SONNET,
            group_review: None,
            rule_fit: None,
            duplicate_check: None,
            fix: Some(HAIKU),
            clone_judge: None,
        };
        let a = fixture();
        let b = RunRepoInput {
            repo: "acme/api".into(),
            code_chars: 400_000,
            files: 0,
            selected: 30,
            multi_option_selected: 0,
            routing_groups: 2,
        };
        let both = estimate_run_cost_by_repo(&[a.clone(), b.clone()], "parallel", &m, flags());
        let one = |r: &RunRepoInput| estimate_run_cost_bounds(r, "parallel", &m, flags());
        assert_eq!(both.rows.len(), 2);
        assert!((both.dollars - one(&a).expected.1 - one(&b).expected.1).abs() < 1e-9);
        assert!((both.ceiling_usd - one(&a).ceiling_usd - one(&b).ceiling_usd).abs() < 1e-9);
        // 400,000 characters is two chunks: more passes than one chunk of the same rules.
        assert!(one(&b).expected.2 > 2 * 2);
    }
    // ── The faktura accuracy run: the estimate against what the run modeled ────────────────

    const FABLE: PricedModel<'static> = PricedModel {
        id: "claude-fable-5-1",
        price_in: 10.0,
        price_out: 50.0,
    };
    const OPUS: PricedModel<'static> = PricedModel {
        id: "claude-opus-5-5",
        price_in: 4.0,
        price_out: 20.0,
    };

    /// faktura on the CLI backend (cli run 20261105T205200Z-39d435): 25,871 characters of code,
    /// 152 rules (34 with alternatives) in 4 routing groups; audit Sonnet 5.5, stage 1 Opus 5.5,
    /// stage 2 Fable 5.1, fix Haiku 5.5. The pre-flight said about $4.53 over 168 calls and the
    /// run modeled $40.77 over 249: scan $2.13 (22 calls), stage 1 $10.79 (116), alternatives
    /// $0.46 (2), detail $1.09 (13), fix $2.68 (6), stage 2 $23.62 (90). The CALLS of this run
    /// are still the measure of how many calls the estimate counts; its DOLLARS are not the
    /// measure of what a run costs now (the calls of that engine wrote about 11,000 tokens each
    /// for stage 1 where today's write about 2,000: see `CLI_CALL_OVERHEAD_TOKENS` and
    /// `saved_runs_tests`), so the dollar checks of this run moved there.
    fn faktura() -> RunRepoInput {
        RunRepoInput {
            repo: "faktura".into(),
            code_chars: 25_871,
            files: 0,
            selected: 152,
            multi_option_selected: 34,
            routing_groups: 4,
        }
    }

    fn cli_flags() -> RunFlags {
        RunFlags {
            deep: false,
            backend: ProjectBackend::Cli,
            terse_output: true,
            efforts: RunEfforts::default(),
        }
    }

    const FAKTURA_MODELED_CALLS: f64 = 249.0;

    #[test]
    fn the_faktura_estimate_counts_about_the_calls_the_run_made() {
        let models = RunModels {
            scan: SONNET,
            calibration: OPUS,
            group_review: Some(FABLE),
            rule_fit: None,
            duplicate_check: None,
            fix: Some(HAIKU),
            clone_judge: None,
        };
        let bounds = estimate_run_cost_bounds(&faktura(), "parallel", &models, cli_flags());
        let (_, dollars, calls) = bounds.expected;
        assert!(
            (FAKTURA_MODELED_CALLS * 0.8..=FAKTURA_MODELED_CALLS * 1.2).contains(&(calls as f64)),
            "estimated {calls} calls against {FAKTURA_MODELED_CALLS} modeled"
        );
        // The ceiling carries stage 2 as well, so it is never under the expected figure.
        assert!(bounds.ceiling_usd >= dollars);
        let without = RunModels {
            group_review: None,
            ..models
        };
        let lacking = estimate_run_cost_bounds(&faktura(), "parallel", &without, cli_flags());
        // Stage 2 is about $8.60 of this run's estimate now (it was $23 when its calls wrote
        // 10,000 tokens each).
        assert!(
            bounds.ceiling_usd - lacking.ceiling_usd > 5.0,
            "stage 2 is in the ceiling: {} vs {}",
            bounds.ceiling_usd,
            lacking.ceiling_usd
        );
    }

    #[test]
    fn the_faktura_sites_and_rule_groups_are_near_what_the_run_found() {
        let sites = estimated_sites(&faktura(), "parallel", ProjectBackend::Cli) as f64;
        assert!(
            (100.0..=130.0).contains(&sites),
            "116 sites were found: {sites}"
        );
        let gr = group_review_estimate(sites, faktura().selected, ProjectBackend::Cli);
        assert!(
            (70..=110).contains(&gr.calls),
            "90 rules were read: {}",
            gr.calls
        );
    }
    // ── Stage 2 groups follow a saturating curve, not a fixed number of sites to a group ────

    /// What the ledgers of the saved runs say: the sites stage 1 calibrated, the rules in play,
    /// and the rules stage 2 read (`escalation.rules_reviewed + rules_failed`). The runs are
    /// the faktura cli run the constant was fitted to and the four accuracy-round runs. The rules
    /// selected are not stored in a ledger, so the rules that ran less the nine that run outside
    /// the library stand in (faktura: 161 ran, 152 selected).
    const GROUP_REVIEW_RUNS: [(&str, f64, usize, usize); 5] = [
        ("faktura cli run", 116.0, 152, 90),
        ("faktura accuracy run", 116.0, 152, 85),
        ("lumen accuracy run", 162.0, 157, 91),
        ("supabase portal accuracy run", 102.0, 153, 76),
        ("tutorly accuracy run", 154.0, 157, 93),
    ];

    /// The curve the estimate is made from: a site lands in one of the rules, so the groups that
    /// get a site are `rules * (1 - exp(-sites / (k * rules)))`, and never more than the sites.
    fn curve_groups(sites: f64, rules: usize) -> f64 {
        let rules = rules.max(1) as f64;
        (rules * (1.0 - (-sites / (GROUP_REVIEW_SATURATION_K * rules)).exp())).min(sites)
    }

    #[test]
    fn stage_2_groups_follow_the_saturating_curve() {
        for (sites, rules) in [
            (1.0, 152usize),
            (30.0, 152),
            (78.0, 152),
            (200.0, 152),
            (3_000.0, 152),
            (80.0, 20),
        ] {
            let e = group_review_estimate(sites, rules, ProjectBackend::Api);
            let want = curve_groups(sites, rules).ceil().max(1.0) as usize;
            let want = want.max((sites / GROUP_REVIEW_MAX_CHUNK_SITES).ceil() as usize);
            assert_eq!(e.calls, want, "{sites} sites over {rules} rules");
        }
    }

    /// The estimate never falls under what a saved run did, and stays within a quarter over it:
    /// the quote errs high, and by little.
    #[test]
    fn stage_2_calls_err_high_on_every_saved_run_by_less_than_a_quarter() {
        for (name, sites, rules, actual) in GROUP_REVIEW_RUNS {
            let calls = group_review_estimate(sites, rules, ProjectBackend::Cli).calls;
            assert!(
                calls >= actual,
                "{name}: quoted {calls} calls, the run made {actual}"
            );
            assert!(
                (calls as f64) <= actual as f64 * 1.25,
                "{name}: quoted {calls} calls, the run made {actual}"
            );
        }
    }

    /// A mid-size repo has more sites than the constant's 1.3 to a group puts in every rule, so the
    /// constant quoted the full rule count whatever fired (2x to 3x over when few rules fire). The
    /// curve approaches the rule count and does not reach it.
    #[test]
    fn a_mid_size_repo_is_not_quoted_at_the_full_rule_count() {
        let rules = 152;
        let sites = 200.0;
        // The fixed 1.3 sites to a group the curve replaced.
        let old = (sites / 1.3_f64).ceil().min(rules as f64) as usize;
        assert_eq!(old, rules, "the constant quoted every rule");
        let calls = group_review_estimate(sites, rules, ProjectBackend::Api).calls;
        assert!(
            calls < rules,
            "{calls} calls for {sites} sites over {rules} rules"
        );
        // Still an upper side of what such a repo does: a run that read 60 rules.
        assert!(calls >= 60);
        // And more sites never lowers the quote.
        let more = group_review_estimate(400.0, rules, ProjectBackend::Api).calls;
        assert!(more >= calls && more <= rules, "{more}");
    }

    #[test]
    fn a_group_needs_a_site_so_calls_never_exceed_sites() {
        for sites in [1.0, 2.0, 5.0, 12.0] {
            let calls = group_review_estimate(sites, 152, ProjectBackend::Api).calls;
            assert!(calls as f64 <= sites, "{sites} sites quoted {calls} calls");
        }
    }
}
