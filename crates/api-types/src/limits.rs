//! Every number the console uses as a limit, with its default, its help and its bounds (#673).
//!
//! The owner ruled (2026-11-30) that every number the console uses as a limit has a default and is
//! editable in Settings. This module is the one registry of those numbers:
//!
//! - [`LimitKey`] names each run limit and [`LimitKey::spec`] gives its label, help sentence, unit,
//!   default, bounds and which code reads it ([`ReadBy`]).
//! - [`SavedLimits`] is what a project stores (`Project::limits` in `camerata_app_core`). It keeps
//!   the saved values raw, so a value that cannot be read never breaks loading the project: it is
//!   refused when the limits are resolved, with a sentence naming the setting.
//! - [`Limits`] is the resolved, checked set a run reads at its start. Its fields are private: the
//!   only ways to build one are [`SavedLimits::resolve`] (a project's saved values) and
//!   [`Limits::defaults`] (the registry's defaults, for work with no project). `Limits::defaults`
//!   is a disallowed method in `clippy.toml`: each call outside this module carries an `#[allow]`
//!   at a reviewed site where there is no project. Code that needs a limit takes a `&Limits` or a
//!   value only a `&Limits` builds ([`AgentLimits`], [`StageEfforts`]), so a number cannot reach
//!   it without a setting behind it.
//! - The guard tests (`limits/guard_tests.rs`) fail if a constant for a registered limit is
//!   declared anywhere in the workspace, and if a limit-like constant in the console's run code is
//!   not on the inventory (`limits/inventory.rs`), which names each as registered, as known debt
//!   with its story, or as not a console limit with the reason.
//!
//! A run reads its limits once, when it starts. A setting changed while a run is going applies to
//! the next run start; the running run keeps the values it started with.
//!
//! The effort settings (Automatic effort, the per-tier effort used when it is off and each
//! inspection stage's effort) are saved beside the run limits and shown in the same Settings
//! section.

use std::collections::BTreeMap;
use std::fmt;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Where a limit is set: named in every refusal so the owner knows where to fix it.
pub const SETTINGS_PLACE: &str = "Settings, This project, Limits";

/// The inline message under a run limit that is zero or not a whole number.
pub const WHOLE_NUMBER_MESSAGE: &str = "Type a whole number above 0.";

/// The toast after a save.
pub const SAVED_MESSAGE: &str = "Limits saved. They apply from the next run start.";

/// The question the Reset to defaults button asks before it resets.
pub const RESET_QUESTION: &str = "Reset all limits on this project to their defaults?";

/// Shown under the reset question: the budgets and the scheduled inspection spend limit have no
/// default, so a reset clears them.
pub const RESET_BUDGETS_NOTE: &str = "The engagement and per-unit budgets and the scheduled \
     inspection spend limit are cleared. A client engagement starts no development run until a \
     per-unit budget is set again, and no scheduled inspection runs until its limit is set again.";

/// The Loop guard row's help line (PO ruling on #673): the Loop guard is a different count from
/// Review rounds.
pub const LOOP_GUARD_HELP: &str = "How often one run's automatic checks send its work back before \
     it stops. Not Review rounds, which counts reviews.";

/// The Agents at once row's help line (PO ruling on #673): what is counted until #664.
pub const AGENTS_AT_ONCE_HELP: &str = "Counts runs. A run that starts helper agents counts once. \
     #664 will count every agent.";

/// The Rename limit row's help line (PO ruling on #427): what it bounds and what to do past it.
pub const RENAME_LIMIT_HELP: &str = "The most removed and added files paired up to find \
     renamed files when a re-inspection compares two commits. Past it the re-inspection refuses: \
     compare closer commits. A high value can make a comparison take long.";

/// The Importer files row's help line (#791): what it bounds and what happens past it.
pub const IMPORTER_FILES_HELP: &str = "The most files that did not change a re-inspection also \
     reads because they import a changed file, when Also read files that import a changed file \
     is ticked. Past it the re-inspection refuses: raise the limit or untick the box.";

/// The Batch highlight budget per file row's help line (PO ruling on #1023).
pub const BATCH_HIGHLIGHT_BUDGET_HELP: &str = "How long a batch inspection may spend reading one \
     file's code. A file that takes longer is listed as Not assessed in Coverage with this \
     budget named, never skipped silently. The code viewer keeps its own quarter second.";

/// Help for the Scheduled inspection spend limit row: why it alone has no default.
pub const SCHEDULED_SPEND_HELP: &str = "The most one scheduled inspection may spend on model \
     calls. It has no default on purpose: no schedule is saved and no scheduled inspection runs \
     until it is set.";

/// The story that reads Automatic effort and the effort per model tier (the coordinator).
pub const TIER_EFFORT_STORY: &str = "#661";

/// The line under a setting that is saved but not read yet.
pub fn takes_effect_line(story: &str) -> String {
    format!("Takes effect when {story} lands.")
}

mod travel;
pub use travel::{
    check_import, BroughtIn, CheckedImport, ImportedLimits, Travel, EFFORT_NOT_IMPORTED,
};

// ── Run limits ────────────────────────────────────────────────────────────────────────────────

/// One run limit. The serde name (`agents_at_once`) is the key a project saves it under and the
/// key the Settings save request carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LimitKey {
    AgentsAtOnce,
    CompilingAgents,
    ReviewRounds,
    LoopGuard,
    MessagesPerAgent,
    OpenQuestions,
    AgentTurns,
    CliTurns,
    CliTimeMinutes,
    CliDailyTokens,
    EscalationSteps,
    EngagementBudgetDollars,
    PerUnitBudgetDollars,
    ScheduledInspectionSpendDollars,
    ContainerTimeoutMinutes,
    WorkInProgress,
    UsageLinePercent,
    RenameLimit,
    ImporterFiles,
    BatchHighlightBudgetSeconds,
}

/// Which code reads a limit. Kept honest by a test: each file of a `Code` entry must name the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadBy {
    /// Read at run start by these files (paths from the workspace root).
    Code(&'static [&'static str]),
    /// Saved and shown, but no code reads it yet: the story that will read it.
    NotYet(&'static str),
}

/// What the registry says about one run limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LimitSpec {
    pub key: LimitKey,
    /// The row name in Settings.
    pub label: &'static str,
    /// One sentence of help, shown under the row.
    pub help: &'static str,
    /// What the number counts, shown after the field.
    pub unit: &'static str,
    /// The default. `None` = not set by default (the limit is optional and a blank field means
    /// no limit). Only the budgets are optional; for the scheduled inspection spend limit a blank
    /// field means not set, and scheduling refuses until it is.
    pub default: Option<u64>,
    /// The smallest value allowed (always at least 1).
    pub min: u64,
    /// The largest value allowed.
    pub max: u64,
    pub read_by: ReadBy,
    /// Names of constants this limit replaced. The guard test fails if one is declared again.
    pub retired_consts: &'static [&'static str],
}

impl LimitSpec {
    /// Whether a blank field (no limit) is allowed.
    pub fn optional(&self) -> bool {
        self.default.is_none()
    }

    /// "Default: 3", or "Default: not set" for an optional limit.
    pub fn default_text(&self) -> String {
        match self.default {
            Some(n) => format!("Default: {n}"),
            None => "Default: not set".to_string(),
        }
    }

    /// Check a value for this limit: `Ok` when it is within the bounds.
    pub fn check(&self, value: Option<u64>) -> Result<Option<u64>, String> {
        match value {
            None if self.optional() => Ok(None),
            None => Err(WHOLE_NUMBER_MESSAGE.to_string()),
            Some(0) => Err(WHOLE_NUMBER_MESSAGE.to_string()),
            Some(n) if n < self.min || n > self.max => Err(self.range_message()),
            Some(n) => Ok(Some(n)),
        }
    }

    /// The inline message for a number outside the bounds.
    pub fn range_message(&self) -> String {
        format!("Type a whole number from {} to {}.", self.min, self.max)
    }

    /// Check what was typed in this limit's field. A blank field is "no limit" for an optional
    /// limit and refused for any other.
    pub fn check_typed(&self, typed: &str) -> Result<Option<u64>, String> {
        let typed = typed.trim();
        if typed.is_empty() {
            return self.check(None);
        }
        match typed.parse::<u64>() {
            Ok(n) => self.check(Some(n)),
            // Digits only, but too large for any count: outside the bounds.
            Err(_) if typed.chars().all(|c| c.is_ascii_digit()) => Err(self.range_message()),
            Err(_) => Err(WHOLE_NUMBER_MESSAGE.to_string()),
        }
    }
}

impl LimitKey {
    /// Every run limit, in the order Settings lists them.
    pub const ALL: [LimitKey; 20] = [
        LimitKey::AgentsAtOnce,
        LimitKey::CompilingAgents,
        LimitKey::ReviewRounds,
        LimitKey::LoopGuard,
        LimitKey::MessagesPerAgent,
        LimitKey::OpenQuestions,
        LimitKey::AgentTurns,
        LimitKey::CliTurns,
        LimitKey::CliTimeMinutes,
        LimitKey::CliDailyTokens,
        LimitKey::EscalationSteps,
        LimitKey::EngagementBudgetDollars,
        LimitKey::PerUnitBudgetDollars,
        LimitKey::ScheduledInspectionSpendDollars,
        LimitKey::ContainerTimeoutMinutes,
        LimitKey::WorkInProgress,
        LimitKey::UsageLinePercent,
        LimitKey::RenameLimit,
        LimitKey::ImporterFiles,
        LimitKey::BatchHighlightBudgetSeconds,
    ];

    /// The key as saved and sent (`agents_at_once`).
    pub fn id(self) -> &'static str {
        match self {
            LimitKey::AgentsAtOnce => "agents_at_once",
            LimitKey::CompilingAgents => "compiling_agents",
            LimitKey::ReviewRounds => "review_rounds",
            LimitKey::LoopGuard => "loop_guard",
            LimitKey::MessagesPerAgent => "messages_per_agent",
            LimitKey::OpenQuestions => "open_questions",
            LimitKey::AgentTurns => "agent_turns",
            LimitKey::CliTurns => "cli_turns",
            LimitKey::CliTimeMinutes => "cli_time_minutes",
            LimitKey::CliDailyTokens => "cli_daily_tokens",
            LimitKey::EscalationSteps => "escalation_steps",
            LimitKey::EngagementBudgetDollars => "engagement_budget_dollars",
            LimitKey::PerUnitBudgetDollars => "per_unit_budget_dollars",
            LimitKey::ScheduledInspectionSpendDollars => "scheduled_inspection_spend_dollars",
            LimitKey::ContainerTimeoutMinutes => "container_timeout_minutes",
            LimitKey::WorkInProgress => "work_in_progress",
            LimitKey::UsageLinePercent => "usage_line_percent",
            LimitKey::RenameLimit => "rename_limit",
            LimitKey::ImporterFiles => "importer_files",
            LimitKey::BatchHighlightBudgetSeconds => "batch_highlight_budget_seconds",
        }
    }

    /// The key a saved id names, if any.
    pub fn from_id(id: &str) -> Option<LimitKey> {
        LimitKey::ALL.into_iter().find(|k| k.id() == id)
    }

    /// The registry entry for this limit.
    pub fn spec(self) -> LimitSpec {
        let spec = |label, help, unit, default, max, read_by| LimitSpec {
            key: self,
            label,
            help,
            unit,
            default,
            min: 1,
            max,
            read_by,
            retired_consts: &[],
        };
        match self {
            LimitKey::AgentsAtOnce => spec(
                "Agents at once",
                AGENTS_AT_ONCE_HELP,
                "runs",
                Some(3),
                32,
                ReadBy::Code(&["crates/server/src/routes/project_limits.rs"]),
            ),
            LimitKey::CompilingAgents => spec(
                "Compiling agents",
                "The most agents that build or run tests at the same time, so builds do not \
                 starve the machine.",
                "agents",
                Some(3),
                32,
                ReadBy::NotYet("#664"),
            ),
            LimitKey::ReviewRounds => spec(
                "Review rounds",
                "The rounds of review a piece of work gets before it comes to you to decide. \
                 Not the Loop guard, which caps how often one run's checks send its work back.",
                "rounds",
                Some(3),
                10,
                ReadBy::NotYet("#659"),
            ),
            LimitKey::LoopGuard => spec(
                "Loop guard",
                LOOP_GUARD_HELP,
                "passes",
                Some(1),
                20,
                ReadBy::Code(&["crates/server/src/routes/runs.rs"]),
            ),
            LimitKey::MessagesPerAgent => spec(
                "Messages per agent",
                "The most messages one agent may send to other agents in a run.",
                "messages",
                Some(10),
                1_000,
                ReadBy::NotYet("#666"),
            ),
            LimitKey::OpenQuestions => spec(
                "Open questions",
                "The most questions one agent may have waiting on you at once.",
                "questions",
                Some(1),
                20,
                ReadBy::NotYet("#666"),
            ),
            LimitKey::AgentTurns => LimitSpec {
                retired_consts: &["MAX_ITERATIONS"],
                ..spec(
                    "Agent turns",
                    "The most model turns one agent on the API takes before it stops and \
                     reports what it has.",
                    "turns",
                    Some(40),
                    1_000,
                    ReadBy::Code(&["crates/server/src/api_agent_driver.rs"]),
                )
            },
            LimitKey::CliTurns => spec(
                "CLI turns",
                "The most turns one agent on the Claude CLI takes before it stops.",
                "turns",
                Some(40),
                1_000,
                ReadBy::Code(&["crates/agent/src/lib.rs"]),
            ),
            LimitKey::CliTimeMinutes => spec(
                "CLI time",
                "The longest one agent on the Claude CLI may run before it is stopped.",
                "minutes",
                Some(60),
                1_440,
                ReadBy::Code(&["crates/agent/src/lib.rs"]),
            ),
            LimitKey::CliDailyTokens => spec(
                "CLI daily tokens",
                "The most tokens the Claude CLI may use on this project in one day.",
                "tokens",
                Some(5_000_000),
                1_000_000_000,
                ReadBy::NotYet("#663"),
            ),
            LimitKey::EscalationSteps => spec(
                "Escalation steps",
                "How many times work may move to a stronger model before it comes to you.",
                "steps",
                Some(2),
                10,
                ReadBy::NotYet("#661"),
            ),
            LimitKey::EngagementBudgetDollars => spec(
                "Engagement budget",
                "The most the whole engagement may spend on model calls. Blank means no \
                 engagement budget.",
                "US dollars",
                None,
                1_000_000,
                ReadBy::NotYet("#659"),
            ),
            LimitKey::PerUnitBudgetDollars => spec(
                "Per-unit budget",
                "The most one development run may spend on model calls. A client engagement \
                 needs it set. Blank means no budget.",
                "US dollars",
                None,
                1_000_000,
                ReadBy::Code(&[
                    "crates/server/src/run_engine.rs",
                    "crates/server/src/live_fleet.rs",
                ]),
            ),
            // The one limit with no default amount, on purpose (PO reconciliation on #271,
            // 2026-12-05): unattended spend fails closed until the owner sets it.
            LimitKey::ScheduledInspectionSpendDollars => spec(
                "Scheduled inspection spend limit",
                SCHEDULED_SPEND_HELP,
                "US dollars",
                None,
                1_000_000,
                ReadBy::Code(&["crates/server/src/schedule_facts.rs"]),
            ),
            LimitKey::ContainerTimeoutMinutes => spec(
                "Container timeout",
                "The longest a cloud container may run one piece of work before it is stopped.",
                "minutes",
                Some(120),
                1_440,
                ReadBy::NotYet("#658"),
            ),
            LimitKey::WorkInProgress => spec(
                "Work in progress",
                "The most pieces of work started and not yet finished at once.",
                "pieces",
                Some(5),
                100,
                ReadBy::NotYet("#664"),
            ),
            LimitKey::UsageLinePercent => spec(
                "Usage line",
                "The share of the week's usage after which no new piece starts and the \
                 console shows a banner.",
                "percent",
                Some(90),
                100,
                ReadBy::NotYet("#664"),
            ),
            // git's own default for `git diff` is 1000. The bound is the cap older git applied
            // to the setting; past it the search for renames grows with the square of the files.
            // #1013: the end-of-Fix check (#394) is the first run that will call the diff map;
            // #428 and #429 closed as not planned.
            LimitKey::RenameLimit => spec(
                "Rename limit",
                RENAME_LIMIT_HELP,
                "files",
                Some(1_000),
                32_767,
                ReadBy::NotYet("#394"),
            ),
            // #791: a widely used module can have hundreds of direct importers; 50 keeps one
            // ticked re-inspection to a bounded read the operator can see in the estimate. The
            // bound is the inspection's own 20,000-file limit.
            LimitKey::ImporterFiles => spec(
                "Importer files",
                IMPORTER_FILES_HELP,
                "files",
                Some(50),
                20_000,
                ReadBy::Code(&["crates/server/src/client_source/rescan.rs"]),
            ),
            // #1023 (PO ruling): a batch run is not interactive, so it reads a file within a few
            // seconds rather than the code viewer's quarter second. The bound is ten minutes, the
            // longest any test of a file's reading waits.
            LimitKey::BatchHighlightBudgetSeconds => spec(
                "Batch highlight budget per file",
                BATCH_HIGHLIGHT_BUDGET_HELP,
                "seconds",
                Some(5),
                600,
                ReadBy::Code(&["crates/server/src/routes/scan_jobs.rs"]),
            ),
        }
    }
}

// ── Effort ────────────────────────────────────────────────────────────────────────────────────

/// The effort levels a model call may ask for, lowest first.
pub const EFFORT_LEVELS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// The effort a tier uses when Automatic effort is off and nothing was picked.
pub const DEFAULT_TIER_EFFORT: &str = "high";

/// A model tier (#661): the per-tier effort picker shows one select for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ModelTier {
    Haiku,
    Sonnet,
    Opus,
    Fable,
}

impl ModelTier {
    pub const ALL: [ModelTier; 4] = [
        ModelTier::Haiku,
        ModelTier::Sonnet,
        ModelTier::Opus,
        ModelTier::Fable,
    ];

    pub fn id(self) -> &'static str {
        match self {
            ModelTier::Haiku => "haiku",
            ModelTier::Sonnet => "sonnet",
            ModelTier::Opus => "opus",
            ModelTier::Fable => "fable",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ModelTier::Haiku => "Haiku",
            ModelTier::Sonnet => "Sonnet",
            ModelTier::Opus => "Opus",
            ModelTier::Fable => "Fable",
        }
    }

    pub fn from_id(id: &str) -> Option<ModelTier> {
        ModelTier::ALL.into_iter().find(|t| t.id() == id)
    }
}

/// An inspection stage that asks for an effort. Each defaults to the effort the stage used before
/// it was a setting (`camerata_ui_core::scan::*_EFFORT`; a ui-core test keeps the two equal).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InspectionStage {
    ScanPass,
    Alternatives,
    DetailRegeneration,
    Calibration,
    GroupReview,
    FixGeneration,
    RuleFit,
}

impl InspectionStage {
    pub const ALL: [InspectionStage; 7] = [
        InspectionStage::ScanPass,
        InspectionStage::Alternatives,
        InspectionStage::DetailRegeneration,
        InspectionStage::Calibration,
        InspectionStage::GroupReview,
        InspectionStage::FixGeneration,
        InspectionStage::RuleFit,
    ];

    pub fn id(self) -> &'static str {
        match self {
            InspectionStage::ScanPass => "scan_pass",
            InspectionStage::Alternatives => "alternatives",
            InspectionStage::DetailRegeneration => "detail_regeneration",
            InspectionStage::Calibration => "calibration",
            InspectionStage::GroupReview => "group_review",
            InspectionStage::FixGeneration => "fix_generation",
            InspectionStage::RuleFit => "rule_fit",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            InspectionStage::ScanPass => "Scan passes",
            InspectionStage::Alternatives => "Alternatives",
            InspectionStage::DetailRegeneration => "Detail writing",
            InspectionStage::Calibration => "Calibration",
            InspectionStage::GroupReview => "Group review",
            InspectionStage::FixGeneration => "Fix writing",
            InspectionStage::RuleFit => "Rule fit",
        }
    }

    /// The effort this stage used before it was a setting.
    pub fn default_effort(self) -> &'static str {
        match self {
            InspectionStage::ScanPass => "high",
            InspectionStage::FixGeneration => "low",
            InspectionStage::Alternatives
            | InspectionStage::DetailRegeneration
            | InspectionStage::Calibration
            | InspectionStage::GroupReview
            | InspectionStage::RuleFit => "medium",
        }
    }

    /// The line under this stage's row when the stage is going away, so the owner does not set up
    /// an effort for a stage that will not run: the scan passes are the older finder's stage.
    pub fn removal_note(self) -> Option<&'static str> {
        match self {
            InspectionStage::ScanPass => {
                Some("This setting goes with the scan passes when #526 removes that stage.")
            }
            _ => None,
        }
    }

    pub fn from_id(id: &str) -> Option<InspectionStage> {
        InspectionStage::ALL.into_iter().find(|s| s.id() == id)
    }
}

// ── What a project saves ──────────────────────────────────────────────────────────────────────

/// A project's saved limits, raw. Absent from a project saved before limits existed (every
/// limit at its default). Values stay raw JSON so one that cannot be read is refused by name when
/// the limits are resolved, and never stops the project itself from loading.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedLimits {
    /// Run limits by [`LimitKey::id`]. A missing key is at its default; `null` is "not set" (only
    /// for an optional limit).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub run: BTreeMap<String, Value>,
    /// Automatic effort. Missing = on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automatic_effort: Option<Value>,
    /// The effort per tier when Automatic effort is off, by [`ModelTier::id`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tier_effort: BTreeMap<String, Value>,
    /// Each inspection stage's effort, by [`InspectionStage::id`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stage_effort: BTreeMap<String, Value>,
}

/// A saved limit that cannot be used, named in a plain sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitError {
    /// The setting's name as Settings shows it, or the unknown key.
    pub setting: String,
    /// The whole sentence, naming the setting and where to fix it.
    pub sentence: String,
}

impl fmt::Display for LimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.sentence)
    }
}

impl std::error::Error for LimitError {}

impl LimitError {
    fn new(setting: impl Into<String>, problem: impl fmt::Display) -> Self {
        let setting = setting.into();
        let sentence = format!(
            "The saved {setting} setting {problem}. Nothing was started. Set it again in \
             {SETTINGS_PLACE}."
        );
        Self { setting, sentence }
    }
}

fn effort_value(setting: &str, raw: &Value) -> Result<&'static str, LimitError> {
    raw.as_str()
        .and_then(|s| EFFORT_LEVELS.into_iter().find(|l| *l == s))
        .ok_or_else(|| {
            LimitError::new(
                setting,
                format_args!("is {raw}, which is not one of {}", EFFORT_LEVELS.join(", ")),
            )
        })
}

impl SavedLimits {
    /// Check every saved value and build the [`Limits`] a run reads. Fails closed: an unknown
    /// key, a value that is not a whole number or one outside its bounds is refused with a
    /// sentence naming the setting. It never falls back to the default.
    pub fn resolve(&self) -> Result<Limits, LimitError> {
        let mut limits = Limits::registry_defaults();
        for (id, raw) in &self.run {
            let Some(key) = LimitKey::from_id(id) else {
                return Err(LimitError::new(
                    format!("\"{id}\""),
                    "is not a limit this version of Camerata knows",
                ));
            };
            let spec = key.spec();
            let value = match raw {
                Value::Null => None,
                Value::Number(n) => match n.as_u64() {
                    Some(n) => Some(n),
                    None => {
                        return Err(LimitError::new(
                            spec.label,
                            format_args!("is {n}, which is not a whole number"),
                        ))
                    }
                },
                other => {
                    return Err(LimitError::new(
                        spec.label,
                        format_args!("is {other}, which is not a whole number"),
                    ))
                }
            };
            let checked = spec.check(value).map_err(|_| match value {
                None => LimitError::new(spec.label, "is blank, and it needs a number"),
                Some(n) => LimitError::new(
                    spec.label,
                    format_args!("is {n}, which is outside {} to {}", spec.min, spec.max),
                ),
            })?;
            limits.run.set(key, checked)?;
        }
        if let Some(raw) = &self.automatic_effort {
            limits.automatic_effort = raw.as_bool().ok_or_else(|| {
                LimitError::new("Automatic effort", format_args!("is {raw}, not on or off"))
            })?;
        }
        for (id, raw) in &self.tier_effort {
            let tier = ModelTier::from_id(id).ok_or_else(|| {
                LimitError::new(
                    format!("\"{id}\" effort"),
                    "is not a model tier this version of Camerata knows",
                )
            })?;
            let label = format!("{} effort", tier.label());
            limits.tier_effort.insert(tier, effort_value(&label, raw)?);
        }
        for (id, raw) in &self.stage_effort {
            let stage = InspectionStage::from_id(id).ok_or_else(|| {
                LimitError::new(
                    format!("\"{id}\" effort"),
                    "is not an inspection stage this version of Camerata knows",
                )
            })?;
            let label = format!("{} effort", stage.label());
            limits
                .stage_effort
                .0
                .insert(stage, effort_value(&label, raw)?);
        }
        Ok(limits)
    }

    /// [`Self::resolve`] for a project, whose per-unit budget is kept where it was before limits
    /// existed: the project's development run spend limit, in whole cents. A saved
    /// `per_unit_budget_dollars` in the map is ignored; the cents are the one source. Zero cents
    /// mean not set, as they always have. Cents that are not a whole number of dollars (set
    /// through the older route) are refused by name.
    pub fn resolve_for_project(
        &self,
        per_unit_budget_cents: Option<u64>,
        loop_guard: usize,
    ) -> Result<Limits, LimitError> {
        // The Loop guard is kept where it was before limits existed: the project's
        // `max_iterations`. The save never writes it into the map; a `loop_guard` found there
        // anyway is dropped before the rest is checked, so that field is the one source.
        let mut without_guard = self.clone();
        without_guard.run.remove(LimitKey::LoopGuard.id());
        let mut limits = without_guard.resolve()?;
        let guard = LimitKey::LoopGuard.spec();
        let guard_value = u64::try_from(loop_guard).unwrap_or(u64::MAX);
        guard.check(Some(guard_value)).map_err(|_| {
            LimitError::new(
                guard.label,
                format_args!(
                    "is {loop_guard}, which is outside {} to {}",
                    guard.min, guard.max
                ),
            )
        })?;
        limits.run.set(LimitKey::LoopGuard, Some(guard_value))?;
        let spec = LimitKey::PerUnitBudgetDollars.spec();
        let dollars = match per_unit_budget_cents {
            None | Some(0) => None,
            Some(cents) if cents % 100 != 0 => {
                return Err(LimitError::new(
                    spec.label,
                    format_args!(
                        "is {}.{:02} dollars, which is not a whole number of dollars",
                        cents / 100,
                        cents % 100
                    ),
                ))
            }
            Some(cents) => Some(cents / 100),
        };
        let checked = spec.check(dollars).map_err(|_| {
            LimitError::new(
                spec.label,
                format_args!(
                    "is {} dollars, which is outside {} to {}",
                    dollars.unwrap_or(0),
                    spec.min,
                    spec.max
                ),
            )
        })?;
        limits.run.set(LimitKey::PerUnitBudgetDollars, checked)?;
        Ok(limits)
    }
}

// ── The resolved limits a run reads ───────────────────────────────────────────────────────────

/// Every run limit's checked value. A limit that always has one (every limit but the budgets) is
/// a plain number here, so reading it can never fall back to anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RunValues {
    agents_at_once: u64,
    compiling_agents: u64,
    review_rounds: u64,
    loop_guard: u64,
    messages_per_agent: u64,
    open_questions: u64,
    agent_turns: u64,
    cli_turns: u64,
    cli_time_minutes: u64,
    cli_daily_tokens: u64,
    escalation_steps: u64,
    engagement_budget_dollars: Option<u64>,
    per_unit_budget_dollars: Option<u64>,
    scheduled_inspection_spend_dollars: Option<u64>,
    container_timeout_minutes: u64,
    work_in_progress: u64,
    usage_line_percent: u64,
    rename_limit: u64,
    importer_files: u64,
    batch_highlight_budget_seconds: u64,
}

/// A registry default that always has a value. The registry test
/// `only_the_budgets_are_not_set_by_default` keeps every key but the budgets set.
const fn required_default(default: Option<u64>) -> u64 {
    match default {
        Some(n) => n,
        // Unreachable for a key that is not a budget (the registry test above); the smallest
        // value any limit allows, never a silent "no limit".
        None => 1,
    }
}

impl RunValues {
    fn defaults() -> Self {
        let d = |k: LimitKey| required_default(k.spec().default);
        Self {
            agents_at_once: d(LimitKey::AgentsAtOnce),
            compiling_agents: d(LimitKey::CompilingAgents),
            review_rounds: d(LimitKey::ReviewRounds),
            loop_guard: d(LimitKey::LoopGuard),
            messages_per_agent: d(LimitKey::MessagesPerAgent),
            open_questions: d(LimitKey::OpenQuestions),
            agent_turns: d(LimitKey::AgentTurns),
            cli_turns: d(LimitKey::CliTurns),
            cli_time_minutes: d(LimitKey::CliTimeMinutes),
            cli_daily_tokens: d(LimitKey::CliDailyTokens),
            escalation_steps: d(LimitKey::EscalationSteps),
            engagement_budget_dollars: LimitKey::EngagementBudgetDollars.spec().default,
            per_unit_budget_dollars: LimitKey::PerUnitBudgetDollars.spec().default,
            scheduled_inspection_spend_dollars: LimitKey::ScheduledInspectionSpendDollars
                .spec()
                .default,
            container_timeout_minutes: d(LimitKey::ContainerTimeoutMinutes),
            work_in_progress: d(LimitKey::WorkInProgress),
            usage_line_percent: d(LimitKey::UsageLinePercent),
            rename_limit: d(LimitKey::RenameLimit),
            importer_files: d(LimitKey::ImporterFiles),
            batch_highlight_budget_seconds: d(LimitKey::BatchHighlightBudgetSeconds),
        }
    }

    fn get(&self, key: LimitKey) -> Option<u64> {
        match key {
            LimitKey::AgentsAtOnce => Some(self.agents_at_once),
            LimitKey::CompilingAgents => Some(self.compiling_agents),
            LimitKey::ReviewRounds => Some(self.review_rounds),
            LimitKey::LoopGuard => Some(self.loop_guard),
            LimitKey::MessagesPerAgent => Some(self.messages_per_agent),
            LimitKey::OpenQuestions => Some(self.open_questions),
            LimitKey::AgentTurns => Some(self.agent_turns),
            LimitKey::CliTurns => Some(self.cli_turns),
            LimitKey::CliTimeMinutes => Some(self.cli_time_minutes),
            LimitKey::CliDailyTokens => Some(self.cli_daily_tokens),
            LimitKey::EscalationSteps => Some(self.escalation_steps),
            LimitKey::EngagementBudgetDollars => self.engagement_budget_dollars,
            LimitKey::PerUnitBudgetDollars => self.per_unit_budget_dollars,
            LimitKey::ScheduledInspectionSpendDollars => self.scheduled_inspection_spend_dollars,
            LimitKey::ContainerTimeoutMinutes => Some(self.container_timeout_minutes),
            LimitKey::WorkInProgress => Some(self.work_in_progress),
            LimitKey::UsageLinePercent => Some(self.usage_line_percent),
            LimitKey::RenameLimit => Some(self.rename_limit),
            LimitKey::ImporterFiles => Some(self.importer_files),
            LimitKey::BatchHighlightBudgetSeconds => Some(self.batch_highlight_budget_seconds),
        }
    }

    /// Set a checked value. A blank value for a limit that needs one was already refused by
    /// [`LimitSpec::check`]; it is refused here again, by name, rather than stored.
    fn set(&mut self, key: LimitKey, value: Option<u64>) -> Result<(), LimitError> {
        let need = |v: Option<u64>| {
            v.ok_or_else(|| LimitError::new(key.spec().label, "is blank, and it needs a number"))
        };
        match key {
            LimitKey::AgentsAtOnce => self.agents_at_once = need(value)?,
            LimitKey::CompilingAgents => self.compiling_agents = need(value)?,
            LimitKey::ReviewRounds => self.review_rounds = need(value)?,
            LimitKey::LoopGuard => self.loop_guard = need(value)?,
            LimitKey::MessagesPerAgent => self.messages_per_agent = need(value)?,
            LimitKey::OpenQuestions => self.open_questions = need(value)?,
            LimitKey::AgentTurns => self.agent_turns = need(value)?,
            LimitKey::CliTurns => self.cli_turns = need(value)?,
            LimitKey::CliTimeMinutes => self.cli_time_minutes = need(value)?,
            LimitKey::CliDailyTokens => self.cli_daily_tokens = need(value)?,
            LimitKey::EscalationSteps => self.escalation_steps = need(value)?,
            LimitKey::EngagementBudgetDollars => self.engagement_budget_dollars = value,
            LimitKey::PerUnitBudgetDollars => self.per_unit_budget_dollars = value,
            LimitKey::ScheduledInspectionSpendDollars => {
                self.scheduled_inspection_spend_dollars = value
            }
            LimitKey::ContainerTimeoutMinutes => self.container_timeout_minutes = need(value)?,
            LimitKey::WorkInProgress => self.work_in_progress = need(value)?,
            LimitKey::UsageLinePercent => self.usage_line_percent = need(value)?,
            LimitKey::RenameLimit => self.rename_limit = need(value)?,
            LimitKey::ImporterFiles => self.importer_files = need(value)?,
            LimitKey::BatchHighlightBudgetSeconds => {
                self.batch_highlight_budget_seconds = need(value)?
            }
        }
        Ok(())
    }
}

/// A count as a `usize` (every limit's bounds fit one).
fn as_count(n: u64) -> usize {
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// The checked limits a run reads at its start. Built only by [`SavedLimits::resolve`] or
/// [`Limits::defaults`]; there is no way to build one from a bare number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    run: RunValues,
    automatic_effort: bool,
    tier_effort: BTreeMap<ModelTier, &'static str>,
    stage_effort: StageEfforts,
}

/// What one agent of a run may use, from the run's [`Limits`]: its turns on the API, and its
/// turns and wall-clock time on the Claude CLI. Only [`Limits::agent_limits`] builds one, so a
/// driver cannot be handed a bare number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentLimits {
    turns: usize,
    cli_turns: usize,
    cli_time: std::time::Duration,
}

impl AgentLimits {
    /// Agent turns: the most model turns one agent on the API takes.
    pub fn agent_turns(&self) -> usize {
        self.turns
    }

    /// CLI turns: the most turns one agent on the Claude CLI takes (its `--max-turns`).
    pub fn cli_turns(&self) -> usize {
        self.cli_turns
    }

    /// CLI time: the longest one agent on the Claude CLI may run before it is stopped.
    pub fn cli_time(&self) -> std::time::Duration {
        self.cli_time
    }
}

/// Batch highlight budget per file (#1023): how long a batch inspection may spend highlighting
/// one file to read its code tokens. Built by [`Limits::batch_highlight_budget`]; its default is
/// the registry's, what a batch run with no project (the `camerata inspect` command line and the
/// `camerata-check` binary) reads within.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BatchHighlightBudget {
    seconds: u64,
}

impl Default for BatchHighlightBudget {
    fn default() -> Self {
        Self {
            seconds: required_default(LimitKey::BatchHighlightBudgetSeconds.spec().default),
        }
    }
}

impl BatchHighlightBudget {
    /// The budget in whole seconds, as the setting holds it and the run record names it.
    pub fn seconds(&self) -> u64 {
        self.seconds
    }

    /// The budget per file.
    pub fn per_file(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.seconds)
    }
}

/// The effort each inspection stage asks for, from the run's [`Limits`]. The default is every
/// stage at the effort it used before it was a setting: what an inspection with no project (the
/// `camerata inspect` command line) runs with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageEfforts(BTreeMap<InspectionStage, &'static str>);

impl Default for StageEfforts {
    fn default() -> Self {
        Self(
            InspectionStage::ALL
                .into_iter()
                .map(|s| (s, s.default_effort()))
                .collect(),
        )
    }
}

impl StageEfforts {
    /// The effort `stage` asks for.
    pub fn get(&self, stage: InspectionStage) -> &'static str {
        // Every stage is in the map: the default fills all, and a save only replaces one.
        self.0
            .get(&stage)
            .copied()
            .unwrap_or_else(|| stage.default_effort())
    }
}

impl Limits {
    /// Every limit at the registry's default: what work with no project runs with. A disallowed
    /// method outside this module (`clippy.toml`): a run with a project reads
    /// `Project::limits()`, never this.
    pub fn defaults() -> Self {
        Self::registry_defaults()
    }

    fn registry_defaults() -> Self {
        Self {
            run: RunValues::defaults(),
            automatic_effort: true,
            tier_effort: ModelTier::ALL
                .into_iter()
                .map(|t| (t, DEFAULT_TIER_EFFORT))
                .collect(),
            stage_effort: StageEfforts::default(),
        }
    }

    /// A limit's value. `None` only for an optional limit that is not set.
    pub fn get(&self, key: LimitKey) -> Option<u64> {
        self.run.get(key)
    }

    /// Agents at once: the most governed runs holding an agent at the same time.
    pub fn agents_at_once(&self) -> usize {
        as_count(self.run.agents_at_once)
    }

    /// Agent turns: the most model turns one agent on the API takes.
    pub fn agent_turns(&self) -> usize {
        as_count(self.run.agent_turns)
    }

    /// CLI turns: the most turns one agent on the Claude CLI takes.
    pub fn cli_turns(&self) -> usize {
        as_count(self.run.cli_turns)
    }

    /// CLI time: the longest one agent on the Claude CLI may run.
    pub fn cli_time(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.run.cli_time_minutes.saturating_mul(60))
    }

    /// What each agent of a run may use: handed to every driver the run builds.
    pub fn agent_limits(&self) -> AgentLimits {
        AgentLimits {
            turns: self.agent_turns(),
            cli_turns: self.cli_turns(),
            cli_time: self.cli_time(),
        }
    }

    /// The Loop guard: how many revise passes one run's automatic checks may send its work back
    /// for before it stops.
    pub fn loop_guard(&self) -> usize {
        as_count(self.run.loop_guard)
    }

    /// Rename limit: the most removed and added files paired up to find renamed files when a
    /// re-inspection compares two commits.
    pub fn rename_limit(&self) -> u64 {
        self.run.rename_limit
    }

    /// Importer files: the most files that did not change a re-inspection also reads because they
    /// import a changed file (#791).
    pub fn importer_files(&self) -> u64 {
        self.run.importer_files
    }

    /// Batch highlight budget per file: how long a batch inspection may spend reading one file's
    /// code tokens (#1023).
    pub fn batch_highlight_budget(&self) -> BatchHighlightBudget {
        BatchHighlightBudget {
            seconds: self.run.batch_highlight_budget_seconds,
        }
    }

    /// The most one scheduled inspection may spend, in whole US dollars, or `None` while it is
    /// not set. It has no default: a schedule is not saved while it is `None` (#491), and a
    /// scheduled run with no limit is "Not run" (#496).
    pub fn scheduled_inspection_spend_dollars(&self) -> Option<u64> {
        self.run.scheduled_inspection_spend_dollars
    }

    /// The per-unit budget in whole US dollars, when set.
    pub fn per_unit_budget_dollars(&self) -> Option<u64> {
        self.run.per_unit_budget_dollars
    }

    pub fn automatic_effort(&self) -> bool {
        self.automatic_effort
    }

    pub fn tier_effort(&self, tier: ModelTier) -> &'static str {
        self.tier_effort
            .get(&tier)
            .copied()
            .unwrap_or(DEFAULT_TIER_EFFORT)
    }

    pub fn stage_effort(&self, stage: InspectionStage) -> &'static str {
        self.stage_effort.get(stage)
    }

    /// Each inspection stage's effort: handed to an inspection at its start.
    pub fn stage_efforts(&self) -> StageEfforts {
        self.stage_effort.clone()
    }

    /// These limits as a project saves them (every value written out).
    pub fn to_saved(&self) -> SavedLimits {
        SavedLimits {
            run: LimitKey::ALL
                .into_iter()
                .map(|k| {
                    (
                        k.id().to_string(),
                        self.get(k).map_or(Value::Null, Value::from),
                    )
                })
                .collect(),
            automatic_effort: Some(Value::Bool(self.automatic_effort)),
            tier_effort: self
                .tier_effort
                .iter()
                .map(|(t, e)| (t.id().to_string(), Value::from(*e)))
                .collect(),
            stage_effort: InspectionStage::ALL
                .into_iter()
                .map(|s| (s.id().to_string(), Value::from(self.stage_effort(s))))
                .collect(),
        }
    }

    /// These limits as the Settings screen reads them. Every tier offers every effort level here;
    /// the server narrows each tier's levels to the ones its model accepts.
    pub fn view(&self) -> LimitsView {
        let levels: Vec<String> = EFFORT_LEVELS.iter().map(|e| e.to_string()).collect();
        LimitsView {
            rows: LimitKey::ALL
                .into_iter()
                .map(|k| {
                    let s = k.spec();
                    LimitRowView {
                        key: k,
                        label: s.label.to_string(),
                        help: s.help.to_string(),
                        unit: s.unit.to_string(),
                        default: s.default,
                        min: s.min,
                        max: s.max,
                        value: self.get(k),
                        takes_effect: match s.read_by {
                            ReadBy::Code(_) => None,
                            ReadBy::NotYet(story) => Some(takes_effect_line(story)),
                        },
                    }
                })
                .collect(),
            automatic_effort: self.automatic_effort,
            tiers: ModelTier::ALL
                .into_iter()
                .map(|t| EffortRowView {
                    id: t.id().to_string(),
                    label: t.label().to_string(),
                    default: DEFAULT_TIER_EFFORT.to_string(),
                    value: self.tier_effort(t).to_string(),
                    options: levels.clone(),
                    note: None,
                })
                .collect(),
            stages: InspectionStage::ALL
                .into_iter()
                .map(|s| EffortRowView {
                    id: s.id().to_string(),
                    label: s.label().to_string(),
                    default: s.default_effort().to_string(),
                    value: self.stage_effort(s).to_string(),
                    options: levels.clone(),
                    note: s.removal_note().map(str::to_string),
                })
                .collect(),
            efforts: levels,
            tier_effort_takes_effect: Some(takes_effect_line(TIER_EFFORT_STORY)),
            refused: None,
        }
    }
}

// ── Wire shapes ───────────────────────────────────────────────────────────────────────────────

/// `GET /api/projects/:id/limits`: every limit with its default, help, bounds and saved value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitsView {
    pub rows: Vec<LimitRowView>,
    pub automatic_effort: bool,
    pub tiers: Vec<EffortRowView>,
    pub stages: Vec<EffortRowView>,
    /// Every effort level, lowest first.
    pub efforts: Vec<String>,
    /// Under Automatic effort and the per-tier pickers: when they take effect (nothing reads
    /// them until the coordinator lands).
    #[serde(default)]
    pub tier_effort_takes_effect: Option<String>,
    /// Set when the saved limits cannot be read: the sentence naming the setting. The rows then
    /// show the defaults, and no run starts until the limits are saved again.
    #[serde(default)]
    pub refused: Option<String>,
}

/// One run limit row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LimitRowView {
    pub key: LimitKey,
    pub label: String,
    pub help: String,
    pub unit: String,
    pub default: Option<u64>,
    pub min: u64,
    pub max: u64,
    pub value: Option<u64>,
    /// For a limit no code reads yet: "Takes effect when #N lands." `None` = read at the next
    /// run start.
    #[serde(default)]
    pub takes_effect: Option<String>,
}

/// One effort row (a tier or an inspection stage).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffortRowView {
    pub id: String,
    pub label: String,
    pub default: String,
    pub value: String,
    /// The effort levels this row's select offers: for a tier, only the levels its model
    /// accepts. Empty for a tier whose model takes no effort setting.
    #[serde(default)]
    pub options: Vec<String>,
    /// A line shown under the row, when it has one (a stage that is going away).
    #[serde(default)]
    pub note: Option<String>,
}

/// `POST /api/projects/:id/limits`: the whole set, as the Save limits button sends it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveLimitsReq {
    /// Every run limit by key; `None` = not set (optional limits only).
    pub run: BTreeMap<LimitKey, Option<u64>>,
    pub automatic_effort: bool,
    /// Effort per tier id.
    #[serde(default)]
    pub tier_effort: BTreeMap<String, String>,
    /// Effort per inspection stage id.
    #[serde(default)]
    pub stage_effort: BTreeMap<String, String>,
}

impl SaveLimitsReq {
    /// The request that puts every limit back to its default.
    pub fn defaults() -> Self {
        Self::from_limits(&Limits::registry_defaults())
    }

    /// The request that saves `limits` as they are.
    pub fn from_limits(limits: &Limits) -> Self {
        Self {
            run: LimitKey::ALL
                .into_iter()
                .map(|k| (k, limits.get(k)))
                .collect(),
            automatic_effort: limits.automatic_effort(),
            tier_effort: ModelTier::ALL
                .into_iter()
                .map(|t| (t.id().to_string(), limits.tier_effort(t).to_string()))
                .collect(),
            stage_effort: InspectionStage::ALL
                .into_iter()
                .map(|s| (s.id().to_string(), limits.stage_effort(s).to_string()))
                .collect(),
        }
    }

    /// Check the request and build the limits it saves: refused with the sentence naming the
    /// first setting that is out of its bounds.
    pub fn resolve(&self) -> Result<Limits, LimitError> {
        self.to_saved().resolve()
    }

    /// The request as a project saves it (unchecked; [`SavedLimits::resolve`] checks it).
    pub fn to_saved(&self) -> SavedLimits {
        SavedLimits {
            run: self
                .run
                .iter()
                .map(|(k, v)| (k.id().to_string(), v.map_or(Value::Null, Value::from)))
                .collect(),
            automatic_effort: Some(Value::Bool(self.automatic_effort)),
            tier_effort: self
                .tier_effort
                .iter()
                .map(|(t, e)| (t.clone(), Value::from(e.as_str())))
                .collect(),
            stage_effort: self
                .stage_effort
                .iter()
                .map(|(s, e)| (s.clone(), Value::from(e.as_str())))
                .collect(),
        }
    }
}

#[cfg(test)]
#[path = "limits/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "limits/inventory.rs"]
mod inventory;

#[cfg(test)]
#[path = "limits/guard_tests.rs"]
mod guard_tests;
