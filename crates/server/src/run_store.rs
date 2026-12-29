//! The run store: every inspection is saved part by part, so an interruption or a failed part
//! costs only that part. Zach, 2026-10-28: if a true failure happens (the AI service is down)
//! he must be able to re-trigger only that portion later, and "any interruption should cost
//! minutes, never the run" (after a laptop crash). The client export unlocks once everything is
//! complete.
//!
//! # Layout
//!
//! `<state dir>/runs/<run-id>/` (mode 0700: it holds model replies derived from client code, the
//! same sensitivity as the scan cache):
//!
//! * `run.json` - the [`RunRecord`]: the commit and tree state of every repo, the models, the rules
//!   fingerprint, the [`AiScanKey`], the engine version, the arguments the run was started with
//!   and the plan of parts with their status.
//! * `lock.json` - the process id and a heartbeat time, present only while a process works on the
//!   run ([`RunLock`]).
//! * `calls/<key>.json` - one file per distinct model request: every reply the run got for it, in
//!   the order it asked ([`journal`]).
//! * `batches/<key>-<n>.json` - one file per submitted Message Batch: its id the moment the submit
//!   returned, and its results once fetched.
//! * `rules/sha256-<hex>.json` - the rule snapshot: the parsed rules the run loaded, named by the
//!   rule digest its pin records. Every export reads its rules from it, never from the live
//!   library ([`rule_snapshot`]).
//!
//! Every file is written to a temporary name and renamed, so a process killed at any instant
//! leaves the previous complete file or the new complete file, never half of one.
//!
//! # The lock
//!
//! A process works on a run only while it holds the run's lock ([`RunLock`], below), and two
//! orders keep the lock honest (#644):
//!
//! * **The lock is taken before the record is read.** Every place that opens a run to change it
//!   ([`RunStore::open`], [`open_for_resume`], [`open_for_rerun`], [`record_release_from_app`],
//!   [`prune_runs`] and the recheck) takes the lock first and only then reads `run.json`, and
//!   the checks that decide whether the work may go ahead are made on that record. A record read
//!   before the lock could be one another worker was about to replace: the checks would pass on
//!   a run that no longer exists in that shape, and the first save would put the old record back
//!   over the other worker's.
//! * **`lock.json` is never removed when a lock is let go.** Its content is emptied while the
//!   lock is still held, and then the lock is released. An empty, unheld file reads as nothing
//!   working on the run; a file with content that nobody holds is a holder that ended without
//!   letting go (killed, crashed), which reads as stale and is taken over exactly as before.
//!   Removing the file is wrong in either order. Removed before the unlock, a reader finds no
//!   file while the holder still holds its lock, and a second taker creates a new file at the
//!   same path and locks that one while the first still holds the old one. Removed after the
//!   unlock, a second taker can lock the old file in between, and a third then creates a new file
//!   and locks it too: two holders of one run. A kept file is one file, so one lock. The file
//!   goes only with the delete of a whole run, always made under the run's lock with `run.json`
//!   removed first, so the run is no longer one anything can open: the cleanup's, and a project
//!   delete's or a checkout purge's (#815). Those two take the lock of every run folder they
//!   cover ([`lock_for_delete`]) before they remove anything, refuse the whole delete when any of
//!   those runs is live, and hold the locks until each folder is gone.
//! * **The cleanup locks only what it may delete.** The listed record rules a run out (not
//!   complete with no newer complete run of the same commits, or a client engagement's) without
//!   its lock; only a run the listing allows is locked, and then decided again on the record read
//!   under the lock. For the instant that lock is held, a resume of that run is refused as busy
//!   rather than waiting; asking again a moment later goes ahead.
//!
//! # How a resume works
//!
//! The pipeline is deterministic given the same model replies: the same code, the same prompts,
//! the same merge. A resume runs it again with the model seam ([`journal::JournalLlm`]) answering
//! from the stored replies. A reply that was stored as good is returned without a model call; a
//! call that failed, was never made, or whose reply a later step rejected goes to the model.
//! Merging, ranking, ordering and the report are therefore always recomputed from the stored
//! results, and a run resumed after a failure is the run that would have happened without it.
//!
//! The plan lists the stages of the run (per repo: tools, scan, calibration, alternatives, detail,
//! fix; then merge and export) and is written, every part pending, before any work starts. The
//! individual model calls of a stage are recorded as the stage reaches them, because how many
//! there are (files in a chunk, findings in a batch) depends on the stage before it.

mod earlier_link;
pub mod engine_pin;
pub mod figures;
pub mod inspection_date;
pub mod journal;
pub mod recheck;
mod resume_cost;
mod resume_latest;
pub mod rule_snapshot;
pub mod store_only;
pub(crate) mod tree_state;

pub use inspection_date::stamp_inspection_date;
pub use resume_latest::resolve_run_to_resume;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use camerata_api_types::inspection_estimate::EstimateKind;

use crate::scan_cache::AiScanKey;

/// The layout version of `run.json`. A run written by another version is not resumed.
pub const STORE_SCHEMA_VERSION: u32 = 1;

/// The fallback when the operating system's lock cannot be probed: a lock whose heartbeat is
/// older than this is stale, the process holding it is gone.
pub const STALE_HEARTBEAT_SECS: i64 = 45;

/// How often a running process refreshes its heartbeat.
pub const HEARTBEAT_EVERY: std::time::Duration = std::time::Duration::from_secs(5);

/// How many runs per project the cleanup keeps by default.
pub const DEFAULT_KEEP_RUNS: usize = 5;

/// What the engine is, for the "same engine" check of a resume: the crate version and the version
/// of the question the scan asks the model. A prompt change makes a stored reply an answer to an
/// older question, so the run is not resumed.
pub fn engine_version() -> String {
    format!(
        "{}+prompt{}",
        env!("CARGO_PKG_VERSION"),
        crate::ai_audit::AUDIT_PROMPT_SCHEMA_VERSION
    )
}

/// The folder every run of this user lives under.
pub fn runs_dir() -> PathBuf {
    crate::scan_cache::state_dir::dir().join("runs")
}

/// RFC 3339 UTC now, to the second.
fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

// ── Records ──────────────────────────────────────────────────────────────────────────────────

/// What a part of a run is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartKind {
    /// The mechanical tools and the dependency audit of a repo.
    Tools,
    /// The AI scan passes of a repo.
    Scan,
    /// Calibration of a repo's findings (severity, confidence and the hour estimates).
    Calibration,
    /// The recommendation of an alternative per rule.
    Alternatives,
    /// Regeneration of the full detail of a finding.
    Detail,
    /// The finding-specific fix text.
    Fix,
    /// The group reviewer (stage 2): one call per rule, run once for the whole report.
    GroupReview,
    /// Any other model call (the clone judge, the deep tier).
    Other,
    /// Merging, ranking and the report, recomputed from the stored results.
    Merge,
    /// The export.
    Export,
}

impl PartKind {
    /// The kind of a failed pass, from the name it was recorded under.
    pub fn of_pass_name(pass: &str) -> Self {
        let p = pass.to_ascii_lowercase();
        if p.contains("group review") {
            Self::GroupReview
        } else if p.contains("alternative") {
            Self::Alternatives
        } else if p.contains("hour estimation") || p.contains("calibrat") {
            Self::Calibration
        } else if p.contains("detail") {
            Self::Detail
        } else if p.contains("fix") {
            Self::Fix
        } else if p.contains("preview pass")
            || p.contains("taint pass")
            || p.contains("repository read")
            || p.contains("dependency")
        {
            Self::Tools
        } else if p.contains("clone") || p.contains("deep") || p.contains("deferred") {
            Self::Other
        } else {
            Self::Scan
        }
    }

    /// A short plain label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Tools => "mechanical tools",
            Self::Scan => "AI scan",
            Self::Calibration => "calibration and estimates",
            Self::Alternatives => "rule alternatives",
            Self::Detail => "finding detail",
            Self::Fix => "fix text",
            Self::GroupReview => "group review",
            Self::Other => "other model calls",
            Self::Merge => "merge and report",
            Self::Export => "export",
        }
    }

    /// True for a kind whose work is model calls.
    pub fn is_model_work(self) -> bool {
        !matches!(self, Self::Tools | Self::Merge | Self::Export)
    }
}

/// Where a part stands. Anything but `Done` is remaining work for a resume.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartStatus {
    Pending,
    Running,
    Done,
    Failed,
}

/// One part of the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PartRecord {
    pub id: String,
    /// The repo it belongs to; empty for a part of the whole run.
    #[serde(default)]
    pub repo: String,
    pub kind: PartKind,
    pub status: PartStatus,
    /// Model calls of this part whose reply is stored and good.
    #[serde(default)]
    pub calls_done: u32,
    /// Model calls of this part that failed or whose reply was set aside.
    #[serde(default)]
    pub calls_not_done: u32,
    #[serde(default)]
    pub updated_at: String,
    /// Why the part is not done, for the operator.
    #[serde(default)]
    pub note: Option<String>,
}

/// Where a run stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    /// A process is working on it, or was and died ([`Liveness`] tells which).
    Running,
    /// Every part is done and the export was written.
    Complete,
    /// The process finished but a part failed, did not run, or the export was refused.
    Incomplete,
}

/// A repo of the run as it stood when the run began.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoRecord {
    pub name: String,
    pub dir: String,
    pub commit: Option<String>,
    /// Whether the working tree was clean (no change and no untracked file) at the start.
    pub clean: bool,
    /// A digest of the tree state at the start (status and diff).
    pub tree_at_start: String,
    /// The same at the end of the last attempt. The inspection's own build step can leave files
    /// behind, so a resume accepts either.
    #[serde(default)]
    pub tree_at_end: Option<String>,
    /// The folder `dir` led to at the start, every link followed (#897). The release gate keeps it
    /// as an operator root beside `dir`, and a resume, a rerun or a recheck is refused when `dir`
    /// leads to another folder now. `None` in a run saved before #897: such a run is accepted only
    /// while `dir` has no link in it (see `check_repo_folder`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved: Option<String>,
}

/// The models and mode a run used.
///
/// `audit`, `calibration` and `fix` are the RESOLVED model ids (what each stage calls), so a
/// resume can tell that a default changed since the run was saved. Runs saved before that stored
/// the raw picks (possibly empty); they read back with [`Self::resolved`] false and are compared
/// by [`Self::matches_for_resume`] on what they did record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelsRecord {
    pub audit: String,
    pub calibration: String,
    pub fix: String,
    pub backend: String,
    pub mode: String,
    /// True when `calibration` and `fix` hold resolved ids. False (the serde default) for a run
    /// saved before they did.
    #[serde(default)]
    pub resolved: bool,
    /// The group reviewer's resolved id, so a resume keeps the model the run started on (no mixed
    /// models in one run's group review) even after the built-in default moves. Empty for a run
    /// saved before it was recorded; such a resume uses the current pick. Not part of
    /// [`Self::matches_for_resume`]: [`Self::hold_group_review_model`] keeps it when the resume
    /// names no model, and refuses a resume that names a different one.
    #[serde(default)]
    pub group_review: String,
    /// The finder the run started with, `agent` or `engine`, so a resume keeps it (a run keeps its
    /// finder for life) even after the project's setting changes. Empty for a run saved before it
    /// was recorded, which ran the engine finder. Not part of [`Self::matches_for_resume`], so
    /// older runs still resume: [`Self::hold_finder`] keeps it.
    #[serde(default)]
    pub finder: String,
    /// The agent finder's resolved model id when the run's finder is the agent finder, so a resume
    /// finishes the remaining pieces on the model the run started on even after the built-in
    /// default moves. Empty for an engine run and for a run saved before it was recorded.
    /// Not part of [`Self::matches_for_resume`]: [`Self::hold_finder_model`] keeps it.
    #[serde(default)]
    pub finder_model: String,
    /// The project's Excluded by agreement list (normalized) the run started with. Part of the
    /// run's resume identity: checkpointed pieces may hold findings in files a different list
    /// excludes (or lack ones it admits), so a resume with another list is refused. Empty for a
    /// run saved before it was recorded, which read every admitted file.
    #[serde(default)]
    pub scan_exclusions: Vec<String>,
    /// Whether the agent finder's rule index (#787, experimental) was on when the run started,
    /// so a resume reviews the remaining pieces the same way and replays the stored ones under
    /// the check they were answered under, whatever the project's setting is now. False (the
    /// serde default) for a run saved before it was recorded: no such run had the index on.
    /// Not part of [`Self::matches_for_resume`]: [`Self::hold_finder_rule_index`] keeps it.
    #[serde(default)]
    pub finder_rule_index: bool,
    /// Whether the run lists the app's calls and the server's addresses and compares them (#1776),
    /// so a resume finishes the remaining pieces the way the stored ones were done, whatever the
    /// environment says now. Written only when it is on. Not part of
    /// [`Self::matches_for_resume`]: [`Self::hold_compare_app_and_server`] keeps it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compare_app_and_server: bool,
    /// Set when that was switched on and the code showed nothing to compare: then
    /// `compare_app_and_server` is off again, because nothing was compared, and a resume still
    /// looks. Written only when it is so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub app_and_server_nothing_to_compare: bool,
    /// Whether the run compares the app with its database (#1776). Written only when it is on.
    /// Not part of [`Self::matches_for_resume`]: [`Self::hold_compare_app_and_database`] keeps it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compare_app_and_database: bool,
    /// Whether the run traces its open questions ([`crate::trace_questions`]). Written only when it
    /// is on. Not part of [`Self::matches_for_resume`]: [`Self::hold_trace_open_questions`] keeps
    /// it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub trace_open_questions: bool,
}

/// The agent finder's default model when a run saved without a recorded finder model started.
const LEGACY_FINDER_MODEL: &str = "claude-fable-5-2";

/// The word a finder is recorded as.
fn finder_word(finder: crate::ai_audit::agent_finder::FinderChoice) -> &'static str {
    match finder {
        crate::ai_audit::agent_finder::FinderChoice::Agent => "agent",
        crate::ai_audit::agent_finder::FinderChoice::Engine => "engine",
    }
}

impl ModelsRecord {
    /// The record for a run whose operator (or project) picked `model`, `calibration_model` and
    /// the fix model in `controls`: every id resolved exactly as the stages resolve it, so what
    /// is stored is what is called.
    pub fn from_picks(
        model: Option<&str>,
        calibration_model: Option<&str>,
        controls: &crate::cost_cap::RunControls,
        backend: &str,
        mode: &str,
    ) -> Self {
        let audit = crate::ai_audit::resolve_audit_model(model);
        let calibration = crate::ai_audit::resolve_calibration_model(calibration_model, &audit);
        let fix = controls
            .fix_model_for(Some(&audit), Some(&calibration))
            .map_or_else(|| calibration.clone(), str::to_string);
        Self {
            audit,
            calibration,
            fix,
            backend: backend.to_string(),
            mode: mode.to_string(),
            resolved: true,
            group_review: controls.group_review_model_for(),
            finder: finder_word(controls.finder).to_string(),
            finder_model: if controls.finder == crate::ai_audit::agent_finder::FinderChoice::Agent {
                controls.finder_model_for()
            } else {
                String::new()
            },
            scan_exclusions: controls.scope.patterns().to_vec(),
            finder_rule_index: controls.finder
                == crate::ai_audit::agent_finder::FinderChoice::Agent
                && controls.review.finder_rule_index,
            compare_app_and_server: controls.compares_app_and_server(),
            app_and_server_nothing_to_compare: false,
            compare_app_and_database: controls.compare_app_and_database,
            trace_open_questions: controls.traces_open_questions(),
        }
    }

    /// Hold a resumed agent finder run to the finder model it started with, and return the one
    /// line the resume pre-flight prints about it. An engine run has no finder model (`None`).
    /// A model the resume names itself (a flag or a project pick, not the built-in default) that
    /// differs from the recorded one is refused: the stored pieces came from the recorded model.
    /// A run saved before the model was recorded keeps the current pick, and the line says so.
    pub fn hold_finder_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Result<Option<String>, String> {
        if controls.finder != crate::ai_audit::agent_finder::FinderChoice::Agent {
            return Ok(None);
        }
        let recorded = self.finder_model.trim();
        let explicit = controls
            .finder_model
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty());
        if recorded.is_empty() {
            // A run saved before the model was recorded started on the default of that time,
            // Fable 5.2. With no explicit pick it keeps that model; an explicit pick stands.
            if explicit.is_some() {
                return Ok(Some(format!(
                    "The finder runs on {}: this run did not record a finder model.",
                    controls.finder_model_for()
                )));
            }
            controls.finder_model = Some(LEGACY_FINDER_MODEL.to_string());
            return Ok(Some(format!(
                "The finder stays on {LEGACY_FINDER_MODEL}, the model this run started on (it \
                 recorded none, and this was the default then)."
            )));
        }
        if let Some(pick) = explicit.filter(|m| *m != recorded) {
            return Err(format!(
                "this run's finder is on {recorded}, and this resume asks for {pick}. The stored \
                 finder pieces came from {recorded}, so resume it with the same model, or start \
                 a new run"
            ));
        }
        controls.finder_model = Some(recorded.to_string());
        Ok(Some(format!(
            "The finder stays on {recorded}, the model this run started with."
        )))
    }

    /// Hold a resumed run to the finder it started with, and return the run note when that
    /// differs from what the controls chose (the project's setting now). `agent` recorded gives
    /// the agent finder; anything else, the empty record of an older run included, gives the
    /// engine.
    pub fn hold_finder(&self, controls: &mut crate::cost_cap::RunControls) -> Option<String> {
        let recorded = if self.finder.trim() == "agent" {
            crate::ai_audit::agent_finder::FinderChoice::Agent
        } else {
            crate::ai_audit::agent_finder::FinderChoice::Engine
        };
        let differs = controls.finder != recorded;
        controls.finder = recorded;
        differs.then(|| {
            format!(
                "The finder stays on {}, the one this run started with.",
                finder_word(recorded)
            )
        })
    }

    /// Hold a resumed run to the rule index setting it started with (#787), and return the run
    /// note when that differs from what the controls chose (the project's setting now). Stored
    /// pieces are replayed under the check they were answered under: a piece answered from the
    /// whole checklist read no rule file, so checking it with the index on would leave every
    /// rule of it not completed on every resume. A run saved before the setting was recorded
    /// reads as off. Call it after [`Self::hold_finder`]: a run held to the engine reads no
    /// checklist, so the value is held but no note is returned (#885).
    pub fn hold_finder_rule_index(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let recorded = self.finder_rule_index;
        let differs = controls.review.finder_rule_index != recorded;
        controls.review.finder_rule_index = recorded;
        let reads_a_checklist =
            controls.finder == crate::ai_audit::agent_finder::FinderChoice::Agent;
        (differs && reads_a_checklist).then(|| {
            format!(
                "The rule index stays {}, the setting this run started with.",
                if recorded { "on" } else { "off" }
            )
        })
    }

    /// Hold a resumed run to comparing the app with its server, or not, as it started (#1776), and
    /// return the run note when that differs from what the controls chose. A stored piece holds
    /// its list or was never asked for one, so a switch part way would leave half a list. Call it
    /// after [`Self::hold_finder`]: the engine finder writes no list.
    pub fn hold_compare_app_and_server(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let recorded = self.compare_app_and_server || self.app_and_server_nothing_to_compare;
        let differs = controls.compares_app_and_server() != recorded;
        controls.compare_app_and_server = recorded;
        differs.then(|| {
            format!(
                "Comparing the app with its server stays {}, as this run started.",
                if recorded { "on" } else { "off" }
            )
        })
    }

    /// Hold a resumed run to comparing the app with its database, or not, as it started (#1776),
    /// and return the run note when that differs from what the controls chose.
    pub fn hold_compare_app_and_database(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let recorded = self.compare_app_and_database;
        let chosen = std::mem::replace(&mut controls.compare_app_and_database, recorded);
        (chosen != recorded).then(|| {
            format!(
                "Comparing the app with its database stays {}, as this run started.",
                if recorded { "on" } else { "off" }
            )
        })
    }

    /// Hold a resumed run to tracing its open questions, or not, as it started, and return the run
    /// note when that differs from what the controls chose. The stored parts were read with the
    /// files that belong to the setting, so a resume never mixes the two.
    pub fn hold_trace_open_questions(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let recorded = self.trace_open_questions;
        let differs = controls.traces_open_questions() != recorded;
        controls.trace_open_questions = recorded;
        differs.then(|| {
            format!(
                "Tracing the open questions stays {}, as this run started.",
                if recorded { "on" } else { "off" }
            )
        })
    }

    /// Hold a resumed run to the group review model it started with, and return the one line the
    /// resume pre-flight prints about it.
    ///
    /// `explicit` is the group review model the resume was explicitly given (the command line's
    /// `--group-review-model`, or a project setting that is not just the built-in default), if
    /// any. With none, the recorded model is kept whatever the default is now (no mixed models in
    /// one run's group review). With one that differs from the recorded model the resume is
    /// refused, exactly as a different scan, calibration or fix model is: the stored replies came
    /// from the recorded model.
    pub fn hold_group_review_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
        explicit: Option<&str>,
    ) -> Result<String, String> {
        let recorded = self.group_review.trim();
        if recorded.is_empty() {
            return Ok(format!(
                "Group review runs on {}: this run did not record a group review model.",
                controls.group_review_model_for()
            ));
        }
        if let Some(pick) = explicit.map(str::trim).filter(|m| !m.is_empty()) {
            if pick != recorded {
                return Err(format!(
                    "this run's group review is on {recorded}, and this resume asks for {pick}. \
                     The stored group review replies came from {recorded}, so resume it with \
                     the same model, or start a new run"
                ));
            }
        }
        controls.review.group_review_model = recorded.to_string();
        Ok(format!(
            "Group review stays on {recorded}, the model this run started with."
        ))
    }

    /// Whether a resume with `now` may reuse a run saved with `self`. A resolved record must be
    /// equal to `now` in its audit, calibration and fix models, its backend and its mode; the
    /// group review model is not compared here ([`Self::hold_group_review_model`] keeps it, and
    /// refuses an explicit different one). A record from before ids were resolved is compared on
    /// the audit model, the backend and the mode it recorded, and on a calibration or fix pick
    /// only when it recorded one (an empty raw pick said nothing about what ran).
    pub fn matches_for_resume(&self, now: &ModelsRecord) -> bool {
        if self.resolved {
            // The group review model is kept on resume, not compared (see `group_review`).
            return self.audit == now.audit
                && self.calibration == now.calibration
                && self.fix == now.fix
                && self.backend == now.backend
                && self.mode == now.mode;
        }
        let same_or_unrecorded = |saved: &str, now: &str| saved.is_empty() || saved == now;
        self.audit == now.audit
            && self.backend == now.backend
            && self.mode == now.mode
            && same_or_unrecorded(&self.calibration, &now.calibration)
            && same_or_unrecorded(&self.fix, &now.fix)
    }
}

/// Where a run was started, which decides where it can be resumed: the arguments saved with a run
/// are the shape of the place that started it (`camerata inspect`'s flags, or the cockpit's scan
/// request), and only that place can read them back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunOrigin {
    /// `camerata inspect`; resumed with `camerata inspect --resume`.
    #[default]
    Cli,
    /// The cockpit's scan job; resumed from the cockpit with "Run what remains".
    Cockpit,
    /// One pass of `camerata repeatability` on the Claude Code backend (#907): a measurement with
    /// no report, saved so its folder holds the list of the pass's Claude Code sessions. Nothing
    /// resumes, reruns or rechecks it and no project lists it; `camerata run delete-source` and a
    /// project's "Delete source" (which reaches every run covering its checkouts) remove its
    /// sessions.
    Repeatability,
    /// One inspection of `camerata prove-rule` on the Claude Code backend: a small made-up case
    /// with one rule selected. It is saved for the list of its sessions, like a pass of
    /// `camerata repeatability`, and is as little an inspection.
    RuleProof,
}

impl RunOrigin {
    /// A short plain label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Cli => "command line",
            Self::Cockpit => "cockpit",
            Self::Repeatability => "repeatability command",
            Self::RuleProof => "prove-rule command",
        }
    }

    /// A run of a measuring command: it has no report and nothing to carry on, so no resume,
    /// rerun, recheck, import, comparison or project list takes it.
    pub fn is_measurement(self) -> bool {
        matches!(self, Self::Repeatability | Self::RuleProof)
    }
}

/// Everything saved about one run except the model replies.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunRecord {
    pub schema: u32,
    pub run_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub status: RunStatus,
    /// Where the run was started (see [`RunOrigin`]); runs saved before this field are the command
    /// line's.
    #[serde(default)]
    pub origin: RunOrigin,
    /// The cockpit project the run was started in (its id); `None` for the command line's runs
    /// and for cockpit runs saved before this field. A cockpit run belongs to this project and to
    /// no other, whatever repos the two share.
    #[serde(default)]
    pub project_id: Option<String>,
    /// How many times a process has worked on the run: 1 for the first, 2 after one resume.
    pub attempt: u32,
    pub engine_version: String,
    /// The build, rule library and clone judge model the run started on (see [`engine_pin`]). `None`
    /// for a run saved before it was recorded, which cannot be resumed.
    #[serde(default)]
    pub pin: Option<engine_pin::EnginePin>,
    /// Each time the run's deterministic stages were rerun on another build with no model calls
    /// (#588), oldest first: the build that made the model work and the build that ran the
    /// checks. The pin above never changes, so a normal resume on another build stays refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reruns: Vec<engine_pin::RerunRecord>,
    /// The saved run this one was started again from (see [`NewRun::restarted_from`]); `None`
    /// for a run started from scratch and for runs saved before this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restarted_from: Option<String>,
    /// For a run of **Rescan changes**: the inspection it was computed from and the commits between
    /// ([`RunStore::start_rescan`]), so "Run what remains" ends as a rescan also after a crash. `None`
    /// for every other run and for a rescan saved before this field, which resumes as a full
    /// inspection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rescan: Option<crate::DeltaRetest>,
    /// The delivered inspection this run continues from (#416), written once before any model call
    /// ([`RunStore::record_earlier`]) and never changed: a resume keeps it and never picks a
    /// newer one. `None` for a first inspection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub earlier: Option<crate::reinspection::earlier::EarlierInspection>,
    /// When the inspection started, RFC 3339 in UTC (#780): the inspection date every surface of
    /// the package prints (the PDF cover and page footers, the workbook footers and Index, the
    /// manifest and README). Read once from the run clock ([`crate::run_clock`]) when the run is
    /// created and never changed: a resume, a rerun and a recheck keep it, so a run resumed on a
    /// later day still prints the day it started. `None` for a run saved before it was recorded;
    /// that run keeps the date its saved report already carries ([`stamp_inspection_date`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspection_started_at: Option<String>,
    /// Names the project (the repos together) so the cleanup and `latest` can find its runs.
    pub project_key: String,
    pub repos: Vec<RepoRecord>,
    pub models: ModelsRecord,
    pub rules_fingerprint: String,
    pub ai_scan_key: AiScanKey,
    /// The secret the run draws its prompt delimiter tokens from (hex). See
    /// [`crate::prompt_frame::with_seed`].
    pub nonce_seed: String,
    /// The arguments the run was started with, for the resume (opaque to the store).
    pub args: serde_json::Value,
    /// The pre-flight estimate of the whole run, when one was made.
    #[serde(default)]
    pub estimate_usd: Option<f64>,
    pub plan: Vec<PartRecord>,
    /// Why the last attempt ended incomplete, in plain words.
    #[serde(default)]
    pub incomplete_reasons: Vec<String>,
    /// Things worth knowing about how the run was worked that are not a failure (for example a
    /// model call made with no prompt seed in scope, which a resume cannot replay). Kept across
    /// attempts; each note appears once.
    #[serde(default)]
    pub notes: Vec<String>,
    /// Wall-clock segments: one per session that worked on the run (the first scan, then each
    /// resume), in order. A resume appends; an earlier segment is never changed. Operator-only
    /// figures, never exported. Empty for a run saved before this existed.
    #[serde(default)]
    pub segments: Vec<RunSegment>,
    /// The run finished every part and only the client release gate refused the export, pending
    /// the reviewer's decisions in the app (see [`RunRecord::export_held`]). On disk the status
    /// stays `incomplete`, so a build that does not know this field reads the run as before.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub export_held: bool,
    /// What the run was before a process opened it and marked it running, kept only for a run
    /// that was held or whose export alone was refused. The run is written `running` the moment a
    /// recheck opens it, so a kill or a failed final write would otherwise strand it as running:
    /// no longer held, not rechecked, resumable. While the run is running with no live process it
    /// is read by this settled state instead (fail closed). Every finish clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reopened_from: Option<ReopenedFrom>,
    /// Which of the other comparisons of two ends the run makes (#1808,
    /// [`RunStore::start_more_ends`]). Written only when one is on.
    #[serde(default, skip_serializing_if = "crate::more_ends::MoreEnds::is_off")]
    pub more_ends: crate::more_ends::MoreEnds,
    /// Whether the finding agent writes a text for each place of a problem
    /// ([`RunStore::start_text_per_place`]). Written only when it is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub text_per_place: bool,
    /// Whether any stage of the run ran with model redaction off, so a model read raw code and
    /// may have quoted a key in text it wrote. `Some(true)` is set on any start, resume or recheck
    /// with the switch off and never cleared (a refused attempt that restores `run.json` carries it
    /// over); an import reads it and marks the importing process, and changes no record; `Some(false)` is a run every process of
    /// which had it on; `None` is a run saved before this was recorded, which is treated as
    /// marked. While a process works on a run that is not `Some(false)`, model-written text is
    /// masked at the seal ([`crate::onboard::redact::mask_model_written`], #856 story 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_model_input: Option<bool>,
    /// The seal ([`report_seal`]) of the report whose package was last released from this run,
    /// once a recheck of the complete run opened it or a recheck's export was written (#646).
    /// Unlike the status it outlives a recheck that ends held, so every later recheck still knows
    /// a client holds a package: it carries the report version forward, writes no export over an
    /// existing file and keeps the released report. `None` for a run never rechecked after it
    /// was complete.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released_seal: Option<String>,
}

/// What a run that is marked running was before it was opened (see [`RunRecord::reopened_from`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReopenedFrom {
    /// Held for the owner's decisions: [`RunRecord::export_held`].
    Held,
    /// Only the export part failed and the record does not say why:
    /// [`RunRecord::export_part_failed_alone`].
    ExportRefused,
    /// Complete: every part done and the export written. A recheck of a complete run (#646)
    /// opens it; a kill or a failed final write leaves it complete ([`RunRecord::settled_complete`]).
    Complete,
}

/// One session's wall-clock time on a run: from the moment the process opened the run to the
/// moment it finished, failed, was cancelled or dropped it. Operator-only; never exported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSegment {
    /// Unix milliseconds when the session opened the run.
    pub started_unix_ms: u64,
    /// Unix milliseconds when the session ended.
    pub finished_unix_ms: u64,
    /// Milliseconds on a monotonic clock between the two, so a system clock change during the
    /// session does not distort it. It can be shorter than the wall-clock gap when the machine
    /// slept, because the monotonic clock does not count sleep.
    pub elapsed_ms: u64,
}

/// When this process opened the run: the start of the segment [`RunStore::end_segment`] closes.
struct Session {
    started_unix_ms: u64,
    started: std::time::Instant,
}

impl Session {
    fn begin() -> Self {
        Self {
            started_unix_ms: crate::stage_telemetry::now_unix_ms(),
            started: std::time::Instant::now(),
        }
    }

    /// The segment as it stands now: ends at this moment. The open segment is written with
    /// this at every save, so a session that is killed still leaves a segment whose end is the
    /// last save.
    fn segment_now(&self) -> RunSegment {
        let elapsed_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        RunSegment {
            started_unix_ms: self.started_unix_ms,
            finished_unix_ms: self.started_unix_ms.saturating_add(elapsed_ms),
            elapsed_ms,
        }
    }
}

/// What a process working on a run looks like from outside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liveness {
    /// No process works on it.
    None,
    /// A live process holds the lock.
    Live,
    /// A lock exists but its process is gone or its heartbeat is stale.
    Stale,
}

/// The state of a run for the operator and the cockpit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    Running,
    /// Marked running, but its process is gone: it was killed, crashed or the machine slept.
    Interrupted,
    Complete,
    Incomplete,
    /// Every part is done and only the client release gate refused the export: the owner decides
    /// the held rows in the app and exports there. Never written to disk as a status.
    ExportHeld,
}

impl RunRecord {
    /// The run's state given who is working on it.
    pub fn state(&self, liveness: Liveness) -> RunState {
        match self.status {
            RunStatus::Complete => RunState::Complete,
            RunStatus::Incomplete if self.export_held() => RunState::ExportHeld,
            RunStatus::Incomplete => RunState::Incomplete,
            RunStatus::Running => {
                if liveness == Liveness::Live {
                    RunState::Running
                } else {
                    // Left running with no process: a run that was held (or whose export alone
                    // was refused) reads as that, not as interrupted work.
                    match self.reopened_from {
                        Some(ReopenedFrom::Held) => RunState::ExportHeld,
                        Some(ReopenedFrom::ExportRefused) => RunState::Incomplete,
                        Some(ReopenedFrom::Complete) => RunState::Complete,
                        None => RunState::Interrupted,
                    }
                }
            }
        }
    }

    /// True when the run is complete: written complete, or left running by a recheck of a complete
    /// run (#646) that was killed or could not write its end, which leaves the run as it was.
    pub fn settled_complete(&self) -> bool {
        match self.status {
            RunStatus::Complete => true,
            RunStatus::Running => self.reopened_from == Some(ReopenedFrom::Complete),
            RunStatus::Incomplete => false,
        }
    }

    /// True when a client package was released from this run (#646): it is complete, or a recheck
    /// of it once complete recorded the released report ([`Self::released_seal`]) and has since
    /// ended held or refused. Decided from what outlives the held state, never the status alone.
    pub fn has_released_package(&self) -> bool {
        self.settled_complete() || self.released_seal.is_some()
    }

    /// True when every part is done and the client release gate refused the export for missing
    /// reviewer decisions alone, so the owner decides the held rows in the app and exports there.
    /// It is the flag a finish set, in the same write as the rest of the record, and nothing else.
    /// A run saved before the flag existed is NOT held, whatever shape it has: its gate refusal
    /// was never stored, so a secret in a path looks exactly like a missing decision. It reads as
    /// incomplete ([`Self::export_part_failed_alone`]) until `camerata inspect --recheck-saved`
    /// runs the gate again on a build that records why. Fail closed.
    pub fn export_held(&self) -> bool {
        match self.status {
            RunStatus::Incomplete => self.export_held,
            // Left running by a recheck that was killed or could not write its end: the state
            // it was opened from stands.
            RunStatus::Running => self.reopened_from == Some(ReopenedFrom::Held),
            RunStatus::Complete => false,
        }
    }

    /// The shape a gate refusal left in a build that did not record why: incomplete, no incomplete
    /// reason, the export part failed and every other part done. The record cannot say whether
    /// the refusal was for missing decisions, a secret or anything else, so the run is not held;
    /// a recheck runs the gate again and records the answer.
    pub fn export_part_failed_alone(&self) -> bool {
        if self.status == RunStatus::Running {
            return self.reopened_from == Some(ReopenedFrom::ExportRefused);
        }
        if self.status != RunStatus::Incomplete || !self.incomplete_reasons.is_empty() {
            return false;
        }
        let export_failed = self
            .plan
            .iter()
            .any(|p| p.kind == PartKind::Export && p.status == PartStatus::Failed);
        let mut non_export = self
            .plan
            .iter()
            .filter(|p| p.kind != PartKind::Export)
            .peekable();
        export_failed
            && non_export.peek().is_some()
            && non_export.all(|p| p.status == PartStatus::Done)
    }

    /// Parts a resume has to do: every part that is not done (pending, running, failed).
    pub fn remaining_parts(&self) -> Vec<&PartRecord> {
        self.plan
            .iter()
            .filter(|p| p.status != PartStatus::Done)
            .collect()
    }
}

// ── Files ────────────────────────────────────────────────────────────────────────────────────

/// Create `dir` (and parents) readable only by this user.
pub(crate) fn create_private_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// The temporary file one write to `path` goes through: beside `path` (so the rename stays inside
/// one folder and is atomic).
///
/// The name carries the process id AND a counter: two writers of one process (two threads, a
/// quarantine pass and a fresh call) writing the same record must not share a temporary file, or
/// their bytes interleave in it and the rename publishes a record neither wrote.
pub(crate) fn temp_path_for(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    dir.join(format!(
        ".{}.tmp-{}-{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Write `bytes` to `path` so a reader (or a crash) sees the old file or the new one, whole.
/// A write or rename that fails removes the temporary file: it holds the same content (model
/// replies or a report derived from client code) and must not be left behind.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = temp_path_for(path);
    let written = (|| {
        let mut file = std::fs::File::create(&tmp)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// The file in a run's folder that holds the run's sealed report: the whole report the app's
/// review screens read, so a command line run can be reviewed. Never part of an export.
pub const REPORT_FILE: &str = "report.json";

/// Write the sealed `report` as JSON to `path` (a temporary file in the same folder, then a
/// rename), readable by its owner only. It reads back as a [`crate::onboard::ScanReport`].
///
/// The rule candidate list (#616, [`crate::rule_fit::CANDIDATES_FILE`]) is written beside it, the
/// same way, from the same report: the operator's list of the finder-named ids no library rule
/// fits. It is derived from the report, so a failure to write it is not a failure to save.
pub fn write_report(path: &Path, report: &crate::onboard::SealedReport) -> std::io::Result<()> {
    let bytes = serde_json::to_vec(report).map_err(std::io::Error::other)?;
    write_atomic(path, &bytes)?;
    if let Some(dir) = path.parent() {
        let list = crate::rule_fit::RuleCandidateList::of(report);
        if let Ok(text) = serde_json::to_vec_pretty(&list) {
            let _ = write_atomic(&dir.join(crate::rule_fit::CANDIDATES_FILE), &text);
        }
    }
    Ok(())
}

/// The seal of a saved report: the SHA-256 (lowercase hex) of its `report.json` bytes (#646).
pub fn report_seal(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex(&Sha256::digest(bytes))
}

/// Where a run keeps a report version a recheck of the complete run replaced (#646): beside
/// `report.json`, named by its seal, so a later version never overwrites it.
pub fn kept_report_path(run_dir: &Path, seal: &str) -> PathBuf {
    run_dir.join(format!("report-{seal}.json"))
}

/// Keep the run's current `report.json` under its seal ([`kept_report_path`]) before a recheck of
/// the complete run replaces it (#646). The bytes must still be the report sealed `seal` (the one
/// the recheck read); a copy already kept is left as it is. Written readable by its owner only, in
/// one atomic write.
pub fn keep_report_version(run_dir: &Path, seal: &str) -> std::io::Result<PathBuf> {
    let bytes = std::fs::read(run_dir.join(REPORT_FILE))?;
    if report_seal(&bytes) != seal {
        return Err(std::io::Error::other(
            "the saved report changed since the recheck read it",
        ));
    }
    let kept = kept_report_path(run_dir, seal);
    if !kept.exists() {
        write_atomic(&kept, &bytes)?;
    }
    Ok(kept)
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

// ── The lock ─────────────────────────────────────────────────────────────────────────────────
//
// The lock on a run is the operating system's lock on `lock.json` (`File::try_lock`, an
// exclusive advisory lock): held by the process for as long as it keeps the file open, released
// by the kernel the instant the process ends, however it ends (SIGKILL, a crash, a power loss
// loses the lock with the machine), and kept through a laptop's sleep. That is what makes "is
// anything working on this run" a question with one answer and no race: two takers cannot both
// win, because the lock is taken by one system call, and a live process whose heartbeat fell
// behind (the laptop slept, the runtime was starved) still holds its lock and is not taken over.
// The file's content (the process id and a heartbeat time) is for the operator and for the
// fallback when the lock cannot be probed.

/// Where a test may step in while a lock is taken or let go ([`lock_hook`]). Outside tests the
/// points cost nothing: the hook is an empty function.
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LockPoint {
    /// The instant before this process takes the run's lock to work on it.
    BeforeTake,
    /// A reader found the lock not held and is about to read the file.
    FoundUnheld,
    /// A step of [`RunLock`]'s drop, named; `"unlocked"` is the last.
    DropStep(&'static str),
}

#[cfg(test)]
type LockHookFn = Box<dyn FnMut(LockPoint, &Path)>;

#[cfg(test)]
thread_local! {
    static LOCK_HOOK: std::cell::RefCell<Option<LockHookFn>> = const { std::cell::RefCell::new(None) };
}

/// Install `hook` on this thread: it is called at every [`LockPoint`] with the run's folder, and
/// is removed when the returned guard is dropped. Tests use it to put another process's write, or
/// a reader's look, at an exact point of the lock's protocol instead of racing for it.
#[cfg(test)]
pub(crate) fn set_lock_hook(hook: LockHookFn) -> LockHookGuard {
    LOCK_HOOK.with(|h| *h.borrow_mut() = Some(hook));
    LockHookGuard
}

#[cfg(test)]
pub(crate) struct LockHookGuard;

#[cfg(test)]
impl Drop for LockHookGuard {
    fn drop(&mut self) {
        LOCK_HOOK.with(|h| *h.borrow_mut() = None);
    }
}

/// Call this thread's test hook, if any. The hook is taken out while it runs, so what it does
/// (take a lock, drop one) does not call it again.
#[cfg(test)]
fn lock_hook(point: LockPoint, run_dir: &Path) {
    let taken = LOCK_HOOK.with(|h| h.borrow_mut().take());
    if let Some(mut hook) = taken {
        hook(point, run_dir);
        LOCK_HOOK.with(|h| {
            let mut slot = h.borrow_mut();
            if slot.is_none() {
                *slot = Some(hook);
            }
        });
    }
}

#[cfg(not(test))]
#[inline(always)]
fn lock_hook(_point: LockPoint, _run_dir: &Path) {}

/// `lock.json`: who is working on the run and when they last said so.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct LockFile {
    pid: u32,
    started_at: String,
    heartbeat_at: String,
}

/// True when a process with this id exists.
fn pid_is_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        std::process::Command::new("kill")
            .arg("-0")
            .arg(pid.to_string())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(true)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        true
    }
}

/// Open the lock file for the lock, creating it (private to this user) when it does not exist and
/// never truncating it: the content is the holder's to write once it holds the lock.
fn open_lock_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

/// Whether the file at `path` is locked by a live process: `Some(true)` when it is, `Some(false)`
/// when nothing holds it, `None` when the lock could not be probed (the file could not be opened
/// or the system refused the probe). The probe takes a shared lock for an instant, which an
/// exclusive holder refuses and which no holder is disturbed by.
fn os_lock_held(path: &Path) -> Option<bool> {
    let file = std::fs::OpenOptions::new().read(true).open(path).ok()?;
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = file.unlock();
            Some(false)
        }
        Err(std::fs::TryLockError::WouldBlock) => Some(true),
        Err(std::fs::TryLockError::Error(_)) => None,
    }
}

/// True when the lock file holds nothing: the lock was let go (or the file is gone).
fn lock_file_is_empty(path: &Path) -> bool {
    std::fs::metadata(path).map_or(true, |m| m.len() == 0)
}

/// Whether anything works on the run in `run_dir`.
pub fn liveness_of(run_dir: &Path) -> Liveness {
    let path = run_dir.join("lock.json");
    if !path.exists() {
        return Liveness::None;
    }
    match os_lock_held(&path) {
        Some(true) => return Liveness::Live,
        // Not held: an empty file is a lock let go, content is a holder that ended without
        // letting go. A taker that locked and wrote since the probe is live, so it is asked again.
        Some(false) => {
            lock_hook(LockPoint::FoundUnheld, run_dir);
            if lock_file_is_empty(&path) {
                return Liveness::None;
            }
            if os_lock_held(&path) == Some(true) {
                return Liveness::Live;
            }
            return Liveness::Stale;
        }
        None => {}
    }
    // The lock could not be probed: judge by the file's content.
    if lock_file_is_empty(&path) {
        return Liveness::None;
    }
    let Some(lock) = read_json::<LockFile>(&path) else {
        return Liveness::Stale;
    };
    liveness_from_content(&lock, chrono::Utc::now())
}

/// The fallback when the lock cannot be probed, judged at `now` from the file's content alone: the
/// holder is live when its process still exists and its heartbeat is at most
/// [`STALE_HEARTBEAT_SECS`] old; anything else (an old or unreadable heartbeat, a gone process)
/// is stale.
fn liveness_from_content(lock: &LockFile, now: chrono::DateTime<chrono::Utc>) -> Liveness {
    let fresh = chrono::DateTime::parse_from_rfc3339(&lock.heartbeat_at)
        .map(|t| (now - t.with_timezone(&chrono::Utc)).num_seconds())
        .map(|age| age <= STALE_HEARTBEAT_SECS)
        .unwrap_or(false);
    if fresh && pid_is_alive(lock.pid) {
        Liveness::Live
    } else {
        Liveness::Stale
    }
}

/// The lock a process holds on a run while it works: the operating system's lock on `lock.json`,
/// held for as long as this value lives. A heartbeat task refreshes the file's content; dropping
/// the lock stops the task, empties the file and then releases the lock, leaving the file where
/// it is.
pub struct RunLock {
    path: PathBuf,
    /// The open, locked file. The file itself is never removed (see the module docs).
    file: Arc<std::fs::File>,
    /// Set, under this mutex, when the lock is let go. A heartbeat write holds the mutex and
    /// writes nothing once it is set: a heartbeat task already running on another thread when it
    /// is aborted cannot write the holder back into the emptied file.
    released: Arc<Mutex<bool>>,
    heartbeat: Option<tokio::task::JoinHandle<()>>,
}

impl RunLock {
    /// Take the lock on `run_dir`. Refused while another process (or another handle in this one)
    /// holds it; a lock whose holder is gone is taken over at once, whatever its heartbeat says.
    pub fn acquire(run_dir: &Path) -> Result<Self, RunStoreError> {
        let path = run_dir.join("lock.json");
        let file = open_lock_file(&path).map_err(|e| RunStoreError::Io(e.to_string()))?;
        Self::take(path, file)
    }

    /// Take the lock on `file`, the lock file at `path` already opened ([`open_lock_file`]).
    fn take(path: PathBuf, file: std::fs::File) -> Result<Self, RunStoreError> {
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                let pid = read_json::<LockFile>(&path).map(|l| l.pid);
                return Err(RunStoreError::Busy(match pid {
                    Some(pid) => format!(
                        "this run is being worked on right now by process {pid}; wait for it \
                         to finish, or stop it first"
                    ),
                    None => "this run is being worked on right now".to_string(),
                }));
            }
            Err(std::fs::TryLockError::Error(e)) => {
                return Err(RunStoreError::Io(format!(
                    "could not lock {}: {e}",
                    path.display()
                )))
            }
        }
        let file = Arc::new(file);
        let released = Arc::new(Mutex::new(false));
        let started_at = now();
        let write = {
            let file = file.clone();
            let released = released.clone();
            move || {
                let released = released.lock().unwrap_or_else(|e| e.into_inner());
                if *released {
                    return;
                }
                let lock = LockFile {
                    pid: std::process::id(),
                    started_at: started_at.clone(),
                    heartbeat_at: now(),
                };
                if let Ok(bytes) = serde_json::to_vec(&lock) {
                    // In place, never by rename: the lock lives on this file, so the path must
                    // keep pointing at it.
                    let _ = write_in_place(&file, &bytes);
                }
            }
        };
        write();
        let heartbeat = tokio::runtime::Handle::try_current().ok().map(|h| {
            h.spawn(async move {
                loop {
                    tokio::time::sleep(HEARTBEAT_EVERY).await;
                    write();
                }
            })
        });
        Ok(Self {
            path,
            file,
            released,
            heartbeat,
        })
    }
}

/// Replace the content of the open `file` with `bytes`.
fn write_in_place(file: &std::fs::File, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::{Seek, Write};
    let mut handle = file;
    handle.set_len(0)?;
    handle.seek(std::io::SeekFrom::Start(0))?;
    handle.write_all(bytes)?;
    handle.flush()
}

impl Drop for RunLock {
    fn drop(&mut self) {
        if let Some(task) = self.heartbeat.take() {
            task.abort();
        }
        lock_hook(LockPoint::DropStep("heartbeat stopped"), dir_of(&self.path));
        {
            // Emptied while still held, and kept: see the module docs.
            let mut released = self.released.lock().unwrap_or_else(|e| e.into_inner());
            *released = true;
            let _ = self.file.set_len(0);
        }
        lock_hook(LockPoint::DropStep("emptied"), dir_of(&self.path));
        let _ = self.file.unlock();
        lock_hook(LockPoint::DropStep("unlocked"), dir_of(&self.path));
    }
}

/// The run folder a lock file is in.
fn dir_of(lock_path: &Path) -> &Path {
    lock_path.parent().unwrap_or(lock_path)
}

// ── Errors ───────────────────────────────────────────────────────────────────────────────────

/// Why the store could not do what was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStoreError {
    /// Another process is working on the run.
    Busy(String),
    /// A file could not be read or written.
    Io(String),
    /// No such run.
    NotFound(String),
    /// A resume was refused, with the plain reason.
    Refused(String),
    /// The run is complete; there is nothing to resume.
    AlreadyComplete(String),
}

impl std::fmt::Display for RunStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy(m)
            | Self::Io(m)
            | Self::NotFound(m)
            | Self::Refused(m)
            | Self::AlreadyComplete(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for RunStoreError {}

// ── The repo state ───────────────────────────────────────────────────────────────────────────

pub use tree_state::{tree_state, TreeState};

/// At most [`CHANGED_PATHS_NAMED`] of `paths`, then how many more.
fn named_changes(paths: &[String]) -> String {
    let shown = paths
        .iter()
        .take(CHANGED_PATHS_NAMED)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match paths.len().saturating_sub(CHANGED_PATHS_NAMED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// How many changed paths a resume refusal names.
const CHANGED_PATHS_NAMED: usize = 20;

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

// ── The store ────────────────────────────────────────────────────────────────────────────────

/// The prompt seed a run record holds (hex), as bytes.
pub(crate) fn decode_seed(hex: &str) -> [u8; crate::prompt_frame::NONCE_BYTES] {
    let mut out = [0u8; crate::prompt_frame::NONCE_BYTES];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(hex.get(i * 2..i * 2 + 2).unwrap_or("00"), 16).unwrap_or(0);
    }
    out
}

/// A run opened for work by this process.
pub struct RunStore {
    dir: PathBuf,
    state: Mutex<StoreState>,
    /// Held for the life of the store.
    _lock: RunLock,
    /// `run.json` as this process read it under the lock, before it changed anything; empty for
    /// a run this process created.
    run_json_as_opened: Vec<u8>,
    /// The open segment of this process's work on the run; taken when the segment is closed.
    session: Mutex<Option<Session>>,
    /// Set when the run is opened for a rerun of its deterministic stages (#588): the list the
    /// journal and the agent finder's twin record every reply the store did not hold in. `None`
    /// for every other run.
    rerun_misses: Option<store_only::StoreOnlyMisses>,
    /// The rerun this process is making, kept off the run until it reaches its end
    /// ([`RunStore::commit_rerun`]): a rerun that is refused is not one the run went through.
    pending_rerun: Mutex<Option<engine_pin::RerunRecord>>,
    /// The bytes of `run.json` as they were before this process opened the run, put back when the
    /// store is dropped unless [`RunStore::keep_changes`] was called: a recheck that is refused
    /// leaves the saved run as it found it.
    restore_on_drop: Mutex<Option<Vec<u8>>>,
    /// Called on every reply the provider itself gave this process (never a replay from the run's
    /// store): the run's health record counts only these ([`RunStore::on_provider_answer`]).
    answer_hooks: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
    /// Notes that stay on the run however this process ends ([`RunStore::keep_note`]): added to
    /// the record now and to the bytes put back on drop.
    kept_notes: Mutex<Vec<String>>,
}

pub(crate) struct StoreState {
    pub record: RunRecord,
    /// How many times each request key was asked in this attempt (the position of its reply).
    pub asked: std::collections::HashMap<String, usize>,
    /// The next free slot of each request's call file, for a fresh call to be stored in.
    pub next_slot: std::collections::HashMap<String, usize>,
    /// The slot whose reply was last handed back for each request key (a replay's stored reply
    /// or the fresh call just stored), so a caller that turns that reply down can name it.
    pub last_served: std::collections::HashMap<String, usize>,
    /// Call files read or written in this attempt.
    pub calls: std::collections::HashMap<String, journal::CallFile>,
    /// How many times each batch submission key was made in this attempt.
    pub submitted: std::collections::HashMap<String, usize>,
}

/// What to create a run from.
pub struct NewRun<'a> {
    pub project_key: String,
    pub repos: Vec<(String, PathBuf)>,
    pub models: ModelsRecord,
    pub ai_scan_key: AiScanKey,
    pub args: serde_json::Value,
    pub estimate_usd: Option<f64>,
    pub include_alternatives: bool,
    /// Where the run is started from.
    pub origin: RunOrigin,
    /// The cockpit project the run is started in (`None` for the command line).
    pub project_id: Option<String>,
    /// The build and rule library this run starts on, from [`engine_pin::EnginePin::for_run`].
    pub pin: engine_pin::EnginePin,
    /// The rule library the run loaded: the same set `pin`'s rule digest was computed over. It
    /// is kept in the run's folder ([`rule_snapshot`]) so every later export reads exactly these
    /// rules. `None` only when no rule library loaded (the pin's digest is then empty).
    pub rules: Option<&'a camerata_rules::RuleSet>,
    /// The saved run this one starts again ("Start again on this build", for a run another build
    /// started); `None` for a run started from scratch. The new run reuses none of its replies.
    pub restarted_from: Option<String>,
}

/// A fresh run id: the time, then six random hex digits.
fn new_run_id() -> String {
    let mut bytes = [0u8; 3];
    let _ = getrandom::getrandom(&mut bytes);
    format!(
        "{}-{}",
        chrono::Utc::now().format("%Y%m%dT%H%M%SZ"),
        hex(&bytes)
    )
}

/// The planned parts of a run: per repo, then the whole-run parts.
fn plan_for(repos: &[(String, PathBuf)], include_alternatives: bool) -> Vec<PartRecord> {
    let stamp = now();
    let mut plan = Vec::new();
    let mut part = |repo: &str, kind: PartKind| {
        plan.push(PartRecord {
            id: if repo.is_empty() {
                format!("{kind:?}").to_ascii_lowercase()
            } else {
                format!("{repo}:{}", format!("{kind:?}").to_ascii_lowercase())
            },
            repo: repo.to_string(),
            kind,
            status: PartStatus::Pending,
            calls_done: 0,
            calls_not_done: 0,
            updated_at: stamp.clone(),
            note: None,
        });
    };
    for (name, _) in repos {
        part(name, PartKind::Tools);
        part(name, PartKind::Scan);
        part(name, PartKind::Calibration);
        if include_alternatives {
            part(name, PartKind::Alternatives);
        }
        part(name, PartKind::Detail);
        part(name, PartKind::Fix);
    }
    // The group reviewer reads the final report once, after every repo's rows are in.
    part("", PartKind::GroupReview);
    part("", PartKind::Merge);
    part("", PartKind::Export);
    plan
}

impl RunStore {
    /// Call `hook` on every reply the provider itself gives this process through the run's
    /// journal (a call it made, a batch submitted, polled or fetched), and never on a reply it
    /// replays from what the run already holds. The run's health record links itself here, so a
    /// replay never reads as the provider being reachable (#582).
    pub fn on_provider_answer(&self, hook: Box<dyn Fn() + Send + Sync>) {
        self.answer_hooks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(hook);
    }

    /// The provider itself answered ([`Self::on_provider_answer`]).
    pub(crate) fn note_provider_answer(&self) {
        for hook in self
            .answer_hooks
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
        {
            hook();
        }
    }

    /// Begin a new run: the folder, the record with every part pending and the lock, all written
    /// before any work starts.
    ///
    /// The rule snapshot is written here, before the record, for the command line and the app
    /// alike: a run whose rules cannot be kept is not created, because it could never be
    /// exported.
    pub fn create(new: NewRun<'_>) -> Result<Arc<Self>, RunStoreError> {
        // The inspection date (#780), read once, before anything is saved: a fixed test clock that
        // cannot be read refuses the run rather than dating it by the system clock.
        crate::run_clock::check().map_err(|e| RunStoreError::Refused(e.to_string()))?;
        let inspection_started_at = crate::run_clock::now_rfc3339();
        let session = Session::begin();
        let run_id = new_run_id();
        let dir = runs_dir().join(&run_id);
        create_private_dir(&dir).map_err(|e| RunStoreError::Io(e.to_string()))?;
        create_private_dir(&dir.join("calls")).map_err(|e| RunStoreError::Io(e.to_string()))?;
        create_private_dir(&dir.join("batches")).map_err(|e| RunStoreError::Io(e.to_string()))?;
        if new.rules.is_none() && !new.pin.corpus_version.is_empty() {
            return Err(RunStoreError::Refused(
                "the run names a rule library but was not handed the rules to keep; the run \
                 was not started"
                    .to_string(),
            ));
        }
        if let Some(rules) = new.rules {
            let digest = rule_snapshot::write_in(&dir, rules).map_err(|e| {
                RunStoreError::Io(format!("the rules this run loaded could not be kept: {e}"))
            })?;
            if digest != new.pin.corpus_version {
                return Err(RunStoreError::Refused(format!(
                    "the rules kept with this run ({digest}) are not the rules its build \
                     recorded ({}); the run was not started",
                    new.pin.corpus_version
                )));
            }
        }
        let mut seed = [0u8; crate::prompt_frame::NONCE_BYTES];
        getrandom::getrandom(&mut seed).map_err(|e| RunStoreError::Io(e.to_string()))?;
        let repos = new
            .repos
            .iter()
            .map(|(name, path)| {
                let t = tree_state(path);
                RepoRecord {
                    name: name.clone(),
                    dir: path.to_string_lossy().into_owned(),
                    commit: t.commit,
                    clean: t.clean,
                    tree_at_start: t.digest,
                    tree_at_end: None,
                    resolved: t.resolved,
                }
            })
            .collect();
        let record = RunRecord {
            schema: STORE_SCHEMA_VERSION,
            run_id,
            created_at: now(),
            updated_at: now(),
            status: RunStatus::Running,
            origin: new.origin,
            project_id: new.project_id,
            attempt: 1,
            engine_version: engine_version(),
            pin: Some(new.pin),
            reruns: Vec::new(),
            released_seal: None,
            restarted_from: new.restarted_from,
            rescan: None,
            earlier: None,
            inspection_started_at: Some(inspection_started_at),
            project_key: new.project_key,
            repos,
            rules_fingerprint: new.ai_scan_key.directives_fingerprint.clone(),
            ai_scan_key: new.ai_scan_key,
            models: new.models,
            nonce_seed: hex(&seed),
            args: new.args,
            estimate_usd: new.estimate_usd,
            plan: plan_for(&new.repos, new.include_alternatives),
            incomplete_reasons: Vec::new(),
            notes: Vec::new(),
            segments: vec![session.segment_now()],
            export_held: false,
            reopened_from: None,
            more_ends: Default::default(),
            text_per_place: false,
            raw_model_input: crate::onboard::redact::note_run_model_redaction(Some(false)),
        };
        let lock = RunLock::acquire(&dir)?;
        let store = Arc::new(Self {
            dir,
            state: Mutex::new(StoreState {
                record,
                asked: Default::default(),
                next_slot: Default::default(),
                last_served: Default::default(),
                calls: Default::default(),
                submitted: Default::default(),
            }),
            _lock: lock,
            run_json_as_opened: Vec::new(),
            session: Mutex::new(Some(session)),
            rerun_misses: None,
            pending_rerun: Mutex::new(None),
            restore_on_drop: Mutex::new(None),
            answer_hooks: Mutex::new(Vec::new()),
            kept_notes: Mutex::new(Vec::new()),
        });
        store.persist()?;
        Ok(store)
    }

    /// Open an existing run to work on it again: takes the lock (refused while another live
    /// process holds it), starts the next attempt and marks the run running. The caller has
    /// already decided the resume is allowed ([`check_resume`]).
    pub fn open(run_id: &str) -> Result<Arc<Self>, RunStoreError> {
        Self::open_with(run_id, None)
    }

    /// [`Self::open`] for a rerun that answers from the store alone, without the checks of
    /// [`open_for_rerun`] on the build and the sources.
    #[cfg(test)]
    pub(crate) fn open_store_only(run_id: &str) -> Result<Arc<Self>, RunStoreError> {
        Self::open_with(run_id, Some(store_only::StoreOnlyMisses::new()))
    }

    fn open_with(
        run_id: &str,
        rerun_misses: Option<store_only::StoreOnlyMisses>,
    ) -> Result<Arc<Self>, RunStoreError> {
        let dir = runs_dir().join(run_id);
        let lock = lock_saved_run(&dir)?;
        let (record, bytes) = load_record_bytes(&dir)?;
        Self::open_locked(dir, lock, record, bytes, rerun_misses)
    }

    /// Open the run in `dir` with its `lock` already held, from the `record` (and the `bytes` it
    /// was read from) read under that lock.
    fn open_locked(
        dir: PathBuf,
        lock: RunLock,
        mut record: RunRecord,
        bytes: Vec<u8>,
        rerun_misses: Option<store_only::StoreOnlyMisses>,
    ) -> Result<Arc<Self>, RunStoreError> {
        // A run saved before #780 gets its inspection date now, in the same write that marks it
        // running, from what it already states; refused in plain words when nothing reads.
        inspection_date::fill_for_old_run(&mut record, &dir)?;
        // Remember what the run was, in the same write that marks it running.
        // A complete run's report is the one its released package was made from (#646): its seal
        // is recorded in this same write, so it outlives a recheck that ends held.
        if record.settled_complete() {
            if let Ok(bytes) = std::fs::read(dir.join(REPORT_FILE)) {
                record.released_seal = Some(report_seal(&bytes));
            }
        }
        record.reopened_from = if record.settled_complete() {
            Some(ReopenedFrom::Complete)
        } else if record.export_held() {
            Some(ReopenedFrom::Held)
        } else if record.export_part_failed_alone() {
            Some(ReopenedFrom::ExportRefused)
        } else {
            None
        };
        record.raw_model_input =
            crate::onboard::redact::note_run_model_redaction(record.raw_model_input);
        record.attempt += 1;
        record.status = RunStatus::Running;
        record.incomplete_reasons.clear();
        // This session's segment is on disk from the start; an earlier one is never touched.
        let session = Session::begin();
        record.segments.push(session.segment_now());
        let store = Arc::new(Self {
            dir,
            state: Mutex::new(StoreState {
                record,
                asked: Default::default(),
                next_slot: Default::default(),
                last_served: Default::default(),
                calls: Default::default(),
                submitted: Default::default(),
            }),
            _lock: lock,
            run_json_as_opened: bytes,
            session: Mutex::new(Some(session)),
            rerun_misses,
            pending_rerun: Mutex::new(None),
            restore_on_drop: Mutex::new(None),
            answer_hooks: Mutex::new(Vec::new()),
            kept_notes: Mutex::new(Vec::new()),
        });
        store.persist()?;
        Ok(store)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The list of replies a rerun needed and the store did not hold; `Some` only for a run
    /// opened by [`open_for_rerun`].
    pub fn rerun_misses(&self) -> Option<&store_only::StoreOnlyMisses> {
        self.rerun_misses.as_ref()
    }

    /// The rerun this process is making has reached its end with every reply served from the
    /// store: put it on the run (see [`RunRecord::reruns`]) and its note, and return it for the
    /// ledger. `None` when this process is not making a rerun, or already committed it.
    pub fn commit_rerun(&self) -> Option<engine_pin::RerunRecord> {
        let rerun = self
            .pending_rerun
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()?;
        self.add_note(&format!(
            "Rerun of the deterministic stages: the model work is build {} and the checks ran on \
             build {}, with no model calls.",
            rerun.model_build.short_commit().unwrap_or_default(),
            rerun.deterministic_build.short_commit().unwrap_or_default()
        ));
        self.lock_state().record.reruns.push(rerun.clone());
        let _ = self.persist();
        Some(rerun)
    }

    /// Put `bytes` (the run's `run.json` as it was before this process opened it) back when the
    /// store is dropped, unless [`Self::keep_changes`] is called first.
    pub fn restore_run_json_on_drop(&self, bytes: Vec<u8>) {
        *self
            .restore_on_drop
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(bytes);
    }

    /// [`Self::restore_run_json_on_drop`] with `run.json` as this process read it under the lock
    /// when it opened the run: a write another worker finished before the lock was taken is part
    /// of it, so it is never put back over. Does nothing for a run this process created: there was
    /// no `run.json` before it, and an empty one is never written.
    pub(crate) fn restore_run_json_as_opened_on_drop(&self) {
        if self.run_json_as_opened.is_empty() {
            return;
        }
        self.restore_run_json_on_drop(self.run_json_as_opened.clone());
    }

    /// The record as this process read it under the lock when it opened the run, before it
    /// changed anything. `None` for a run this process created.
    pub(crate) fn record_as_opened(&self) -> Option<RunRecord> {
        serde_json::from_slice(&self.run_json_as_opened).ok()
    }

    /// A note that stays on the run on every way out (#646): written to the record now, and added
    /// to the record put back on drop ([`Self::restore_run_json_on_drop`]) when the rest of the
    /// work is undone. Each note appears once.
    pub fn keep_note(&self, note: &str) {
        self.add_note(note);
        let mut kept = self.kept_notes.lock().unwrap_or_else(|e| e.into_inner());
        if !kept.iter().any(|n| n == note) {
            kept.push(note.to_string());
        }
    }

    /// The work of this process on the run is to stay: nothing is put back when it is dropped.
    pub fn keep_changes(&self) {
        self.restore_on_drop
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }

    /// A recheck of a held run is about to replace the run's saved report with one the release gate
    /// refuses for a reason that is not a missing decision. The run is written as one whose export
    /// was refused, in its own write and BEFORE the report is replaced, so a kill or a failed
    /// final write after the replacement cannot leave the newer report reading as held. Anything
    /// that was not held is left as it is.
    pub fn demote_held_to_export_refused(&self) -> Result<(), RunStoreError> {
        {
            let mut state = self.lock_state();
            if state.record.reopened_from != Some(ReopenedFrom::Held) {
                return Ok(());
            }
            state.record.reopened_from = Some(ReopenedFrom::ExportRefused);
        }
        self.persist()
    }

    /// A recheck of a complete run is about to replace the run's saved report with a version the
    /// release gate holds for decisions (#646). The run is written as held, in its own write and
    /// BEFORE the report is replaced, so a kill or a failed final write after the replacement
    /// leaves it reading held (a version not yet released), never complete with a report no client
    /// received. Anything not opened from complete is left as it is.
    pub fn hold_complete_before_replacing(&self) -> Result<(), RunStoreError> {
        {
            let mut state = self.lock_state();
            if state.record.reopened_from != Some(ReopenedFrom::Complete) {
                return Ok(());
            }
            state.record.reopened_from = Some(ReopenedFrom::Held);
        }
        self.persist()
    }

    /// The recheck of this saved run reached its end: put what ran again on the run (see
    /// [`RunRecord::reruns`]) and its note. Called once, after the report is saved. `export` is
    /// the package it wrote, `None` when the release gate held or refused it: a written export is
    /// named in the note and its report becomes the released one ([`RunRecord::released_seal`]).
    pub fn commit_recheck(
        &self,
        rerun: engine_pin::RerunRecord,
        export: Option<&Path>,
    ) -> Result<(), RunStoreError> {
        let redone = rerun.recheck.as_ref().map_or(0, |d| d.clone_parts.len());
        let asked: usize = rerun
            .recheck
            .as_ref()
            .map_or(0, |d| d.clone_parts.iter().map(|p| p.asked_again).sum());
        let mut note = format!(
            "Recheck of a saved run: the model work is build {}; the final checks and the export \
             ran on build {}; {redone} clone check part(s) were redone, {asked} call(s) made.",
            rerun.model_build.short_commit().unwrap_or_default(),
            rerun.deterministic_build.short_commit().unwrap_or_default(),
        );
        // A recheck of a complete run made a new sealed report version (#646).
        if let Some(v) = &rerun.version {
            note.push_str(&format!(
                " It sealed report version {}; the version it replaces (seal {}) is kept beside \
                 it.",
                v.number, v.replaces_seal
            ));
        }
        if let Some(export) = export {
            note.push_str(&format!(" Its export was written to {}.", export.display()));
        }
        // The judge calls are noted on their own when they are made ([`Self::keep_note`]).
        let released = export.and_then(|_| std::fs::read(self.dir.join(REPORT_FILE)).ok());
        {
            let mut state = self.lock_state();
            if let Some(bytes) = released {
                state.record.released_seal = Some(report_seal(&bytes));
            }
            if !state.record.notes.contains(&note) {
                state.record.notes.push(note);
            }
            state.record.reruns.push(rerun);
        }
        self.persist()
    }

    /// Where the run's stage checkpoints live: inside the run's own folder, so they go when the
    /// run goes.
    pub fn checkpoint_dir(&self) -> PathBuf {
        crate::checkpoint::checkpoint_dir_of(&self.dir)
    }

    /// Point the run's cost checkpoint at this run's folder, where each checkpoint is recorded
    /// ([`crate::cost_checkpoint::CHECKPOINT_FILE`]), and, when `controls` carries no pre-flight
    /// plan (a resume has none), start the projection from the checkpoint the earlier attempt
    /// left there. THE one place this is decided: the command line and the app's scan job both
    /// call it, so a resume at a raised limit still under the projection pauses before its first
    /// fresh piece on both, and the app's resume route can tell a checkpoint pause from the
    /// folder (`checkpoint_stopped`).
    pub fn arm_checkpoint(&self, controls: &mut crate::cost_cap::RunControls) {
        // A new run keeps the plan its pre-flight priced, so a resume can price the pieces it
        // leaves from the same figures (#576). A resume finds the plan already kept.
        if let Some(plan) = &controls.checkpoint.plan {
            plan.save_preflight(&self.dir);
        }
        if controls.checkpoint.plan.is_none() {
            controls.checkpoint.plan =
                crate::cost_checkpoint::CheckpointPlan::from_stored(&self.dir);
        }
        controls.checkpoint.run_folder = Some(self.dir.clone());
    }

    /// Keep the incremental-scan baseline the run started from. A resume starts from this one,
    /// not from the cache file an attempt since may have replaced, so the resumed scan covers the
    /// same files as the run it continues.
    pub fn save_prior_manifest(&self, manifest: &crate::scan_cache::ScanManifest) {
        if let Ok(bytes) = serde_json::to_vec(manifest) {
            let _ = write_atomic(&self.dir.join("prior_manifest.json"), &bytes);
        }
    }

    /// The baseline [`Self::save_prior_manifest`] kept, if the run started from one.
    pub fn load_prior_manifest(&self) -> Option<crate::scan_cache::ScanManifest> {
        read_json(&self.dir.join("prior_manifest.json"))
    }

    /// What every stored call of this run cost: the figure a spend limit counts up front on a
    /// resume ([`crate::cost_cap::RunControls::stored_spend_usd`]).
    pub fn stored_usd(&self) -> f64 {
        journal::stored_spend(&self.dir)
    }

    /// [`Self::stored_usd`], and what went to calls whose replies were not kept, for a resume that
    /// runs under the spend limit `limit`. With a limit, a
    /// stored reply whose cost cannot be worked out (no recorded figure, and no list price for
    /// its tokens) refuses the resume in plain words: the limit could not count the whole run,
    /// and counting that reply as nothing would let the run spend past it (#576). With no limit
    /// the figure only informs, and the resume says what it leaves out.
    pub fn stored_usd_for_limit(&self, limit: Option<f64>) -> Result<f64, String> {
        let spend = resume_cost::stored_spend(&self.dir);
        match (limit, spend.unpriced_sentence()) {
            (Some(limit), Some(why)) => Err(unpriced_refusal(&self.run_id(), limit, &why)),
            _ => Ok(spend.usd + spend.not_kept_usd),
        }
    }

    pub fn run_id(&self) -> String {
        self.lock_state().record.run_id.clone()
    }

    /// The record as it stands.
    pub fn record(&self) -> RunRecord {
        self.lock_state().record.clone()
    }

    /// [`ModelsRecord::hold_group_review_model`] for this run. A run saved before the group review
    /// model was recorded takes it from the group review replies it stored, so the resume reuses
    /// them; with none stored the current pick stands.
    pub fn hold_group_review_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
        explicit: Option<&str>,
    ) -> Result<String, String> {
        let mut models = self.record().models;
        if models.group_review.trim().is_empty() {
            if let Some(stored) = journal::stored_group_review_model(&self.dir) {
                models.group_review = stored;
            }
        }
        models.hold_group_review_model(controls, explicit)
    }

    /// [`ModelsRecord::hold_finder_model`] for this run.
    pub fn hold_finder_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Result<Option<String>, String> {
        self.record().models.hold_finder_model(controls)
    }

    /// Pin the rule fit model on a run whose pin has none (a run started before rule fit existed
    /// that a recheck has now had judged), so every later recheck asks on the same model. A run
    /// that already pins one, or has no pin, is left as it is.
    pub fn pin_rule_fit_model(&self, model: &str) -> Result<(), RunStoreError> {
        {
            let mut state = self.lock_state();
            match state.record.pin.as_mut() {
                Some(pin) if pin.rule_fit_model.trim().is_empty() && !model.trim().is_empty() => {
                    pin.rule_fit_model = model.trim().to_string();
                }
                _ => return Ok(()),
            }
        }
        self.persist()
    }

    /// [`engine_pin::EnginePin::hold_rule_fit_model`] for this run.
    pub fn hold_rule_fit_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        self.record()
            .pin
            .and_then(|pin| pin.hold_rule_fit_model(controls))
    }

    /// [`engine_pin::EnginePin::hold_clone_judge_model`] for this run. A run saved without a pin
    /// holds nothing (it cannot be resumed at all).
    pub fn hold_clone_judge_model(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        self.record()
            .pin
            .and_then(|pin| pin.hold_clone_judge_model(controls))
    }

    /// [`ModelsRecord::hold_finder`] for this run.
    pub fn hold_finder(&self, controls: &mut crate::cost_cap::RunControls) -> Option<String> {
        self.record().models.hold_finder(controls)
    }

    /// [`ModelsRecord::hold_compare_app_and_server`] for this run.
    pub fn hold_compare_app_and_server(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        self.record().models.hold_compare_app_and_server(controls)
    }

    /// [`ModelsRecord::hold_compare_app_and_database`] for this run.
    pub fn hold_compare_app_and_database(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        self.record().models.hold_compare_app_and_database(controls)
    }

    /// [`ModelsRecord::hold_trace_open_questions`] for this run.
    pub fn hold_trace_open_questions(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        self.record().models.hold_trace_open_questions(controls)
    }

    /// Save whether a run that compares the app with its server had something to compare (#1776), as
    /// its `report` says. A run with the comparison switched off keeps its record, and so does one
    /// whose record cannot be written now.
    pub fn note_app_and_server_compared(&self, report: &crate::onboard::ScanReport) {
        let compared = crate::app_server::stage::had_something_to_compare(report);
        {
            let models = &mut self.lock_state().record.models;
            if !(models.compare_app_and_server || models.app_and_server_nothing_to_compare) {
                return;
            }
            models.compare_app_and_server = compared;
            models.app_and_server_nothing_to_compare = !compared;
        }
        if let Err(e) = self.persist() {
            tracing::warn!(error = %e, "the run's record keeps the comparison as it began");
        }
    }

    /// Save what a new run rescans. Nothing is written for a run that is no rescan.
    pub(crate) fn start_rescan(
        &self,
        rescan: Option<&crate::DeltaRetest>,
    ) -> Result<(), RunStoreError> {
        if rescan.is_none() {
            return Ok(());
        }
        self.lock_state().record.rescan = rescan.cloned();
        self.persist()
    }

    /// Save which of the other comparisons of two ends a new run makes (#1808). Nothing is written
    /// while all of them are off.
    pub fn start_more_ends(&self, on: crate::more_ends::MoreEnds) -> Result<(), RunStoreError> {
        if on.is_off() {
            return Ok(());
        }
        self.lock_state().record.more_ends = on;
        self.persist()
    }

    /// Hold a resumed run to the other comparisons of two ends it started with (#1808), and return
    /// the run note when that differs from what the controls chose.
    pub fn hold_more_ends(&self, controls: &mut crate::cost_cap::RunControls) -> Option<String> {
        controls.more_ends.hold(self.record().more_ends)
    }

    /// Save that a new run asks the finding agent for a text for each place. Nothing is written
    /// while it does not.
    pub fn start_text_per_place(&self, on: bool) -> Result<(), RunStoreError> {
        if !on {
            return Ok(());
        }
        self.lock_state().record.text_per_place = true;
        self.persist()
    }

    /// Hold a resumed run to asking for a text for each place, or not, as it started, and return
    /// the run note when that differs from what the controls chose. The stored replies answer the
    /// instructions they were asked with, so a resume never mixes the two.
    pub fn hold_text_per_place(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        let recorded = self.record().text_per_place;
        let differs = controls.writes_text_per_place() != recorded;
        controls.text_per_place = recorded;
        differs.then(|| {
            format!(
                "A text for each place of a finding stays {}, as this run started.",
                if recorded { "on" } else { "off" }
            )
        })
    }

    /// [`ModelsRecord::hold_finder_rule_index`] for this run.
    pub fn hold_finder_rule_index(
        &self,
        controls: &mut crate::cost_cap::RunControls,
    ) -> Option<String> {
        self.record().models.hold_finder_rule_index(controls)
    }

    /// The secret the prompt tokens of this run are drawn from.
    pub fn nonce_seed(&self) -> [u8; crate::prompt_frame::NONCE_BYTES] {
        let hex = self.lock_state().record.nonce_seed.clone();
        decode_seed(&hex)
    }

    /// Record a note on the run (once: the same text is not added twice) and write the record.
    /// Returns whether the note is new.
    pub fn add_note(&self, note: &str) -> bool {
        match self.try_add_note(note) {
            Ok(new) => new,
            Err(e) => {
                tracing::warn!(error = %e, "the run's record could not be saved with a note");
                true
            }
        }
    }

    /// [`Self::add_note`] that says when the record could not be written.
    pub fn try_add_note(&self, note: &str) -> Result<bool, RunStoreError> {
        {
            let mut state = self.lock_state();
            if state.record.notes.iter().any(|n| n == note) {
                return Ok(false);
            }
            state.record.notes.push(note.to_string());
        }
        self.persist().map(|()| true)
    }

    pub(crate) fn lock_state(&self) -> std::sync::MutexGuard<'_, StoreState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Close this process's wall-clock segment of the run, once: its end is now. The segment has
    /// been on the record since the session opened (and its end refreshed at every save, see
    /// [`Self::persist`]), so a killed session leaves one too. Called by [`Self::finish`] and,
    /// for a session that never reaches it (the job failed or was cancelled, the command line
    /// returned an error), when the store is dropped. A later call does nothing.
    pub fn end_segment(&self) {
        let Some(session) = self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        else {
            return;
        };
        if let Some(last) = self.lock_state().record.segments.last_mut() {
            *last = session.segment_now();
        }
        let _ = self.persist();
    }

    /// Take this session's segment off the record, for a session that did no work (a resume
    /// refused before its first call). Earlier sessions' segments stay. Does nothing once the
    /// segment is closed.
    pub fn discard_segment(&self) {
        let taken = self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if taken.is_some() {
            self.lock_state().record.segments.pop();
            let _ = self.persist();
        }
    }

    /// Write `run.json`.
    pub fn persist(&self) -> Result<(), RunStoreError> {
        let mut state = self.lock_state();
        state.record.updated_at = now();
        // While the session is open its segment ends at this save.
        if let Some(session) = self
            .session
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
        {
            if let Some(last) = state.record.segments.last_mut() {
                *last = session.segment_now();
            }
        }
        let bytes = serde_json::to_vec_pretty(&state.record)
            .map_err(|e| RunStoreError::Io(e.to_string()))?;
        write_atomic(&self.dir.join("run.json"), &bytes)
            .map_err(|e| RunStoreError::Io(e.to_string()))
    }

    /// Save `limit` as the spend limit in the arguments the run was started with, and write the
    /// record. A resume names the limit it runs under; later resumes read it back from here. The
    /// command line's arguments and the app's request both keep it as `max_cost_usd`. Call it
    /// only once every refusal of the resume has passed (#746), so a refused resume saves
    /// nothing. `None`, or the limit already saved, writes nothing.
    pub fn save_spend_limit(&self, limit: Option<f64>) -> Result<(), RunStoreError> {
        let Some(limit) = limit else {
            return Ok(());
        };
        {
            let mut state = self.lock_state();
            if state.record.args["max_cost_usd"].as_f64() == Some(limit) {
                return Ok(());
            }
            if let Some(args) = state.record.args.as_object_mut() {
                args.insert("max_cost_usd".to_string(), serde_json::json!(limit));
            }
        }
        self.persist()
    }

    /// Move a part to `status`, writing the record.
    pub fn set_part(&self, repo: &str, kind: PartKind, status: PartStatus, note: Option<String>) {
        {
            let mut state = self.lock_state();
            for part in state
                .record
                .plan
                .iter_mut()
                .filter(|p| p.kind == kind && (repo.is_empty() || p.repo == repo))
            {
                // A finished part is never moved back by a late "running".
                if part.status == PartStatus::Done && status == PartStatus::Running {
                    continue;
                }
                part.status = status;
                part.updated_at = now();
                part.note.clone_from(&note);
            }
        }
        let _ = self.persist();
    }

    /// Mark a part running the first time it is reached in this attempt.
    pub(crate) fn part_started(&self, repo: &str, kind: PartKind) {
        let needs = {
            let state = self.lock_state();
            state
                .record
                .plan
                .iter()
                .filter(|p| p.kind == kind && (repo.is_empty() || p.repo == repo))
                .any(|p| p.status != PartStatus::Running && p.status != PartStatus::Done)
        };
        if needs {
            self.set_part(repo, kind, PartStatus::Running, None);
        }
    }

    /// Record the working-tree state at the end of an attempt, so a resume accepts the tree the
    /// run itself left behind.
    pub fn record_tree_end(&self) {
        let _ = self.try_record_tree_end();
    }

    /// [`Self::record_tree_end`] that says when the record could not be written.
    pub fn try_record_tree_end(&self) -> Result<(), RunStoreError> {
        {
            let mut state = self.lock_state();
            for repo in &mut state.record.repos {
                repo.tree_at_end = Some(tree_state(Path::new(&repo.dir)).digest);
            }
        }
        self.persist()
    }

    /// The end of an attempt: sets aside replies a later step rejected, decides which parts are
    /// done, and marks the run complete or incomplete.
    pub fn finish(&self, outcome: &FinishOutcome) {
        let _ = self.finish_checked(outcome);
    }

    /// [`Self::finish`] that says when the run's record could not be written. The status, the
    /// reasons and the held flag are one record and one write, so a run is never left half
    /// described.
    pub fn finish_checked(&self, outcome: &FinishOutcome) -> Result<(), RunStoreError> {
        self.end_segment();
        journal::quarantine_rejected(self, &outcome.failures);
        journal::count_calls(self);
        {
            let mut state = self.lock_state();
            let stamp = now();
            let failed_kinds: Vec<(String, PartKind)> = outcome
                .failures
                .iter()
                .filter(|f| !f.scope_note)
                .map(|f| (f.repo.clone(), PartKind::of_pass_name(&f.pass)))
                .collect();
            let not_run_kinds: Vec<(String, PartKind)> = outcome
                .not_run
                .iter()
                .map(|n| (n.repo.clone(), PartKind::of_pass_name(&n.pass)))
                .collect();
            for part in &mut state.record.plan {
                let matches = |list: &[(String, PartKind)]| {
                    // A part of the whole run (the group reviewer) has no repo of its own: a
                    // failure of its kind in any repo is its.
                    list.iter().any(|(repo, kind)| {
                        *kind == part.kind
                            && (repo.is_empty() || part.repo.is_empty() || *repo == part.repo)
                    })
                };
                let status = if part.kind == PartKind::Export {
                    if outcome.export_written {
                        PartStatus::Done
                    } else {
                        PartStatus::Failed
                    }
                } else if matches(&failed_kinds) {
                    PartStatus::Failed
                } else if matches(&not_run_kinds) {
                    PartStatus::Pending
                } else if outcome.scan_reached_end || part.status == PartStatus::Done {
                    PartStatus::Done
                } else {
                    part.status
                };
                part.status = status;
                part.updated_at.clone_from(&stamp);
                part.note = match status {
                    PartStatus::Failed => outcome
                        .failures
                        .iter()
                        .find(|f| {
                            !f.scope_note
                                && PartKind::of_pass_name(&f.pass) == part.kind
                                && (f.repo.is_empty()
                                    || part.repo.is_empty()
                                    || f.repo == part.repo)
                        })
                        .map(|f| format!("{}: {}", f.pass, f.class)),
                    _ => None,
                };
            }
            state.record.status = if outcome.complete {
                RunStatus::Complete
            } else {
                RunStatus::Incomplete
            };
            state
                .record
                .incomplete_reasons
                .clone_from(&outcome.incomplete_reasons);
            // Held only when nothing failed, nothing was left unrun and no reason remains.
            state.record.reopened_from = None;
            state.record.export_held = outcome.export_held
                && !outcome.complete
                && outcome.incomplete_reasons.is_empty()
                && outcome.failures.iter().all(|f| f.scope_note)
                && outcome.not_run.is_empty();
        }
        self.try_record_tree_end()
    }
}

impl Drop for RunStore {
    /// A session that ended without [`RunStore::finish`] (a failed or cancelled job, an error
    /// return) still records the end of its segment.
    fn drop(&mut self) {
        self.end_segment();
        let saved = self
            .restore_on_drop
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(mut bytes) = saved {
            // The notes kept on every way out go back with the record ([`Self::keep_note`]).
            // So does the mark that a stage of this process ran with model redaction off: it is
            // never cleared, so a refused attempt that set it leaves it set (#856 story 3).
            let marked = self
                .state
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .record
                .raw_model_input
                == Some(true);
            if marked {
                if let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    v["raw_model_input"] = serde_json::Value::Bool(true);
                    if let Ok(with_mark) = serde_json::to_vec_pretty(&v) {
                        bytes = with_mark;
                    }
                }
            }
            let kept =
                std::mem::take(&mut *self.kept_notes.lock().unwrap_or_else(|e| e.into_inner()));
            if !kept.is_empty() {
                if let Ok(mut v) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    if !v["notes"].is_array() {
                        v["notes"] = serde_json::json!([]);
                    }
                    if let Some(notes) = v["notes"].as_array_mut() {
                        for note in kept {
                            if !notes.iter().any(|n| n.as_str() == Some(note.as_str())) {
                                notes.push(serde_json::Value::String(note));
                            }
                        }
                    }
                    if let Ok(with_notes) = serde_json::to_vec_pretty(&v) {
                        bytes = with_notes;
                    }
                }
            }
            let _ = write_atomic(&self.dir.join("run.json"), &bytes);
        }
    }
}

/// What the end of an attempt looked like, from the report.
#[derive(Debug, Clone, Default)]
pub struct FinishOutcome {
    /// Every failed pass of the report.
    pub failures: Vec<FinishFailure>,
    /// Every pass that did not run (spend limit, outage stop).
    pub not_run: Vec<FinishNotRun>,
    /// Whether the scan ran to its end (false when the process stopped before the report).
    pub scan_reached_end: bool,
    pub export_written: bool,
    /// Whether the run is complete: no failed part, nothing not run, export written.
    pub complete: bool,
    pub incomplete_reasons: Vec<String>,
    /// The release gate alone refused the export of a run whose every part is done.
    pub export_held: bool,
}

/// One failed pass of the report, as the store needs it.
#[derive(Debug, Clone)]
pub struct FinishFailure {
    pub repo: String,
    pub pass: String,
    /// The failure class as text (`transport`, `content` ...).
    pub class: String,
    pub files: Vec<String>,
    pub scope_note: bool,
    /// The stage records each rejected reply itself, at the point of rejection
    /// ([`journal::reject_reply`]), so the blanket set-aside of a failed part must not touch its
    /// other replies: the ones that parsed stay good and replay on a resume.
    pub per_reply_rejections: bool,
}

/// One pass that did not run.
#[derive(Debug, Clone)]
pub struct FinishNotRun {
    pub repo: String,
    pub pass: String,
}

fn no_saved_run(dir: &Path) -> RunStoreError {
    RunStoreError::NotFound(format!(
        "no saved run at {} (or its record could not be read)",
        dir.display()
    ))
}

/// Take the lock on the saved run in `dir`, before anything of the run is read (see the module
/// docs). A folder with no record is refused as no saved run, and no lock file is made in it.
fn lock_saved_run(dir: &Path) -> Result<RunLock, RunStoreError> {
    if !dir.join("run.json").is_file() {
        return Err(no_saved_run(dir));
    }
    lock_hook(LockPoint::BeforeTake, dir);
    let path = dir.join("lock.json");
    // The folder can be deleted between the look above and here (a delete of the whole run): that
    // is no saved run, the same answer as above, and nothing is made in its place.
    let file = match open_lock_file(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(no_saved_run(dir)),
        Err(e) => return Err(RunStoreError::Io(e.to_string())),
    };
    RunLock::take(path, file)
}

/// What a delete of a whole run folder holds while it removes it ([`lock_for_delete`]).
pub enum DeleteLock {
    /// The run's lock, held: nothing can open, resume or clean up the run until it is dropped,
    /// and the folder is deleted before it is.
    Held(RunLock),
    /// The folder is not there: nothing to lock and nothing to delete.
    Absent,
}

/// Take the lock on the run in `dir` for a delete of its whole folder: a project delete or a
/// checkout purge (#815), the same order as the cleanup's (see the module docs). Refused as
/// [`RunStoreError::Busy`] while another process (or another handle in this one) holds it, with
/// the run named (`<run id> (process <pid>)`): a run a live process works on is never deleted.
///
/// Unlike [`lock_saved_run`], a folder whose `run.json` is gone is still locked, not refused:
/// what is left of a run an earlier delete could not finish (its record marked
/// [`DELETING_RECORD_FILE`]) is listed again by the delete planners and removed under the lock
/// too.
pub fn lock_for_delete(dir: &Path) -> Result<DeleteLock, RunStoreError> {
    lock_hook(LockPoint::BeforeTake, dir);
    match std::fs::symlink_metadata(dir) {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(DeleteLock::Absent),
        Err(e) => return Err(RunStoreError::Io(format!("{}: {e}", dir.display()))),
    }
    let path = dir.join("lock.json");
    // The folder can be deleted between the look above and here: nothing is made in its place.
    let file = match open_lock_file(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(DeleteLock::Absent),
        Err(e) => return Err(RunStoreError::Io(format!("{}: {e}", path.display()))),
    };
    match RunLock::take(path.clone(), file) {
        Ok(lock) => Ok(DeleteLock::Held(lock)),
        Err(RunStoreError::Busy(_)) => {
            let id = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| dir.display().to_string());
            Err(RunStoreError::Busy(match read_json::<LockFile>(&path) {
                Some(lock) => format!("{id} (process {})", lock.pid),
                None => id,
            }))
        }
        Err(e) => Err(e),
    }
}

fn load_record(dir: &Path) -> Result<RunRecord, RunStoreError> {
    load_record_bytes(dir).map(|(record, _)| record)
}

/// The name `run.json` is given, under the run's lock, by a delete of the whole run folder, just
/// before the folder is removed (#815). From then on the run cannot be opened, listed or resumed
/// (nothing reads this name but the two delete planners, [`runs_covering`] and
/// [`runs_of_project`]), yet a folder whose removal stopped part way is still attributed to its
/// project and checkouts, so the next delete lists it, locks it and removes the rest.
pub const DELETING_RECORD_FILE: &str = "run.json.deleting";

/// The record a delete plans from: `run.json`, or, when it is not there, the record an earlier
/// delete marked ([`DELETING_RECORD_FILE`]) before it could not finish removing the folder.
fn load_record_for_delete(dir: &Path) -> Result<RunRecord, RunStoreError> {
    match std::fs::symlink_metadata(dir.join("run.json")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            load_record_file(dir, DELETING_RECORD_FILE).map(|(record, _)| record)
        }
        _ => load_record(dir),
    }
}

/// The run's record and the bytes of `run.json` it was read from.
fn load_record_bytes(dir: &Path) -> Result<(RunRecord, Vec<u8>), RunStoreError> {
    load_record_file(dir, "run.json")
}

/// The record in the file `name` of the run folder `dir`, and the bytes it was read from.
fn load_record_file(dir: &Path, name: &str) -> Result<(RunRecord, Vec<u8>), RunStoreError> {
    let bytes = std::fs::read(dir.join(name)).map_err(|_| no_saved_run(dir))?;
    let record: RunRecord = serde_json::from_slice(&bytes).map_err(|_| no_saved_run(dir))?;
    if record.schema != STORE_SCHEMA_VERSION {
        return Err(RunStoreError::Refused(format!(
            "this run was saved by another version of Camerata (layout {} instead of {}) and \
             cannot be resumed",
            record.schema, STORE_SCHEMA_VERSION
        )));
    }
    Ok((record, bytes))
}

// ── Listing ──────────────────────────────────────────────────────────────────────────────────

/// A saved run as the operator sees it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunSummary {
    pub run_id: String,
    pub created_at: String,
    pub state: RunState,
    /// Where the run was started.
    pub origin: RunOrigin,
    /// The cockpit project the run belongs to, when it recorded one.
    #[serde(default)]
    pub project_id: Option<String>,
    /// Why the cockpit may not list the run under a project, in plain words: set for a cockpit run
    /// saved before runs recorded their project, and for a pass of `camerata repeatability`.
    #[serde(default)]
    pub note: Option<String>,
    pub project_key: String,
    pub repos: Vec<String>,
    pub attempt: u32,
    pub remaining: Vec<String>,
    pub incomplete_reasons: Vec<String>,
}

/// The note a pass of `camerata repeatability` carries in the listing (#907).
pub const REPEATABILITY_PASS_NOTE: &str = "a pass of `camerata repeatability`: it has no \
    report and is never resumed; `camerata run delete-source --run <id>` removes its Claude Code \
    sessions";

/// The note an inspection of `camerata prove-rule` carries in the listing.
pub const RULE_PROOF_NOTE: &str = "an inspection of `camerata prove-rule`: it has no report and \
    is never resumed; `camerata run delete-source --run <id>` removes its Claude Code sessions";

/// The note a cockpit run saved before runs recorded their project carries in the listing.
pub const UNPLACED_COCKPIT_RUN_NOTE: &str =
    "this cockpit run was saved before runs recorded their \
     project, so the cockpit lists it under a project only when exactly one project holds all of \
     its repos; when several do (or none) it is listed under no project";

/// Every saved run, newest first.
pub fn list_runs() -> Vec<RunSummary> {
    list_runs_in(&runs_dir())
}

pub fn list_runs_in(root: &Path) -> Vec<RunSummary> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<RunSummary> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let dir = e.path();
            let record = load_record(&dir).ok()?;
            let state = record.state(liveness_of(&dir));
            Some(RunSummary {
                run_id: record.run_id.clone(),
                created_at: record.created_at.clone(),
                state,
                origin: record.origin,
                project_id: record.project_id.clone(),
                note: match record.origin {
                    RunOrigin::Cockpit if record.project_id.is_none() => {
                        Some(UNPLACED_COCKPIT_RUN_NOTE.to_string())
                    }
                    RunOrigin::Repeatability => Some(REPEATABILITY_PASS_NOTE.to_string()),
                    RunOrigin::RuleProof => Some(RULE_PROOF_NOTE.to_string()),
                    _ => None,
                },
                project_key: record.project_key.clone(),
                repos: record.repos.iter().map(|r| r.name.clone()).collect(),
                attempt: record.attempt,
                remaining: record
                    .remaining_parts()
                    .iter()
                    .map(|p| p.id.clone())
                    .collect(),
                incomplete_reasons: record.incomplete_reasons.clone(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.run_id.cmp(&a.run_id));
    out
}

// ── The listing the cockpit shows ────────────────────────────────────────────────────────────

/// Where a saved inspection stands, as the cockpit lists it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionStatus {
    /// Every part is done and the export was written.
    Complete,
    /// The process finished but a part failed, did not run, or the export was refused.
    Incomplete,
    /// Its process is gone (killed, crashed, the machine slept or died) before it finished.
    Interrupted,
    /// A process is working on it right now. Never offered for resuming.
    Live,
}

impl From<RunState> for InspectionStatus {
    fn from(state: RunState) -> Self {
        match state {
            RunState::Running => Self::Live,
            RunState::Interrupted => Self::Interrupted,
            RunState::Complete => Self::Complete,
            RunState::Incomplete | RunState::ExportHeld => Self::Incomplete,
        }
    }
}

/// One saved inspection of the open project, as `GET /api/inspections` lists it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InspectionSummary {
    pub id: String,
    /// When the inspection was started (RFC 3339).
    pub started: String,
    pub repos: Vec<String>,
    pub status: InspectionStatus,
    /// Where it was started; the cockpit resumes only its own.
    pub origin: RunOrigin,
    /// How many parts of the plan are not done (pending, running, failed).
    pub remaining_parts: usize,
    /// The expected cost of resuming it, in US dollars. For [`EstimateKind::Known`] it is the
    /// cost. For [`EstimateKind::AtLeast`] it is the priced lower bound of the work left, the
    /// unpriced part not counted. For [`EstimateKind::NotKnown`] it is 0 and is not a figure. It is
    /// 0 when nothing unfinished remains.
    pub estimate_usd: f64,
    /// Whether that figure is known, at least, or not known (#1124, the #576 rule), computed by
    /// the resume plan's own rule ([`ResumeEstimate::kind`]). The app shows no dollar figure for
    /// not known, and reads a missing kind as not known.
    pub estimate_kind: EstimateKind,
    /// Whether "Run what remains" can be offered here: it is interrupted or incomplete (never live
    /// or complete), this place started it, and it was started on this build (never when
    /// [`Self::other_build`]).
    pub resumable_here: bool,
    /// Why an incomplete inspection is incomplete, in plain words.
    pub reasons: Vec<String>,
    /// The first 12 characters of the commit of the build it was started on; `None` for a run
    /// saved before builds were recorded, or on a build that recorded no commit.
    pub started_on_build: Option<String>,
    /// The folder the build it was started on was made in ([`engine_pin::BuildId::built_from`]),
    /// when the pin recorded it. Operator state, shown in the app only.
    pub built_from: Option<String>,
    /// True when it was started on another commit than this build: "Run what remains" is refused
    /// here (the build that starts an inspection must finish it), and the app offers "Start again
    /// on this build" instead.
    pub other_build: bool,
    /// The refusal for [`Self::other_build`], in the words a resume would refuse with
    /// ([`engine_pin::other_build_refusal`]), naming the kept folder when it is known.
    pub build_refusal: Option<String>,
    /// Whether the app offers "Delete source" on this row (#889): no project owns the run and it
    /// kept a list of Claude Code sessions. The list route clears it for a run imported into a
    /// project (that project's own delete reaches its sessions) and for a live run.
    #[serde(default)]
    pub can_delete_source: bool,
    /// Whether the app offers "Import into a project" on this row (#906): a `camerata inspect`
    /// run no process works on. The list route clears it for a run already imported. The import
    /// itself refuses, with the reason, a run that is not complete.
    #[serde(default)]
    pub can_import: bool,
    /// The spend limit it was saved with (`max_cost_usd` of its saved request), in US dollars;
    /// `None` for none. What "Start again on this build" fills its limit field with (#927).
    #[serde(default)]
    pub spend_limit_usd: Option<f64>,
}

/// Every saved run under `root` with where it stands, newest first: the records alone, without the
/// remaining work and its estimate, for a caller that only counts.
pub(crate) fn saved_runs_in(root: &Path) -> Vec<(RunRecord, InspectionStatus)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<(RunRecord, InspectionStatus)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let dir = e.path();
            let record = load_record(&dir).ok()?;
            let status = InspectionStatus::from(record.state(liveness_of(&dir)));
            Some((record, status))
        })
        .collect();
    out.sort_by(|(a, _), (b, _)| (&b.created_at, &b.run_id).cmp(&(&a.created_at, &a.run_id)));
    out
}

/// Every saved inspection under `root` that `belongs` to the project being asked about, newest
/// first. Runs that cannot be read (another layout version) are left out.
pub fn list_inspections_in(
    root: &Path,
    belongs: impl Fn(&RunRecord) -> bool,
) -> Vec<InspectionSummary> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let now = engine_pin::BuildId::current();
    let mut out: Vec<InspectionSummary> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let dir = e.path();
            let record = load_record(&dir).ok()?;
            if !belongs(&record) {
                return None;
            }
            let status = InspectionStatus::from(record.state(liveness_of(&dir)));
            let unfinished = matches!(
                status,
                InspectionStatus::Interrupted | InspectionStatus::Incomplete
            );
            let remaining_parts = if status == InspectionStatus::Complete {
                0
            } else {
                record.remaining_parts().len()
            };
            let (estimate_usd, estimate_kind) = if unfinished {
                let estimate = journal::estimate_remaining(&dir, &record);
                (estimate.usd, estimate.kind())
            } else {
                (0.0, EstimateKind::Known)
            };
            let build_refusal = unfinished
                .then(|| engine_pin::other_build_refusal(record.pin.as_ref(), &now))
                .flatten();
            let other_build = build_refusal.is_some();
            Some(InspectionSummary {
                id: record.run_id.clone(),
                started: record.created_at.clone(),
                repos: record.repos.iter().map(|r| r.name.clone()).collect(),
                status,
                origin: record.origin,
                remaining_parts,
                estimate_usd,
                estimate_kind,
                resumable_here: unfinished && record.origin == RunOrigin::Cockpit && !other_build,
                reasons: record.incomplete_reasons.clone(),
                started_on_build: record.pin.as_ref().and_then(|p| p.build.short_commit()),
                built_from: record.pin.as_ref().and_then(|p| p.build.built_from.clone()),
                other_build,
                build_refusal,
                can_delete_source: record.project_id.is_none()
                    && status != InspectionStatus::Live
                    && crate::session_lists::run_list_path(&dir).is_file(),
                can_import: record.origin == RunOrigin::Cli && status != InspectionStatus::Live,
                spend_limit_usd: record.args["max_cost_usd"].as_f64(),
            })
        })
        .collect();
    out.sort_by(|a, b| b.id.cmp(&a.id));
    out
}

/// Load the record of the saved run in folder `dir` without taking its lock.
pub fn read_record_in(dir: &Path) -> Result<RunRecord, RunStoreError> {
    load_record(dir)
}

/// Load a saved run's record without taking its lock.
pub fn read_record(run_id: &str) -> Result<RunRecord, RunStoreError> {
    load_record(&runs_dir().join(run_id))
}

/// The languages whose rules the saved run `run_id` leaves out (#1787), as pinned at its start, so
/// a resume and a rerun leave out the same ones whatever the setting is now. `None` when the run
/// or its pin cannot be read; the caller's own check of the run then says why.
pub fn languages_parked_in(run_id: &str) -> Option<crate::feature_flags::LanguageParking> {
    read_record(run_id)
        .ok()?
        .pin
        .map(|pin| pin.language_parking())
}

/// The app released a client package from the saved run `run_id` (#646): record the saved
/// report as the released one, as `camerata inspect --recheck-saved` does when it writes an
/// export ([`RunStore::commit_recheck`]), so a later recheck makes the next version instead of
/// sealing the same number twice. A run that is open elsewhere, or has no saved report or record
/// of this layout, is left as it is and the reason returned; the export itself never depends on it.
pub fn record_release_from_app(run_id: &str) -> Result<(), RunStoreError> {
    let dir = runs_dir().join(run_id);
    let _lock = lock_saved_run(&dir)?;
    let mut record = load_record(&dir)?;
    let bytes = std::fs::read(dir.join(REPORT_FILE))
        .map_err(|e| RunStoreError::Io(format!("the saved report could not be read: {e}")))?;
    record.released_seal = Some(report_seal(&bytes));
    record.updated_at = now();
    let out = serde_json::to_vec_pretty(&record).map_err(|e| RunStoreError::Io(e.to_string()))?;
    write_atomic(&dir.join("run.json"), &out).map_err(|e| RunStoreError::Io(e.to_string()))
}

/// Resolve `run` (an id, or `latest`) to a run id. `latest` is the newest run that is not
/// complete and was started from `origin` (the place asking can resume only its own); with
/// `project_key` it is the newest of that project. A held run counts (a recheck finishes it); a
/// resume or a rerun resolves with [`resolve_run_to_resume`], which passes over the runs it
/// would refuse (#622).
pub fn resolve_run(
    run: &str,
    project_key: Option<&str>,
    origin: RunOrigin,
) -> Result<String, RunStoreError> {
    if run != "latest" {
        return Ok(run.to_string());
    }
    // A run of a measuring command has no work a resume could do (#907): it is no candidate
    // anywhere.
    let unfinished: Vec<RunSummary> = list_runs()
        .into_iter()
        .filter(|r| r.state != RunState::Complete && project_key.is_none_or(|k| r.project_key == k))
        .filter(|r| !r.origin.is_measurement())
        .collect();
    if let Some(found) = unfinished.iter().find(|r| r.origin == origin) {
        return Ok(found.run_id.clone());
    }
    Err(RunStoreError::NotFound(if unfinished.is_empty() {
        "there is no saved run that still has work left to do".to_string()
    } else {
        let elsewhere = match origin {
            RunOrigin::Cli => RunOrigin::Cockpit,
            RunOrigin::Cockpit | RunOrigin::Repeatability | RunOrigin::RuleProof => RunOrigin::Cli,
        };
        format!(
            "there is no saved run started from the {} that still has work left to do; {} \
             started from the {} still {}, and a run is resumed in the place that started it",
            origin.label(),
            unfinished.len(),
            elsewhere.label(),
            if unfinished.len() == 1 { "has" } else { "have" },
        )
    }))
}

// ── Resume checks ────────────────────────────────────────────────────────────────────────────

/// What a resume is about to run, for the refusal check.
pub struct ResumeCheck<'a> {
    pub record: &'a RunRecord,
    pub ai_scan_key: &'a AiScanKey,
    pub models: &'a ModelsRecord,
    /// The state of each repo folder as it stands now, by repo name.
    pub trees: Vec<(String, TreeState)>,
    /// The running binary's build ([`engine_pin::BuildId::current`]).
    pub build: &'a engine_pin::BuildId,
    /// The digest of the rule library now loaded; `None` when it is not loaded yet (the preview).
    pub corpus_version: Option<&'a str>,
}

/// Decide whether `check.record` may be resumed. The refusal is a plain sentence naming what
/// differs, never a code. A complete run says so ([`RunStoreError::AlreadyComplete`]).
pub fn check_resume(check: &ResumeCheck<'_>) -> Result<(), RunStoreError> {
    check_resume_as(check, false, false)
}

/// [`check_resume`] for a rerun of the deterministic stages on another build (#588): the build
/// may differ, everything else a stored reply depends on may not (the repo folders, the models,
/// the rules the scan asks about, the questions asked, the rule library).
pub fn check_rerun(check: &ResumeCheck<'_>) -> Result<(), RunStoreError> {
    check_resume_as(check, true, false)
}

/// `locked_here`: this process already holds the run's lock (the check is made on the record read
/// under it), so the lock is not asked about again.
fn check_resume_as(
    check: &ResumeCheck<'_>,
    rerun: bool,
    locked_here: bool,
) -> Result<(), RunStoreError> {
    let record = check.record;
    if record.settled_complete() {
        return Err(RunStoreError::AlreadyComplete(format!(
            "run {} is already complete: every part is done and the export was written, so \
             there is nothing to resume",
            record.run_id
        )));
    }
    let refuse = |why: String| Err(RunStoreError::Refused(why));
    if record.export_held() {
        return refuse(format!(
            "run {} cannot be resumed: every part is done; decide the held rows in the app, then \
             export there",
            record.run_id
        ));
    }
    // A released package is never written over (#646): a resume or rerun would export to the
    // saved path, which is the released file, with a report that is not a version of it.
    if record.released_seal.is_some() {
        return refuse(format!(
            "run {} cannot be resumed or rerun: a client package was already released from it; \
             use `camerata inspect --recheck-saved` with a new --export name to make a new \
             version",
            record.run_id
        ));
    }
    if rerun {
        engine_pin::check_pin_for_rerun(
            record.pin.as_ref(),
            check.build,
            check.corpus_version.unwrap_or_default(),
        )
        .map_err(RunStoreError::Refused)?;
    } else {
        engine_pin::check_pin(record.pin.as_ref(), check.build, check.corpus_version)
            .map_err(RunStoreError::Refused)?;
    }
    check_repo_trees(record, &check.trees)?;
    if record.models.scan_exclusions != check.models.scan_exclusions {
        return refuse(format!(
            "Excluded by agreement is not the list run {} was made with, and its stored replies \
             cover the files that list left out; start a new run",
            record.run_id
        ));
    }
    if !record.models.matches_for_resume(check.models) {
        return refuse(format!(
            "run {} used different models or mode ({} / {} / {}, {}); the stored replies came \
             from those, so resume it with the same ones",
            record.run_id,
            record.models.audit,
            record.models.calibration,
            record.models.fix,
            record.models.mode
        ));
    }
    if check.ai_scan_key.directives_fingerprint != record.rules_fingerprint {
        return refuse(format!(
            "the rules changed since run {} was made, so its stored replies answer different \
             questions; start a new run",
            record.run_id
        ));
    }
    if check.ai_scan_key != &record.ai_scan_key {
        return refuse(format!(
            "the way the scan asks the model changed since run {} was made (prompt layout, \
             measures or models); start a new run",
            record.run_id
        ));
    }
    if !locked_here && liveness_of(&runs_dir().join(&record.run_id)) == Liveness::Live {
        return Err(RunStoreError::Busy(format!(
            "run {} is being worked on right now; wait for it to finish",
            record.run_id
        )));
    }
    Ok(())
}

/// Refuse when a repo folder is not as run `record` left it: another commit, or changes since the
/// tree the run ended on. The one test of "the tree is unchanged" a resume, a rerun and a recheck
/// share.
pub fn check_repo_trees(
    record: &RunRecord,
    trees: &[(String, TreeState)],
) -> Result<(), RunStoreError> {
    let refuse = |why: String| Err(RunStoreError::Refused(why));
    for saved in &record.repos {
        let Some((_, now)) = trees.iter().find(|(name, _)| *name == saved.name) else {
            return refuse(format!(
                "repository {} was part of run {} but is not part of this one",
                saved.name, record.run_id
            ));
        };
        if let Some(why) = &now.unread {
            return refuse(format!(
                "repository {} could not be read to check that it is as run {} left it ({why}); \
                 nothing is resumed on a tree that was not read. Make the repository readable, \
                 or start a new run",
                saved.name, record.run_id
            ));
        }
        check_repo_folder(record, saved, now)?;
        if now.commit != saved.commit {
            return refuse(format!(
                "repository {} is at commit {} now; run {} was made at commit {}. Check out \
                 that commit to resume it, or start a new run",
                saved.name,
                now.commit.as_deref().map_or("(none)".to_string(), short),
                record.run_id,
                saved.commit.as_deref().map_or("(none)".to_string(), short),
            ));
        }
        // Either recorded tree may be of either digest version (see `tree_state`).
        let compared: Vec<tree_state::Compared> = std::iter::once(saved.tree_at_start.as_str())
            .chain(saved.tree_at_end.as_deref())
            .map(|digest| tree_state::compare(digest, now))
            .collect();
        if compared.contains(&tree_state::Compared::Same) {
            continue;
        }
        if compared.contains(&tree_state::Compared::EarlierFormUntracked) {
            return refuse(format!(
                "repository {} has untracked files (not yet added to git), and run {} was made by \
                 an earlier version of Camerata that recorded untracked files by name only, so \
                 whether one was edited since cannot be told; start a new run",
                saved.name, record.run_id
            ));
        }
        if compared.contains(&tree_state::Compared::EarlierFormSubmodule) {
            return refuse(format!(
                "repository {} has a submodule, and run {} was made by an earlier version of \
                 Camerata that did not record the files in a submodule, so whether one changed \
                 since cannot be told. A new inspection is needed: start a new run",
                saved.name, record.run_id
            ));
        }
        if let Some(count) = compared.iter().find_map(|c| match c {
            tree_state::Compared::EarlierFormFlagged(count) => Some(*count),
            _ => None,
        }) {
            let files = if count == 1 {
                "1 tracked file".to_string()
            } else {
                format!("{count} tracked files")
            };
            return refuse(format!(
                "repository {} has {files} marked assume-unchanged or skip-worktree, which git \
                 never looks at, and run {} was made by an earlier version of Camerata that did \
                 not record their content, so whether one changed since cannot be told; start a \
                 new run",
                saved.name, record.run_id
            ));
        }
        if compared.contains(&tree_state::Compared::EarlierFormWithChanges) {
            return refuse(format!(
                "repository {} had uncommitted changes when run {} was made, and an earlier \
                 version of Camerata recorded them in a form this version cannot compare with \
                 the tree now; start a new run",
                saved.name, record.run_id
            ));
        }
        let which = if now.changed.is_empty() {
            String::new()
        } else {
            format!(" (changed paths now: {})", named_changes(&now.changed))
        };
        return refuse(format!(
            "repository {} has changes that were not there when run {} was made (an edited or \
             new file){which}; put the tree back as it was, or start a new run",
            saved.name, record.run_id
        ));
    }
    Ok(())
}

/// Refuse when the folder of the repo `saved` leads somewhere other than the folder run `record`
/// read (#897): a link in its path was moved, or the repository moved. A resume over another
/// folder would mix findings from code the run never read, and the release gate would not know the
/// folder the stored replies came from.
///
/// A run saved before #897 recorded no folder (`resolved` is `None`). Owner ruling on PR 1053: it is
/// accepted only when its saved path has no link in it now (the path resolves to itself), so the
/// folder read now is the one the path names, and nothing is recorded for it. One whose path goes
/// through a link today is refused, naming the path: where the link led when the run was made
/// cannot be told. The commit and digest checks still follow, so a version 1 run passes only on a
/// clean tree.
fn check_repo_folder(
    record: &RunRecord,
    saved: &RepoRecord,
    now: &TreeState,
) -> Result<(), RunStoreError> {
    let refuse = |why: String| Err(RunStoreError::Refused(why));
    let Some(then) = &saved.resolved else {
        return match &now.resolved {
            Some(folder) if Path::new(folder) == Path::new(&saved.dir) => Ok(()),
            Some(folder) => refuse(format!(
                "run {} was saved before Camerata recorded the folder each repository path leads \
                 to, and the path of repository {}, {}, goes through a link now (it leads to \
                 {folder}), so whether that is the folder the run read cannot be told. Start a \
                 new run",
                record.run_id, saved.name, saved.dir
            )),
            None => refuse(format!(
                "run {} read repository {} at {}, which leads to no folder now. Put the folder \
                 back, or start a new run",
                record.run_id, saved.name, saved.dir
            )),
        };
    };
    match &now.resolved {
        Some(folder) if folder == then => Ok(()),
        Some(folder) => refuse(format!(
            "repository {} was read in the folder {then} when run {} was made (its path was {}), \
             and it would be read in {folder} now: a link in its path was moved, or the \
             repository moved. Point it back at {then}, or start a new run",
            saved.name, record.run_id, saved.dir
        )),
        None => refuse(format!(
            "repository {} was read in the folder {then} when run {} was made (its path was {}), \
             and that path leads to no folder now. Put the folder back, or start a new run",
            saved.name, record.run_id, saved.dir
        )),
    }
}

fn short(commit: &str) -> String {
    commit.chars().take(10).collect()
}

// ── The estimate of what a resume would spend ────────────────────────────────────────────────

pub use resume_cost::ResumeEstimate;

/// The refusal of a resume of `run_id` under the spend limit `limit` when part of what the run
/// already spent cannot be priced (`why`, from [`resume_cost::StoredSpend::unpriced_sentence`]).
fn unpriced_refusal(run_id: &str, limit: f64, why: &str) -> String {
    format!(
        "Run {run_id} cannot be resumed under its spend limit of ${limit:.2}: {why}, so the \
         limit cannot count what the run already spent. Nothing was sent to a model. Start the \
         inspection again to run it under a limit."
    )
}

/// The estimate for resuming the run in `run_id`, from what its folder holds.
pub fn estimate_resume(run_id: &str) -> Result<ResumeEstimate, RunStoreError> {
    let dir = runs_dir().join(run_id);
    let record = load_record(&dir)?;
    Ok(journal::estimate_remaining(&dir, &record))
}

/// Open the saved run `run_id` to resume it: refuse in plain words when anything its stored
/// replies depend on differs now, and say what remains and what it should cost. Returns the opened
/// store and the estimate to show before any work starts: the caller renders it under the spend
/// limit the resume runs with ([`ResumeEstimate::under_limit`]), the limit its run-time spend guard
/// holds. THE one implementation of "resume": the command line (`camerata inspect --resume`) and
/// the cockpit's "Run what remains" both come through it.
pub fn open_for_resume(
    run_id: &str,
    sources: &[(String, PathBuf)],
    ai_scan_key: &AiScanKey,
    models: &ModelsRecord,
    pin: &engine_pin::EnginePin,
) -> Result<(Arc<RunStore>, ResumeEstimate), RunStoreError> {
    // The trees do not depend on the record, so they are read before the lock, which keeps the
    // time the lock refuses a second opener short.
    let trees = sources
        .iter()
        .map(|(name, dir)| (name.clone(), tree_state(dir)))
        .collect();
    // The lock first, then the record the checks are made on (see the module docs).
    let dir = runs_dir().join(run_id);
    let lock = lock_saved_run(&dir)?;
    let (record, bytes) = load_record_bytes(&dir)?;
    check_resume_as(
        &ResumeCheck {
            record: &record,
            ai_scan_key,
            models,
            trees,
            build: &pin.build,
            corpus_version: Some(&pin.corpus_version),
        },
        false,
        true,
    )?;
    let estimate = journal::estimate_remaining(&dir, &record);
    let note = engine_pin::dirty_note(record.pin.as_ref(), &pin.build);
    let store = RunStore::open_locked(dir, lock, record, bytes, None)?;
    if let Some(note) = note {
        store.add_note(&note);
    }
    Ok((store, estimate))
}

/// Open the saved run `run_id` to rerun its deterministic stages on this build with no model calls
/// (#588): the tool previews and their merges, the convention accounting, the ledger and integrity
/// checks, the collapse and the export run again from the run's saved inputs, and every model
/// reply comes from the run's store. THE one implementation of the rerun's entry: the command
/// line's `--rerun-deterministic` comes through it (an app route will too).
///
/// Refuses, in plain words, anything a stored reply depends on that differs now (see
/// [`check_rerun`]) and a client inspection on a build that cannot be named exactly. A normal
/// resume on another build stays refused ([`open_for_resume`]); the run's pin is not changed, only
/// the rerun is added to its record. Returns the opened store (its [`RunStore::rerun_misses`] is
/// set) and the text to show before any work starts.
pub fn open_for_rerun(
    run_id: &str,
    sources: &[(String, PathBuf)],
    ai_scan_key: &AiScanKey,
    models: &ModelsRecord,
    pin: &engine_pin::EnginePin,
    client_engagement: bool,
) -> Result<(Arc<RunStore>, String), RunStoreError> {
    // The trees do not depend on the record, so they are read before the lock, which keeps the
    // time the lock refuses a second opener short.
    let trees = sources
        .iter()
        .map(|(name, dir)| (name.clone(), tree_state(dir)))
        .collect();
    // The lock first, then the record the checks are made on (see the module docs).
    let dir = runs_dir().join(run_id);
    let lock = lock_saved_run(&dir)?;
    let (record, bytes) = load_record_bytes(&dir)?;
    if let Some(why) = engine_pin::client_start_refusal(client_engagement, &pin.build) {
        return Err(RunStoreError::Refused(why));
    }
    check_resume_as(
        &ResumeCheck {
            record: &record,
            ai_scan_key,
            models,
            trees,
            build: &pin.build,
            corpus_version: Some(&pin.corpus_version),
        },
        true,
        true,
    )?;
    let Some(saved) = record.pin.as_ref() else {
        return Err(RunStoreError::Refused(
            "this run did not record the build it started on".to_string(),
        ));
    };
    let model_build = saved.build.clone();
    let store = RunStore::open_locked(
        dir,
        lock,
        record,
        bytes,
        Some(store_only::StoreOnlyMisses::new()),
    )?;
    let rerun = engine_pin::RerunRecord::new(&model_build, &pin.build);
    *store
        .pending_rerun
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(rerun);
    let text = format!(
        "Rerun: the deterministic stages run again on build {} from the stored replies of \
         build {}. No model is asked; a reply the run does not hold refuses the whole rerun.\n  \
         {} model call(s) stored and not sent again\n",
        pin.build.short_commit().unwrap_or_default(),
        model_build.short_commit().unwrap_or_default(),
        estimate_resume(run_id).map_or(0, |e| e.calls_stored),
    );
    Ok((store, text))
}

/// What the cockpit shows before a resume is confirmed: what remains, what it should cost, and
/// the reason the resume is not possible when it is not.
#[derive(Debug, Clone, Serialize)]
pub struct ResumePreview {
    pub run_id: String,
    pub state: RunState,
    pub estimate: ResumeEstimate,
    /// The text of [`ResumeEstimate::render`], ready to show.
    pub text: String,
    /// Why the resume cannot start now, in plain words; `None` when it can.
    pub refusal: Option<String>,
}

/// The preview for `run_id`. The checks that need only the run and the folders (complete, in use,
/// another build of Camerata, a commit or file that changed) are made here; the models and the
/// rules (the rule library included) are compared when the resume starts, and refuse then.
pub fn preview_resume(run_id: &str) -> Result<ResumePreview, RunStoreError> {
    let dir = runs_dir().join(run_id);
    let record = load_record(&dir)?;
    // The resume runs under the limit the run saved, and its spend guard holds it there.
    let estimate = journal::estimate_remaining(&dir, &record)
        .under_limit(record.args["max_cost_usd"].as_f64());
    let trees = record
        .repos
        .iter()
        .map(|r| (r.name.clone(), tree_state(Path::new(&r.dir))))
        .collect();
    let refusal = check_resume(&ResumeCheck {
        record: &record,
        ai_scan_key: &record.ai_scan_key,
        models: &record.models,
        trees,
        build: &engine_pin::BuildId::current(),
        corpus_version: None,
    })
    .err()
    .map(|e| e.to_string())
    .or_else(|| {
        // The limit the resume would run under is the one the run saved; part of what it already
        // spent that cannot be priced refuses it, as the resume itself would.
        let limit = record.args["max_cost_usd"].as_f64()?;
        let why = resume_cost::stored_spend(&dir).unpriced_sentence()?;
        Some(unpriced_refusal(&record.run_id, limit, &why))
    });
    Ok(ResumePreview {
        run_id: record.run_id.clone(),
        state: record.state(liveness_of(&dir)),
        text: estimate.render(),
        estimate,
        refusal,
    })
}

/// Put the run's notes ([`RunRecord::notes`], for example a model call made with no prompt seed
/// in scope) on the report the operator sees, after the report's own notes in `message`, each
/// once. A note that stays in `run.json` alone is one no one reads; the cockpit shows the
/// message under the scan result and the command line prints the notes in its summary.
pub fn note_report(store: &RunStore, report: &mut crate::onboard::ScanReport) {
    let notes = in_short(store.record().notes);
    if notes.is_empty() {
        return;
    }
    let mut parts: Vec<String> = report
        .message
        .take()
        .map(|m| m.split(" · ").map(str::to_string).collect())
        .unwrap_or_default();
    for note in notes {
        if !parts.iter().any(|p| p == &note) {
            parts.push(note);
        }
    }
    report.message = Some(parts.join(" · "));
}

/// The notes for the message of a report. The comparisons of an app with its server and its database
/// (#1776) and those of [`crate::more_ends`] (#1808) write a line for each difference, so only the first line of each, with its counts, is
/// shown there. The record of the run keeps them all.
fn in_short(notes: Vec<String>) -> Vec<String> {
    let mut short = Vec::new();
    let mut long: Vec<(&str, usize, usize)> = Vec::new();
    for note in notes {
        let mut own = ["App and server", "App and database"]
            .into_iter()
            .chain(crate::more_ends::STARTS)
            .chain([crate::trace_questions::in_scan::LINES]);
        let Some(own) = own.find(|own| note.starts_with(own)) else {
            short.push(note);
            continue;
        };
        match long.iter_mut().find(|(known, ..)| *known == own) {
            Some((.., more)) => *more += 1,
            None => {
                long.push((own, short.len(), 0));
                short.push(note);
            }
        }
    }
    for (_, at, more) in long.into_iter().filter(|(.., more)| *more > 0) {
        let lines = if more == 1 { "line" } else { "lines" };
        short[at].push_str(&format!(" ({more} more {lines} in the notes of the run.)"));
    }
    short
}

/// The store's view of a failed part. A stage whose replies are each recorded as rejected at the
/// point of rejection (today the clone judge) says so here, so the set-aside of a failed part
/// leaves its good replies alone. A part whose output could not be used has its replies set aside
/// for the whole repository, so its files are not handed on: a stored reply that names no file would
/// be replayed.
pub(crate) fn finish_failure_of(f: &crate::ai_audit::FailedPass) -> FinishFailure {
    FinishFailure {
        repo: f.repo.clone(),
        pass: f.pass.clone(),
        class: f.class.as_str().to_string(),
        files: if camerata_api_types::failed_part::is_output_not_usable(&f.pass) {
            Vec::new()
        } else {
            f.files.clone()
        },
        scope_note: f.scope_note,
        per_reply_rejections: f.pass == crate::onboard::clone_advisory::FAILED_PASS_NAME
            || crate::rule_fit::judge::is_failed_pass(f),
    }
}

/// Why the export of a finished attempt was not written, when it was not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportRefusal {
    /// The export was written, or the run never reached the export.
    None,
    /// The client release gate refused for missing reviewer decisions alone: with every part done
    /// the run is held for the owner's decisions in the app ([`RunRecord::export_held`]).
    HeldForDecisions,
    /// The export was refused or failed for any other reason: the run is incomplete and this
    /// reason is recorded with it, in the same write, so it is never read as held.
    Other(String),
}

/// The end of an attempt, from the finished report: tells the store which parts failed and
/// whether the run is complete. Shared by the command line and the cockpit's scan job. The record
/// is written once; a write that fails is returned, and the run then reads as it did before.
pub fn finish_run(
    store: &RunStore,
    report: &crate::onboard::ScanReport,
    export_written: bool,
    refusal: ExportRefusal,
) -> Result<(), RunStoreError> {
    let mut reasons = report.incomplete_reasons();
    let mut held = false;
    if !export_written && reasons.is_empty() {
        match refusal {
            ExportRefusal::HeldForDecisions => held = true,
            ExportRefusal::Other(reason) => reasons.push(reason),
            ExportRefusal::None => {}
        }
    }
    store.finish_checked(&FinishOutcome {
        failures: report.failed_passes.iter().map(finish_failure_of).collect(),
        not_run: Vec::new(),
        scan_reached_end: true,
        export_written,
        complete: reasons.is_empty() && export_written,
        incomplete_reasons: reasons,
        export_held: held,
    })
}

/// The saved runs under `runs_root` that cover `checkout` (a run lists the folders it inspected).
/// A run holds model answers derived from the client's code, so deleting a checkout deletes
/// these too. A multi-repo run that includes the checkout goes whole, as the project cache does.
/// The list is read without any run's lock; the purge that deletes it takes each run's lock
/// ([`lock_for_delete`]) before it removes anything (#815). A run folder an earlier delete could
/// not finish removing is listed by its marked record ([`DELETING_RECORD_FILE`]).
pub fn runs_covering(runs_root: &Path, checkout: &Path) -> Vec<PathBuf> {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let wanted = canon(checkout);
    let Ok(entries) = std::fs::read_dir(runs_root) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|dir| {
            load_record_for_delete(dir).is_ok_and(|r| {
                r.repos
                    .iter()
                    .any(|repo| canon(Path::new(&repo.dir)) == wanted)
            })
        })
        .collect();
    out.sort();
    out
}

/// The saved runs that belong to one cockpit project, sorted into what may go with it and what
/// may not. See [`runs_of_project`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectRuns {
    /// Run folders that belong to the project alone: deleted with it.
    pub mine: Vec<PathBuf>,
    /// Command line runs (no project recorded) that cover one of the project's checkouts AND a
    /// checkout of another project: they hold the other project's answers too, so they stay.
    pub shared: Vec<PathBuf>,
    /// Run ids of the project's runs a live process is working on right now.
    pub live: Vec<String>,
}

/// The saved runs under `runs_root` that belong to `project_id`: a cockpit run records its
/// project and belongs to it and to no other, whatever repos two projects share; a command line
/// run (no project recorded) belongs to the project when it covers one of `own_dirs`, unless it
/// also covers one of `other_dirs` (another project's checkout), when it is `shared` and kept.
/// `live` is a look at each run's lock, not the lock itself: the project delete that follows takes
/// each run's lock ([`lock_for_delete`]) before it removes anything (#815). A run folder an earlier
/// delete could not finish removing is listed by its marked record ([`DELETING_RECORD_FILE`]).
pub fn runs_of_project(
    runs_root: &Path,
    project_id: &str,
    own_dirs: &[PathBuf],
    other_dirs: &[PathBuf],
) -> ProjectRuns {
    let canon = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let own: Vec<PathBuf> = own_dirs.iter().map(|d| canon(d)).collect();
    let others: Vec<PathBuf> = other_dirs.iter().map(|d| canon(d)).collect();
    let mut out = ProjectRuns::default();
    let Ok(entries) = std::fs::read_dir(runs_root) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        let Ok(record) = load_record_for_delete(&dir) else {
            continue;
        };
        let covered: Vec<PathBuf> = record
            .repos
            .iter()
            .map(|r| canon(Path::new(&r.dir)))
            .collect();
        match &record.project_id {
            Some(owner) if owner == project_id => {}
            Some(_) => continue,
            None => {
                if !covered.iter().any(|c| own.contains(c)) {
                    continue;
                }
                if covered.iter().any(|c| others.contains(c)) {
                    out.shared.push(dir);
                    continue;
                }
            }
        }
        if liveness_of(&dir) == Liveness::Live {
            out.live.push(record.run_id.clone());
        }
        out.mine.push(dir);
    }
    out
}

// ── Cleanup ──────────────────────────────────────────────────────────────────────────────────

/// Delete the oldest runs of `project_key` beyond the newest `keep`. A run that is not complete
/// is deleted only when a newer complete run exists for the same commits, and neither a run a
/// live process works on nor a client engagement's run (it holds the sealed report the app
/// imports) is ever deleted here. Returns the ids deleted and the runs it could not remove in full.
///
/// `claude_dir` is Claude Code's session folder: a run's Claude Code sessions are removed before
/// its folder (#889), because the folder holds the only list of their ids. A run whose sessions
/// cannot all be removed (or whose list cannot be read, or that names sessions when there is no
/// folder to remove them from) is kept, and the cleanup tries it again next time.
///
/// A run folder is removed as a delete removes it (#1011): `run.json` renamed to
/// [`DELETING_RECORD_FILE`] first, then the folder. A folder whose removal stops part way is
/// reported failed and stays findable by its marked record: the next cleanup of the project, or
/// a project delete, removes the rest.
pub fn prune_runs(project_key: &str, keep: usize, claude_dir: Option<&Path>) -> Pruned {
    prune_runs_report_in(&runs_dir(), project_key, keep, claude_dir)
}

/// What a saved-run cleanup did ([`prune_runs`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pruned {
    /// The runs removed in full.
    pub deleted: Vec<String>,
    /// Runs the cleanup set out to remove and could not remove in full, each with why.
    pub failed: Vec<(String, String)>,
}

/// [`prune_runs_in_with`] for runs that name no Claude Code session (what the cleanup tests use).
pub fn prune_runs_in(root: &Path, project_key: &str, keep: usize) -> Vec<String> {
    prune_runs_in_with(root, project_key, keep, None)
}

/// [`prune_runs_report_in`], the runs removed in full.
pub fn prune_runs_in_with(
    root: &Path,
    project_key: &str,
    keep: usize,
    claude_dir: Option<&Path>,
) -> Vec<String> {
    prune_runs_report_in(root, project_key, keep, claude_dir).deleted
}

/// [`prune_runs`] in the runs folder `root`.
pub fn prune_runs_report_in(
    root: &Path,
    project_key: &str,
    keep: usize,
    claude_dir: Option<&Path>,
) -> Pruned {
    let mut runs: Vec<RunRecord> = list_runs_in(root)
        .into_iter()
        .filter(|r| r.project_key == project_key)
        .filter_map(|r| load_record(&root.join(&r.run_id)).ok())
        .collect();
    runs.sort_by(|a, b| b.run_id.cmp(&a.run_id));
    let commits = |r: &RunRecord| -> Vec<Option<String>> {
        r.repos.iter().map(|x| x.commit.clone()).collect()
    };
    // Whether `run` may be deleted, given the `newer` runs of the project.
    let deletable = |run: &RunRecord, newer: &[RunRecord]| -> bool {
        // A client engagement's run holds the only copy of its sealed report: never cleaned up.
        let client_engagement = run
            .args
            .get("client_engagement")
            .and_then(serde_json::Value::as_bool);
        if client_engagement == Some(true) {
            return false;
        }
        run.status == RunStatus::Complete
            || newer
                .iter()
                .any(|n| n.status == RunStatus::Complete && commits(n) == commits(run))
    };
    let mut pruned = Pruned::default();
    // A run an earlier cleanup or delete could not finish removing first: it was ruled deletable
    // then, and only its marked record is left to find it by.
    finish_marked_runs(root, project_key, claude_dir, &mut pruned);
    for (idx, listed) in runs.iter().enumerate().skip(keep) {
        let newer = &runs[..idx];
        // The listed record is enough to rule a run out, so a run that may not go is passed over
        // without its lock: a resume of it is never refused as busy by the cleanup.
        if !deletable(listed, newer) {
            continue;
        }
        let dir = root.join(&listed.run_id);
        // Then the lock (see the module docs): a run a live process works on is refused here,
        // and nothing can open the run between this decision and the delete. What rules the run
        // in is the record read under the lock, not the one listed above.
        let Ok(lock) = lock_saved_run(&dir) else {
            continue;
        };
        let Ok(run) = load_record(&dir) else {
            continue;
        };
        if !deletable(&run, newer) {
            continue;
        }
        remove_pruned_run(claude_dir, &dir, &run.run_id, &mut pruned);
        drop(lock);
    }
    pruned
}

/// Remove the run folder `dir` (`run_id`) the cleanup ruled deletable, under its lock (held by the
/// caller): its Claude Code sessions first (#889; its folder holds the only list of their ids, so a
/// run whose sessions cannot all be removed stays, ids and all), then the folder under the list's
/// lock (#940, so no session listed since is lost with it, and no model call of the list is in
/// flight, #1000). The folder goes as a delete removes it (#1011): `run.json` renamed to
/// [`DELETING_RECORD_FILE`] first, so from then on nothing can open or list the run, while a folder
/// whose removal stops part way is still found by its marked record by the next cleanup or project
/// delete. Whatever is not removed in full is reported in `pruned.failed`.
fn remove_pruned_run(claude_dir: Option<&Path>, dir: &Path, run_id: &str, pruned: &mut Pruned) {
    let ids = match crate::client_source::run_sessions::remove_listed_session_ids(claude_dir, dir) {
        Ok((_, ids)) => ids,
        Err(why) => {
            pruned.failed.push((
                run_id.to_string(),
                format!("its Claude Code sessions were not all removed ({why}), so it is kept"),
            ));
            return;
        }
    };
    let removed = crate::client_source::purge::remove_after_sessions_with(
        claude_dir,
        dir,
        &ids,
        None,
        crate::client_source::purge::remove_run_folder,
    );
    match removed {
        crate::client_source::PurgeOutcome::Failed { error } => {
            pruned.failed.push((run_id.to_string(), error));
        }
        outcome if outcome.is_clear() => pruned.deleted.push(run_id.to_string()),
        other => pruned
            .failed
            .push((run_id.to_string(), format!("{}: {other:?}", dir.display()))),
    }
}

/// Finish the run folders of `project_key` in `root` whose removal an earlier cleanup or delete
/// started and could not finish: no `run.json`, a marked record ([`DELETING_RECORD_FILE`]). Each
/// is removed under its lock ([`lock_for_delete`]); one a live process holds is left and reported.
fn finish_marked_runs(
    root: &Path,
    project_key: &str,
    claude_dir: Option<&Path>,
    pruned: &mut Pruned,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    let mut dirs: Vec<PathBuf> = entries.filter_map(Result::ok).map(|e| e.path()).collect();
    dirs.sort();
    for dir in dirs {
        if std::fs::symlink_metadata(dir.join("run.json")).is_ok() {
            continue;
        }
        let Ok((record, _)) = load_record_file(&dir, DELETING_RECORD_FILE) else {
            continue;
        };
        if record.project_key != project_key {
            continue;
        }
        let lock = match lock_for_delete(&dir) {
            Ok(DeleteLock::Held(lock)) => lock,
            Ok(DeleteLock::Absent) => continue,
            Err(e) => {
                pruned.failed.push((
                    record.run_id.clone(),
                    format!("its lock could not be taken ({e}), so it is kept"),
                ));
                continue;
            }
        };
        remove_pruned_run(claude_dir, &dir, &record.run_id, pruned);
        drop(lock);
    }
}

#[cfg(test)]
#[path = "run_store/fixture_git_tests.rs"]
mod fixture_git_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
#[path = "run_store/tree_flagged_tests.rs"]
mod tree_flagged_tests;
#[cfg(test)]
#[path = "run_store/tree_moves_tests.rs"]
mod tree_moves_tests;
#[cfg(test)]
#[path = "run_store/tree_state_tests.rs"]
mod tree_state_tests;
#[cfg(test)]
#[path = "run_store/tree_submodule_tests.rs"]
mod tree_submodule_tests;
