//! Pure-serde project sub-shapes, relocated here (Phase A of the DTO extraction) from
//! `camerata_app_core::project`, which re-exports every name below so
//! `camerata_app_core::project::X` call sites resolve unchanged.
//!
//! Only the fully self-contained pieces move: [`L3ReviewConfig`], [`StallThresholds`],
//! and [`StepModels`], plus the constants/serde-default functions their `Default`/serde
//! impls require ([`DEFAULT_MODEL`], [`DEFAULT_ROUTINE_STALL_SECS`], [`default_model`],
//! [`default_watched_secs`], [`default_routine_secs`]). The `Project` aggregate itself
//! stays in `camerata_app_core` — it references `TierMap` (camerata-fleet) and
//! `ProcessRuleConfig` (camerata-checks), which this pure serde leaf crate must not
//! depend on.

use serde::{Deserialize, Serialize};

/// The default model when none is configured / requested. Capable by default; a project or a
/// call names another one explicitly (never the environment).
pub const DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// The model the fix stage runs on when no fix model is set and the `fix_on_haiku` efficiency
/// measure is on (the default). The fix call is short, narrow, evidence-bound prose and every
/// answer is checked by the self-check, so it is the stage where a cheaper model costs the least
/// quality. Named once, here beside [`DEFAULT_MODEL`]: the server and the cockpit estimate both
/// resolve it through [`resolve_fix_model`], and the cockpit hint and the CLI help print its
/// name through [`model_display_name`].
pub const FIX_STAGE_HAIKU_MODEL: &str = "claude-haiku-5-5";

/// The model the fix stage runs on, in precedence order:
///
/// 1. `explicit`: the fix model the operator set (the project's fix step model, or
///    `camerata inspect --fix-model`). Blank counts as unset.
/// 2. With `fix_on_haiku` on: [`FIX_STAGE_HAIKU_MODEL`].
/// 3. With it off: `calibration_model.or(model)`, exactly the pre-rank-10 choice (`None` lets
///    the transport pick its default, as it always has).
///
/// The ONE place this is decided: the fix call, the spend-limit preflight
/// (`camerata_server::cost_cap::models_the_run_will_use`), the pre-flight estimate and the
/// server's answer for the cockpit estimate all come through here. The server resolves the
/// cockpit's fix model with the same resolver and `fix_on_haiku` setting the run reads and
/// reports it on the models response; the screen names and prices only that reported model, so
/// the two cannot disagree while it is reported, and a missing field fails closed as unknown.
/// The server re-exports it as `camerata_server::ai_audit::resolve_fix_model`.
pub fn resolve_fix_model<'a>(
    explicit: Option<&'a str>,
    fix_on_haiku: bool,
    model: Option<&'a str>,
    calibration_model: Option<&'a str>,
) -> Option<&'a str> {
    if let Some(explicit) = explicit.map(str::trim).filter(|m| !m.is_empty()) {
        return Some(explicit);
    }
    if fix_on_haiku {
        return Some(FIX_STAGE_HAIKU_MODEL);
    }
    calibration_model.or(model)
}

/// The fix stage's model for the cockpit estimate, resolved on the server exactly as the run
/// resolves it from the project's raw step model settings and the server's `fix_on_haiku`
/// setting. `None` for `step_models` means no active project, which the run treats as both the
/// scan and the calibration model at [`DEFAULT_MODEL`].
///
/// The run passes the raw project strings to [`resolve_fix_model`] and then resolves a blank
/// result to [`DEFAULT_MODEL`]. In particular a blank Calibration setting with `fix_on_haiku`
/// off passes `Some("")` as the calibration model, so the resolver returns blank and the run's
/// fallback is [`DEFAULT_MODEL`] (Claude Sonnet 5.5), not the scan model.
pub fn resolved_fix_model_for_project(
    step_models: Option<&StepModels>,
    fix_on_haiku: bool,
) -> String {
    let (scan, calibration, explicit) = match step_models {
        Some(s) => (s.audit.as_str(), s.calibration.as_str(), s.fix.as_str()),
        None => (DEFAULT_MODEL, DEFAULT_MODEL, ""),
    };
    resolve_fix_model(Some(explicit), fix_on_haiku, Some(scan), Some(calibration))
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .unwrap_or(DEFAULT_MODEL)
        .to_string()
}

/// A model id as a person reads it: `claude-haiku-5-5` is `Claude Haiku 5.5`. Words are
/// capitalized and an all-digit run becomes a dotted version; an id that does not follow the
/// `claude-<family>-<major>-<minor>` shape comes back unchanged apart from capitalization.
pub fn model_display_name(id: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut version: Vec<&str> = Vec::new();
    let flush = |version: &mut Vec<&str>, words: &mut Vec<String>| {
        if !version.is_empty() {
            words.push(version.join("."));
            version.clear();
        }
    };
    for part in id.split('-').filter(|p| !p.is_empty()) {
        if part.chars().all(|c| c.is_ascii_digit()) {
            version.push(part);
        } else {
            flush(&mut version, &mut words);
            let mut chars = part.chars();
            let head = chars.next().map(|c| c.to_ascii_uppercase());
            words.push(head.into_iter().chain(chars).collect());
        }
    }
    flush(&mut version, &mut words);
    words.join(" ")
}

/// What the fix stage runs on by default, for display (`Claude Haiku 5.5`).
pub fn fix_stage_haiku_display_name() -> String {
    model_display_name(FIX_STAGE_HAIKU_MODEL)
}

/// serde default for each [`StepModels`] field — the shipped [`DEFAULT_MODEL`]. Used so a
/// project JSON written before a given step field existed deserializes to the default
/// rather than failing (mirrors [`default_max_iterations`] in `camerata_app_core::project`).
pub fn default_model() -> String {
    DEFAULT_MODEL.to_string()
}

pub fn default_watched_secs() -> u64 {
    std::env::var("CAMERATA_RUN_STALL_THRESHOLD_SECS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(120)
}

/// Default stall threshold (seconds) for ROUTINE / autonomous (walk-away) runs. LIFECYCLE-6:
/// autonomous runs auto-cancel on stall with NO architect watching, so the default is
/// deliberately GENEROUS (30 min) to avoid killing a legitimately long unattended run. A stall
/// only trips when the liveness heartbeat has been silent this whole window. When the env
/// override (`CAMERATA_RUN_STALL_THRESHOLD_SECS`) is set it takes precedence (scaled x5 off the
/// watched base, min floor 120s), so ops can tune it up OR down; absent it, the generous default.
pub const DEFAULT_ROUTINE_STALL_SECS: u64 = 1_800;

pub fn default_routine_secs() -> u64 {
    std::env::var("CAMERATA_RUN_STALL_THRESHOLD_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(|s| s.max(120) * 5)
        .unwrap_or(DEFAULT_ROUTINE_STALL_SECS)
}

/// The backend a project (or the global chat assistant) uses for every one of its AI calls
/// — see `docs/design/2026-09-22_per-project-backend.md`. Replaces the old per-project
/// `cli_active: bool` compliance-safety flag AND the global `CAMERATA_LLM_BACKEND`-driven
/// app preference: there are now exactly two backend SETTINGS in the whole app (this type
/// used for both) and no env-driven third axis.
///
/// - **`Cli`** (the serde default AND the [`Default`] impl, i.e. the value of an ABSENT
///   `backend` field in a legacy persisted file, so legacy behavior never changes) — the
///   Claude Code CLI, i.e. the operator's own logged-in subscription. No API key needed.
///   A NEW project does not start here: it starts on [`ProjectBackend::for_new_project`]. An
///   old CLIENT ENGAGEMENT with no `backend` key does not stay here either: the project store
///   opens it on `Api` when it loads the file (#565, `camerata_server::project`), since a client
///   engagement on the CLI is refused on every run.
/// - **`Api`** — the Anthropic Messages API. Needs an Anthropic key (saved in the app, else the `ANTHROPIC_API_KEY` env fallback). A
///   missing key never falls back to the CLI — `resolve_backend` reports
///   `BackendResolution::Blocked` and the caller must not start any model call. This is the
///   compliant, metered, single-party chain nameable in a client contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProjectBackend {
    #[default]
    Cli,
    Api,
}

impl ProjectBackend {
    /// The backend a brand-new project starts on: the metered Anthropic API, the compliant
    /// single-party chain. Deliberately distinct from [`Default`] (`Cli`), which is what a
    /// legacy persisted project WITHOUT a `backend` field deserializes to, so changing what
    /// new projects start on never silently switches an existing one.
    pub fn for_new_project() -> Self {
        ProjectBackend::Api
    }

    /// The lowercase name this backend serializes as, for the places that record or print it
    /// (the export manifest, the README, the operator report). Deliberately NOT named `label`:
    /// an inherent `label` would shadow the UI's display-label extension ("CLI" / "API").
    pub fn provenance_name(self) -> &'static str {
        match self {
            ProjectBackend::Cli => "cli",
            ProjectBackend::Api => "api",
        }
    }
}

/// Per-project Layer-3 (agentic code-review) configuration (R7).
///
/// Default: off, using the project's `balanced` tier model when enabled.
/// Serialises with `serde(default)` so projects written before this field existed
/// deserialise to the disabled default without migration.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct L3ReviewConfig {
    /// Whether L3 is enabled for this project.
    #[serde(default)]
    pub enabled: bool,
    /// The model id that runs the L3 reviewer. Empty = use the project's `balanced` tier model.
    #[serde(default)]
    pub model: String,
    /// What a run does when the reviewer itself cannot run (an outage, a refused call).
    /// `Advisory` (default, today's behaviour) logs it and lets the run continue;
    /// `FailClosed` stops the run, so no run passes without a review.
    #[serde(default)]
    pub on_error: ReviewOnError,
    /// Extra implementer passes allowed after a reviewer bounce, beyond the project's
    /// `max_iterations`. `0` (default) keeps today's behaviour: with the default single pass
    /// a bounce ends the run. Each round costs a whole implementer session plus one review.
    #[serde(default)]
    pub fix_rounds: u8,
    /// Which model tier runs the review when no model is pinned in `model`. `Balanced`
    /// (default) is today's behaviour; `Strongest` costs more per call.
    #[serde(default)]
    pub tier: ReviewTier,
}

/// The most extra implementer passes `L3ReviewConfig::fix_rounds` may carry (the settings
/// panel offers 0, 1 and 2). The server clamps to this whatever a client posts.
pub const MAX_L3_FIX_ROUNDS: u8 = 2;

/// What a run does when the Layer-3 reviewer cannot run.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReviewOnError {
    /// Log the error and let the run continue (today's behaviour).
    #[default]
    Advisory,
    /// Stop the run: a review is required before a run passes.
    FailClosed,
}

/// Which model tier runs the Layer-3 review when no model is pinned.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ReviewTier {
    /// The project's balanced tier model (today's behaviour).
    #[default]
    Balanced,
    /// The project's strongest tier model.
    Strongest,
}

/// Per-project stall detection thresholds, split by context (watched = interactive,
/// routine = autonomous/walk-away). Mirrors the `StepModels` pattern.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StallThresholds {
    #[serde(default = "default_watched_secs")]
    pub watched_secs: u64,
    #[serde(default = "default_routine_secs")]
    pub routine_secs: u64,
}

impl Default for StallThresholds {
    fn default() -> Self {
        Self {
            watched_secs: default_watched_secs(),
            routine_secs: default_routine_secs(),
        }
    }
}

/// Per-project, per-step model configuration for every NON-FLEET AI step.
///
/// One model-id slot per `StepKind` (`camerata_app_core::project::StepKind`). This
/// mirrors `TierMap` exactly: `serde(default)` on every field (legacy-JSON back-compat),
/// a [`Default`] impl seeding every slot with [`DEFAULT_MODEL`], and per-project storage
/// on `Project` mutated only through `ProjectStore::set_step_model`.
///
/// One exception to "every slot is seeded": [`StepModels::fix`] is EMPTY by default, meaning
/// "not set". The fix stage's default depends on a run-time efficiency switch (Haiku when on,
/// the calibration model when off), and a seeded model id would read as an explicit choice
/// that silently overrides that switch.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StepModels {
    #[serde(default = "default_model")]
    pub audit: String,
    #[serde(default = "default_model")]
    pub calibration: String,
    /// The fix stage's model. Empty = not set (the default; see the type's doc).
    #[serde(default)]
    pub fix: String,
    #[serde(default = "default_model")]
    pub research_chat: String,
    #[serde(default = "default_model")]
    pub story_authoring: String,
    #[serde(default = "default_model")]
    pub decomposition: String,
    #[serde(default = "default_model")]
    pub escalation: String,
    #[serde(default = "default_model")]
    pub clarification: String,
}

impl Default for StepModels {
    fn default() -> Self {
        Self {
            audit: DEFAULT_MODEL.to_string(),
            // Stage 1 has a default of its own (A13/A15): a new project seeds it, an existing
            // project keeps whatever pick it stored.
            calibration: STAGE1_DEFAULT_MODEL.to_string(),
            fix: String::new(),
            research_chat: DEFAULT_MODEL.to_string(),
            story_authoring: DEFAULT_MODEL.to_string(),
            decomposition: DEFAULT_MODEL.to_string(),
            escalation: DEFAULT_MODEL.to_string(),
            clarification: DEFAULT_MODEL.to_string(),
        }
    }
}

/// The model stage 1 (the per-site first reviewer) runs on when no calibration model is set by the
/// `--calibration-model` flag or the project setting (A13). Named once, here beside
/// [`DEFAULT_MODEL`] (which stays the scan default): the server resolves it
/// (`camerata_server::ai_audit::resolve_calibration_model`) and the pre-flight prices it.
pub const STAGE1_DEFAULT_MODEL: &str = "claude-opus-5-5";

/// The model stage 2 (the group reviewer) runs on when no group review model is set by the
/// `--group-review-model` flag or the project setting (A13).
pub const STAGE2_DEFAULT_MODEL: &str = "claude-opus-5-5";

/// The model the possible-duplicate check runs on when no duplicate check model is set by the
/// `--dup-check-model` flag or the project setting: the one question it asks of a pair of
/// write-ups is small and bounded, so it is Sonnet 5.5.
pub const DUP_CHECK_DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// The model the rule fit judge runs on when no rule fit model is set by the `--rule-fit-model`
/// flag or the project setting. It decides whether a finding the finder named itself is what one
/// library rule describes: a bounded question over a short list, so it is Sonnet 5.5.
pub const RULE_FIT_DEFAULT_MODEL: &str = "claude-sonnet-5-5";

/// True when `model` is a first-party Anthropic API model id (`claude-sonnet-5`,
/// `claude-haiku-4-5-20251001`). False for every OpenRouter id (`vendor/model`,
/// `vendor/model:free`) and for an empty id. The one rule: the server's client lock and the
/// Inspection settings' warning both call it.
pub fn is_anthropic_model_id(model: &str) -> bool {
    let model = model.trim();
    model.starts_with("claude-") && !model.contains('/') && !model.contains(':')
}

/// The clone judge's model when neither the `--clone-judge-model` flag nor the project setting
/// names one: classification over bounded input, Haiku 5.5. Not the project's fast band, so
/// moving a band never moves the judge.
pub const CLONE_JUDGE_DEFAULT_MODEL: &str = "claude-haiku-5-5";

/// The agent finder's model when neither the `--finder-model` flag nor the project setting names
/// one. The server's `DEFAULT_FINDER_MODEL` is this value.
pub const FINDER_DEFAULT_MODEL: &str = "claude-opus-5-5";

/// Which finder a project's scans use. `Agent` (the default for a new project) has one model
/// review each part of the code; `Engine` is the rule by rule scan. A project saved before the
/// setting existed opens on `Agent` too, with a one line note that says so
/// ([`ReviewSettings::finder_moved_to_agent`], #565). The server turns it into the run's finder
/// choice. Set only on the project, never by the environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProjectFinder {
    Engine,
    #[default]
    Agent,
}

impl ProjectFinder {
    /// The word the settings route and the screen use.
    pub fn as_str(self) -> &'static str {
        match self {
            ProjectFinder::Engine => "engine",
            ProjectFinder::Agent => "agent",
        }
    }

    /// Read the word back; `None` for anything else.
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "engine" => Some(ProjectFinder::Engine),
            "agent" => Some(ProjectFinder::Agent),
            _ => None,
        }
    }
}

/// The project's review-tree settings (design D3, D5 and A3): how many escalations a run may put
/// in the architect's queue, which reasons may exceed that number, and the group reviewer's
/// model. Every field `serde(default)`s so a project written before the settings existed loads
/// with the design values. It is read through [`StoredReviewSettings`], so a missing `finder` is
/// seen as missing (#565).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "StoredReviewSettings")]
pub struct ReviewSettings {
    /// Escalations per 1,000 counted lines. Default 1.0.
    #[serde(default = "default_escalation_rate")]
    pub escalation_rate_per_kloc: f32,
    /// The fewest escalations a run may carry. Default 20.
    #[serde(default = "default_escalation_floor")]
    pub escalation_floor: usize,
    /// The reasons that may go past the budget (the severe-reach four at critical severity, and
    /// `evidence_unverified`, by default).
    #[serde(
        default = "default_over_budget_reasons",
        deserialize_with = "deserialize_over_budget_reasons"
    )]
    pub over_budget_reasons: Vec<crate::review::EscalationReason>,
    /// The group reviewer's model. Empty means not set: the run uses [`STAGE2_DEFAULT_MODEL`].
    /// Set only here or by the `--group-review-model` flag, never by the environment.
    #[serde(default)]
    pub group_review_model: String,
    /// The possible-duplicate check's model. Empty means not set: the run uses
    /// [`DUP_CHECK_DEFAULT_MODEL`]. Set only here or by the `--dup-check-model` flag, never by
    /// the environment. A project written before the setting existed loads it empty.
    #[serde(default)]
    pub dup_check_model: String,
    /// The agent finder's model. Empty means not set: the run uses [`FINDER_DEFAULT_MODEL`].
    /// Set only here or by the `--finder-model` flag, never by the environment. A project written
    /// before the setting existed loads it empty.
    #[serde(default)]
    pub finder_model: String,
    /// The clone judge's model. Empty means not set: the run uses the project's fast tier model,
    /// else the built-in fast default. Set only here or by the `--clone-judge-model` flag, never
    /// by the environment. A project written before the setting existed loads it empty.
    #[serde(default)]
    pub clone_judge_model: String,
    /// The rule fit judge's model (#616). Empty means not set: the run uses
    /// [`RULE_FIT_DEFAULT_MODEL`]. Set only here or by the `--rule-fit-model` flag, never by the
    /// environment. A project written before the setting existed loads it empty.
    #[serde(default)]
    pub rule_fit_model: String,
    /// The chat assistant's model while this project is open (#454). Empty means not set: the
    /// chat uses the app's chat model, else [`DEFAULT_MODEL`]. Set only here (the Chat model row
    /// of the project's settings, or the chat box while the project is open), never by the
    /// environment. Not written while empty, so a project file stays as it was until it is set.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub chat_model: String,
    /// How many rows the Engine Check draws per run (design A2b). 0 turns the lane off. A project
    /// written before the setting existed loads with [`DEFAULT_SAMPLE_SIZE_PER_RUN`].
    #[serde(default = "default_sample_size_per_run")]
    pub sample_size_per_run: usize,
    /// Which finder the project's scans use. A new project starts on the agent finder, and so does
    /// a project written before the setting existed, with [`Self::finder_moved_to_agent`] set
    /// (#565).
    pub finder: ProjectFinder,
    /// True when the project was saved before the finder setting existed and so opened on the
    /// agent finder (the default) instead of the engine it ran before. While it is true the
    /// settings show [`FINDER_MOVED_NOTE`]; picking a finder clears it. Not written when false, so
    /// a project file that never moved is unchanged.
    #[serde(default, skip_serializing_if = "is_false")]
    pub finder_moved_to_agent: bool,
    /// The agent finder's rule index (#787), experimental and off by default. On, each piece's
    /// `checklist.md` is an index (one line per rule) and each rule's text is its own file the
    /// agent opens when the rule is relevant; an answer that needs a rule's text counts only once
    /// the trace shows its file was read. Off, the checklist is the whole text as before. Set only
    /// on the project or by the `--finder-rule-index` flag, never by the environment. Not written
    /// while off, so a project file stays as it was until it is turned on.
    #[serde(default, skip_serializing_if = "is_false")]
    pub finder_rule_index: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// [`ReviewSettings`] as a project file stores it: every field with the same default, except that
/// `finder` is an `Option`, so a file that never chose a finder is told apart from one that chose
/// the agent finder. Only deserialization goes through it.
#[derive(Deserialize)]
struct StoredReviewSettings {
    #[serde(default = "default_escalation_rate")]
    escalation_rate_per_kloc: f32,
    #[serde(default = "default_escalation_floor")]
    escalation_floor: usize,
    #[serde(
        default = "default_over_budget_reasons",
        deserialize_with = "deserialize_over_budget_reasons"
    )]
    over_budget_reasons: Vec<crate::review::EscalationReason>,
    #[serde(default)]
    group_review_model: String,
    #[serde(default)]
    dup_check_model: String,
    #[serde(default)]
    finder_model: String,
    #[serde(default)]
    clone_judge_model: String,
    #[serde(default)]
    rule_fit_model: String,
    #[serde(default)]
    chat_model: String,
    #[serde(default = "default_sample_size_per_run")]
    sample_size_per_run: usize,
    #[serde(default)]
    finder: Option<ProjectFinder>,
    #[serde(default)]
    finder_moved_to_agent: bool,
    #[serde(default)]
    finder_rule_index: bool,
}

impl From<StoredReviewSettings> for ReviewSettings {
    fn from(stored: StoredReviewSettings) -> Self {
        // #565: no saved finder opens on the agent finder, and says so until a finder is picked.
        let (finder, finder_moved_to_agent) = match stored.finder {
            Some(finder) => (finder, stored.finder_moved_to_agent),
            None => (ProjectFinder::Agent, true),
        };
        Self {
            escalation_rate_per_kloc: stored.escalation_rate_per_kloc,
            escalation_floor: stored.escalation_floor,
            over_budget_reasons: stored.over_budget_reasons,
            group_review_model: stored.group_review_model,
            dup_check_model: stored.dup_check_model,
            finder_model: stored.finder_model,
            clone_judge_model: stored.clone_judge_model,
            rule_fit_model: stored.rule_fit_model,
            chat_model: stored.chat_model,
            sample_size_per_run: stored.sample_size_per_run,
            finder,
            finder_moved_to_agent,
            finder_rule_index: stored.finder_rule_index,
        }
    }
}

/// The one line the settings show while [`ReviewSettings::finder_moved_to_agent`] is true.
pub const FINDER_MOVED_NOTE: &str =
    "This project was saved before the finder setting existed, so it now opens on the Agent finder.";

/// The default `sample_size_per_run`: the size design A2b suggests for an early engagement.
pub const DEFAULT_SAMPLE_SIZE_PER_RUN: usize = 50;

fn default_sample_size_per_run() -> usize {
    DEFAULT_SAMPLE_SIZE_PER_RUN
}

// `Project` is `Eq`, so its settings have to be. The rate is a number a person types; a NaN would
// make `==` on a project false against itself, so [`EscalationBudget::compute`] reads the rate
// through `f32::max(0.0)`, which turns a NaN into zero, and nothing compares settings for
// identity.
impl Eq for ReviewSettings {}

fn default_escalation_rate() -> f32 {
    crate::review::DEFAULT_ESCALATION_RATE_PER_KLOC
}

fn default_escalation_floor() -> usize {
    crate::review::DEFAULT_ESCALATION_FLOOR
}

fn default_over_budget_reasons() -> Vec<crate::review::EscalationReason> {
    crate::review::EscalationReason::default_over_budget_set()
}

static OVER_BUDGET_SET_UPGRADED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Whether a stored over-budget set was upgraded from the previous default since the last call.
/// True once per upgrade (the flag is cleared by the call), so the loader can log it once.
pub fn take_over_budget_set_upgrade_notice() -> bool {
    OVER_BUDGET_SET_UPGRADED.swap(false, std::sync::atomic::Ordering::SeqCst)
}

/// The over-budget set as stored. R-3 added `authorization_bypass` and `injection` to the
/// default set; a project that saved the previous default (the five reasons it held) loads with
/// the new one. Any other set is the architect's own choice and is kept as written.
fn deserialize_over_budget_reasons<'de, D>(
    deserializer: D,
) -> Result<Vec<crate::review::EscalationReason>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use crate::review::EscalationReason as R;
    let stored = Vec::<R>::deserialize(deserializer)?;
    let previous_default = [
        R::UnauthenticatedReach,
        R::SecretExposure,
        R::DataLoss,
        R::CrossTenant,
        R::EvidenceUnverified,
    ];
    let is_previous_default = stored.len() == previous_default.len()
        && previous_default.iter().all(|r| stored.contains(r));
    Ok(if is_previous_default {
        OVER_BUDGET_SET_UPGRADED.store(true, std::sync::atomic::Ordering::SeqCst);
        R::default_over_budget_set()
    } else {
        stored
    })
}

impl ReviewSettings {
    /// The settings a NEW project starts with: the defaults of [`Default`] (the agent finder,
    /// the built-in model for every unset row) with the group review model stored explicitly.
    /// Every value is read from the named constants, so this cannot drift from what the engine
    /// resolves. A project file that loads is not touched by this.
    pub fn for_new_project() -> Self {
        Self {
            group_review_model: STAGE2_DEFAULT_MODEL.to_string(),
            ..Self::default()
        }
    }

    /// The settings of a project saved before the review settings existed: the design values on
    /// the agent finder, with the note that the finder moved there (#565). The project file's
    /// `review` field loads this when absent.
    pub fn legacy() -> Self {
        Self {
            finder_moved_to_agent: true,
            ..Self::default()
        }
    }
}

impl Default for ReviewSettings {
    fn default() -> Self {
        Self {
            escalation_rate_per_kloc: default_escalation_rate(),
            escalation_floor: default_escalation_floor(),
            over_budget_reasons: default_over_budget_reasons(),
            group_review_model: String::new(),
            dup_check_model: String::new(),
            finder_model: String::new(),
            clone_judge_model: String::new(),
            rule_fit_model: String::new(),
            chat_model: String::new(),
            sample_size_per_run: default_sample_size_per_run(),
            finder: ProjectFinder::default(),
            finder_moved_to_agent: false,
            finder_rule_index: false,
        }
    }
}

#[cfg(test)]
mod review_settings_tests {
    use super::*;
    use crate::review::EscalationReason;

    #[test]
    fn a_new_projects_settings_read_the_named_constants_and_old_projects_do_not_move() {
        let fresh = ReviewSettings::for_new_project();
        assert_eq!(fresh.finder, ProjectFinder::default());
        assert_eq!(fresh.finder, ProjectFinder::Agent);
        assert_eq!(fresh.group_review_model, STAGE2_DEFAULT_MODEL);
        // Unset rows stay unset: the screen names the built-in default, the engine resolves it.
        assert!(fresh.finder_model.is_empty());
        assert!(fresh.dup_check_model.is_empty());
        assert!(fresh.clone_judge_model.is_empty());
        assert_eq!(CLONE_JUDGE_DEFAULT_MODEL, "claude-haiku-5-5");
        // #565: a project saved before the settings existed opens on the agent finder, with the
        // note that says so.
        assert_eq!(ReviewSettings::legacy().finder, ProjectFinder::Agent);
        assert!(ReviewSettings::legacy().finder_moved_to_agent);
        assert!(!fresh.finder_moved_to_agent);
    }

    #[test]
    fn the_duplicate_check_model_is_unset_by_default_and_its_built_in_default_is_sonnet_5_5() {
        assert_eq!(DUP_CHECK_DEFAULT_MODEL, "claude-sonnet-5-5");
        assert!(ReviewSettings::default().dup_check_model.is_empty());
        // A project written before the setting existed loads with it unset.
        let old: ReviewSettings =
            serde_json::from_str(r#"{"group_review_model":"claude-opus-5-5"}"#).unwrap();
        assert!(old.dup_check_model.is_empty());
        let set: ReviewSettings =
            serde_json::from_str(r#"{"dup_check_model":"claude-haiku-5-5"}"#).unwrap();
        assert_eq!(set.dup_check_model, "claude-haiku-5-5");
    }

    #[test]
    fn the_finder_and_clone_judge_models_are_unset_by_default_and_an_old_project_loads() {
        assert_eq!(FINDER_DEFAULT_MODEL, "claude-opus-5-5");
        let d = ReviewSettings::default();
        assert!(d.finder_model.is_empty() && d.clone_judge_model.is_empty());
        // A project written before either setting existed loads with both unset.
        let old: ReviewSettings =
            serde_json::from_str(r#"{"group_review_model":"claude-opus-5-5"}"#).unwrap();
        assert!(old.finder_model.is_empty() && old.clone_judge_model.is_empty());
        let set: ReviewSettings = serde_json::from_str(
            r#"{"finder_model":"claude-opus-5-5","clone_judge_model":"claude-haiku-5-5"}"#,
        )
        .unwrap();
        assert_eq!(set.finder_model, "claude-opus-5-5");
        assert_eq!(set.clone_judge_model, "claude-haiku-5-5");
    }

    #[test]
    fn the_review_settings_default_to_the_design_values() {
        let s = ReviewSettings::default();
        assert!((s.escalation_rate_per_kloc - 1.0).abs() < f32::EPSILON);
        assert_eq!(s.escalation_floor, 20);
        assert_eq!(
            s.over_budget_reasons,
            EscalationReason::default_over_budget_set()
        );
        assert!(s.group_review_model.is_empty());
        assert_eq!(s.sample_size_per_run, 50);
    }

    #[test]
    fn a_project_written_before_the_settings_existed_loads_with_the_defaults() {
        // The design values on the agent finder (#565), with the note that the finder moved.
        let s: ReviewSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(s, ReviewSettings::legacy());
        assert_eq!(
            ReviewSettings {
                finder_moved_to_agent: false,
                ..s
            },
            ReviewSettings::default()
        );
        let s: ReviewSettings = serde_json::from_str(
            r#"{"escalation_floor":5,"group_review_model":"claude-opus-5-5"}"#,
        )
        .unwrap();
        assert_eq!(s.escalation_floor, 5);
        assert_eq!(s.group_review_model, "claude-opus-5-5");
        assert!((s.escalation_rate_per_kloc - 1.0).abs() < f32::EPSILON);
    }

    /// R-3 added two reasons to the default set. A project that saved the old default (the five
    /// reasons) keeps what it chose in spirit: it loads with the new default. A set the architect
    /// changed is never touched.
    #[test]
    fn a_project_that_saved_the_old_default_set_loads_the_new_default() {
        let old = r#"{"over_budget_reasons":["unauthenticated_reach","secret_exposure","data_loss","cross_tenant","evidence_unverified"]}"#;
        let s: ReviewSettings = serde_json::from_str(old).unwrap();
        assert_eq!(
            s.over_budget_reasons,
            EscalationReason::default_over_budget_set()
        );
        assert!(
            take_over_budget_set_upgrade_notice(),
            "the upgrade leaves a notice for the loader to log"
        );
        assert!(!take_over_budget_set_upgrade_notice(), "once");
        let narrowed = r#"{"over_budget_reasons":["secret_exposure","evidence_unverified"]}"#;
        let s: ReviewSettings = serde_json::from_str(narrowed).unwrap();
        assert_eq!(
            s.over_budget_reasons,
            vec![
                EscalationReason::SecretExposure,
                EscalationReason::EvidenceUnverified
            ]
        );
    }

    /// #565 (replacing outside review Part 1 item 3's "a legacy load stays on engine"): a new
    /// settings value and a load with no `finder` key both run the agent finder; the load says
    /// it moved. A saved finder is kept, with no note.
    #[test]
    fn an_old_project_with_no_finder_key_opens_on_the_agent_finder_with_a_note() {
        assert_eq!(ProjectFinder::default(), ProjectFinder::Agent);
        assert_eq!(ReviewSettings::default().finder, ProjectFinder::Agent);
        let old: ReviewSettings =
            serde_json::from_str(r#"{"group_review_model":"claude-opus-5-5"}"#).unwrap();
        assert_eq!(old.finder, ProjectFinder::Agent);
        assert!(
            old.finder_moved_to_agent,
            "a load with no finder key must carry the moved note"
        );
        for (json, finder) in [
            (r#"{"finder":"engine"}"#, ProjectFinder::Engine),
            (r#"{"finder":"agent"}"#, ProjectFinder::Agent),
        ] {
            let saved: ReviewSettings = serde_json::from_str(json).unwrap();
            assert_eq!(saved.finder, finder, "{json}");
            assert!(!saved.finder_moved_to_agent, "{json}");
        }
        // The note survives a save and a reload, until a finder is picked.
        let reloaded: ReviewSettings =
            serde_json::from_str(&serde_json::to_string(&old).unwrap()).unwrap();
        assert_eq!(reloaded, old);
        // Settings that never moved write no note key, so their file is unchanged.
        assert!(!serde_json::to_string(&ReviewSettings::default())
            .unwrap()
            .contains("finder_moved_to_agent"));
    }

    /// #787: the rule index is off for a new project and for one saved before it existed. A
    /// project with it off writes no key (its file is unchanged); on survives a save.
    #[test]
    fn the_rule_index_is_off_by_default_and_written_only_when_on() {
        assert!(!ReviewSettings::default().finder_rule_index);
        assert!(!ReviewSettings::for_new_project().finder_rule_index);
        assert!(!ReviewSettings::legacy().finder_rule_index);
        let old: ReviewSettings = serde_json::from_str(r#"{"finder":"agent"}"#).unwrap();
        assert!(!old.finder_rule_index);
        assert!(!serde_json::to_string(&ReviewSettings::default())
            .unwrap()
            .contains("finder_rule_index"));
        let on = ReviewSettings {
            finder_rule_index: true,
            ..ReviewSettings::default()
        };
        let text = serde_json::to_string(&on).unwrap();
        assert!(text.contains(r#""finder_rule_index":true"#), "{text}");
        let reloaded: ReviewSettings = serde_json::from_str(&text).unwrap();
        assert!(reloaded.finder_rule_index);
    }

    #[test]
    fn the_stage_defaults_are_opus_5_5() {
        assert_eq!(STAGE1_DEFAULT_MODEL, "claude-opus-5-5");
        assert_eq!(STAGE2_DEFAULT_MODEL, "claude-opus-5-5");
        assert_eq!(DEFAULT_MODEL, "claude-sonnet-5-5");
    }
}

#[cfg(test)]
mod fix_stage_model_name_tests {
    use super::*;

    /// The built-in default is Sonnet 5.5 and the cheap stages default to Haiku 5.5; older ids
    /// stay selectable but are never a default.
    #[test]
    fn the_built_in_defaults_are_sonnet_5_5_and_haiku_5_5() {
        assert_eq!(DEFAULT_MODEL, "claude-sonnet-5-5");
        assert_eq!(FIX_STAGE_HAIKU_MODEL, "claude-haiku-5-5");
        assert_eq!(default_model(), "claude-sonnet-5-5");
        assert_eq!(StepModels::default().audit, "claude-sonnet-5-5");
    }

    #[test]
    fn a_model_id_is_displayed_as_family_and_dotted_version() {
        assert_eq!(model_display_name("claude-haiku-5-5"), "Claude Haiku 5.5");
        assert_eq!(model_display_name("claude-sonnet-5"), "Claude Sonnet 5");
        assert_eq!(model_display_name("claude-fable-5-1"), "Claude Fable 5.1");
        assert_eq!(fix_stage_haiku_display_name(), "Claude Haiku 5.5");
    }
}

#[cfg(test)]
mod l3_review_config_tests {
    use super::*;

    /// A project file written before the reviewer settings existed must read as today's
    /// behaviour: balanced tier, advisory on error, no fix round.
    #[test]
    fn l3_review_config_defaults_match_todays_behaviour_from_an_old_project_json() {
        let cfg: L3ReviewConfig = serde_json::from_str(r#"{"enabled":true,"model":""}"#).unwrap();
        assert!(cfg.enabled);
        assert_eq!(cfg.on_error, ReviewOnError::Advisory);
        assert_eq!(cfg.fix_rounds, 0);
        assert_eq!(cfg.tier, ReviewTier::Balanced);
        assert_eq!(L3ReviewConfig::default().on_error, ReviewOnError::Advisory);
    }

    #[test]
    fn the_new_settings_round_trip_as_snake_case() {
        let cfg = L3ReviewConfig {
            enabled: true,
            model: String::new(),
            on_error: ReviewOnError::FailClosed,
            fix_rounds: 2,
            tier: ReviewTier::Strongest,
        };
        let json = serde_json::to_string(&cfg).unwrap();
        assert!(json.contains(r#""on_error":"fail_closed""#));
        assert!(json.contains(r#""tier":"strongest""#));
        let back: L3ReviewConfig = serde_json::from_str(&json).unwrap();
        assert_eq!(back, cfg);
    }
}
