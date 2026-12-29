//! `camerata inspect` — Step 0 of the refinement loop (see
//! `<workspace>/brownfield-audits/CAMERATA_LOOP_HANDOFF.md`): a HEADLESS
//! brownfield inspection that runs the exact pipeline the cockpit's "Run audit" + "product
//! export" buttons drive, with no UI and no running BFF, so it can be scripted from a shell
//! (CI, batch scans, and the refinement loop that needs to grade a scan without a browser).
//!
//! Deliberately thin: every heavy-lifting call goes straight into `camerata_server`'s own
//! functions —
//! - [`camerata_server::onboard::scan_repos`] (stack detection + rule proposal),
//! - [`camerata_server::split_scannable_rules`] / [`camerata_server::merge_scan_preview`] (the
//!   same rule-tiering + scan-time mechanical-preview pass the app's scan job
//!   (`start_audit_job`) runs),
//! - [`camerata_server::onboard::audit_repos`] (the two-tier scan: the deterministic floor +
//!   the AI review, calibration, and per-rule alternative recommendation whenever a corpus is
//!   supplied — see that function's own doc comment on `corpus`/`chosen_options`),
//! - [`camerata_server::dep_audit::run_dep_audit`] (the dependency-vulnerability pass),
//! - [`camerata_server::report_export::build_report_json`] / `compile_pdf`,
//!   [`camerata_server::xlsx_export::build_workbook`] / `build_findings_export`, and
//!   [`camerata_server::report_filename_stem`] / `product_export_readme` / `build_product_zip`
//!   — the SAME functions `POST /api/projects/:id/product-export` (`export_product` in
//!   `camerata_server::lib`) calls, in the same order, producing the same zip.
//!
//! Nothing here re-implements any of that. This module supplies only the headless GLUE a
//! project-backed HTTP request would otherwise supply: turning a bare filesystem path into
//! the `(repo, PathBuf)` "sources" the server functions expect, picking the CURATION-DEFAULT
//! rule selection a fresh onboarding pre-checks (`ProposedRule::is_auto_recommended`, with no
//! human override — see [`curated_rule_selection`]), a tiny on-disk incremental-scan cache
//! (there is no project/database to key one to headlessly, so it is keyed by repo path in a
//! per-user state directory — see [`manifest_cache_path`] and [`camerata_state_dir`]), and
//! printing the run's real token usage + cost at the end.
//!
//! Neither the cache nor the integrity ledger is written into the scanned repository. They
//! were until 2026-10-18, and the engine then collected its own cache as source on the next
//! scan — see [`camerata_state_dir`] for the full account.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub mod finder;
pub mod operator_stop;
pub mod plan_only;
pub use operator_stop::{StopSignal, EXIT_INTERRUPTED, EXIT_TERMINATED};
pub mod recheck;
pub mod repo_folders;
pub use recheck::{
    plan_saved_inspect, recheck_saved_inspect, run_recheck_saved, run_recheck_saved_with_store,
};
pub(crate) mod preflight;

use camerata_server::ai_audit::{ActualUsage, FailedPass, ScanMode};
use camerata_server::llm::{resolve_backend, BackendResolution, ProjectBackend};
use camerata_server::onboard::{ProposedRule, SelectedRule};
use camerata_server::report_export::ReportOptions;
use camerata_server::run_store::ExportRefusal;
use camerata_server::scan_cache::ScanManifest;
// The per-user bookkeeping location and the per-repo key live in `camerata_server` (ONE
// implementation, shared with source deletion, which must find exactly the files this command
// wrote). See `camerata_server::scan_cache::state_dir` for the account of why they are kept
// out of the scanned repository.
pub use camerata_server::scan_cache::state_dir::ledger_path;
#[cfg(test)]
use camerata_server::scan_cache::state_dir::repo_state_key;
use camerata_server::scan_cache::state_dir::{dir as camerata_state_dir, manifest_cache_path};
use camerata_server::scan_ledger::{RuleLedgerEntry, RuleTier, ScanLedger};
use camerata_server::usage_ledger::UsageLedger;

/// Parsed + validated arguments for `camerata inspect`. Kept separate from clap's `Command`
/// enum variant so the pipeline ([`run_inspect`]) and its tests never depend on clap at all.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct InspectArgs {
    /// The repo's local working tree to inspect. Must exist and be a directory
    /// ([`validate_args`] checks eagerly).
    pub repo: PathBuf,
    /// Further repos of the SAME project (`--repo` given more than once). They are inspected
    /// together with [`Self::repo`]: one scan, one report, one cache, one ledger.
    pub also_repos: Vec<PathBuf>,
    /// `--repo-name OWNER/REPO`, one per repo in the order the repos were given (the first
    /// names [`Self::repo`]). Empty is allowed only for a single repo, which is then named for
    /// its folder as it always was. Each name goes through
    /// [`camerata_api_types::uow::validate_repo_name`] and must be unique: the name tags every
    /// finding and keys the incremental cache, so two repos sharing one would merge.
    pub repo_names: Vec<String>,
    /// Where to write the product-export ZIP (the PDF, the workbook, the JSON and CSV files and the README). Its
    /// parent directory must already exist.
    pub export: PathBuf,
    /// The compliance-safety backend setting (`docs/design/2026-09-22_per-project-backend.md`)
    /// — resolved against API-key presence via [`resolve_backend`], exactly like a real
    /// project's `backend` field. The `camerata inspect` flag defaults to `Api` (a client inspection
    /// runs on the Anthropic API); `Cli` is an explicit choice for internal benchmark runs.
    pub backend: ProjectBackend,
    /// `--batch`: FORCE the Anthropic Message Batches path (`ScanMode::Batch`): ~50% cheaper,
    /// latency is not returned until the whole batch completes. Requires `backend: Api` plus a
    /// configured key ([`validate_args`] rejects the combination eagerly otherwise). With
    /// neither this nor [`Self::realtime`] set the run's default applies
    /// ([`camerata_server::ai_audit::resolve_scan_mode`]): batch on the API backend unless
    /// `batch_default` is off.
    pub batch: bool,
    /// `--realtime`: FORCE real-time (parallel) calls. Exclusive with [`Self::batch`].
    pub realtime: bool,
    /// Explicit model override for the audit pass. `None`/blank falls back to
    /// [`camerata_server::llm::DEFAULT_MODEL`] — the same floor `step_model` uses for the
    /// project-less edge.
    pub model: Option<String>,
    /// Explicit model override for the calibration pass. Same fallback as `model`.
    pub calibration_model: Option<String>,
    /// `--fix-model`: the fix stage's explicit model. `None`/blank = not set, and the fix stage
    /// follows the `fix_on_haiku` measure (see `camerata_server::ai_audit::resolve_fix_model`).
    pub fix_model: Option<String>,
    /// `--group-review-model`: the group reviewer's (stage 2) model. `None`/blank = the built-in
    /// default, Opus 5.5 (`camerata_server::ai_audit::group_review::resolve_group_review_model`).
    /// Never the environment.
    #[serde(default)]
    pub group_review_model: Option<String>,
    /// `--dup-check-model`: the possible-duplicate check's model. `None`/blank = the built-in
    /// default, Sonnet 5.5 (`camerata_server::possible_duplicate::check::resolve_dup_check_model`).
    /// Never the environment.
    #[serde(default)]
    pub dup_check_model: Option<String>,
    /// `--rule-fit-model`: the rule fit judge's model (#616). `None`/blank = the built-in default,
    /// Sonnet 5.5 (`camerata_server::rule_fit::judge::resolve_rule_fit_model`). Never the
    /// environment.
    #[serde(default)]
    pub rule_fit_model: Option<String>,
    /// `--escalation-rate`: escalations per 1,000 counted lines. `None` = 1.0.
    #[serde(default)]
    pub escalation_rate: Option<f32>,
    /// `--escalation-floor`: the fewest escalations a run may carry. `None` = 20.
    #[serde(default)]
    pub escalation_floor: Option<usize>,
    /// `--clone-judge-model`: the duplicate-code checker's model. `None`/blank = the built-in
    /// fast default (Haiku 5.5, `camerata_server::onboard::clone_advisory::resolve_clone_judge_model`).
    pub clone_judge_model: Option<String>,
    /// Ignore the on-disk incremental-scan cache (see [`manifest_cache_path`]) and force a
    /// full re-scan of every file.
    pub full: bool,
    /// Additionally print the per-rule detail section of the pipeline-integrity ledger
    /// summary (see [`render_ledger_summary`]) — rule id, ran?, files evaluated, findings, one
    /// line per rule. Default output stays at the concise stage/family/not-run/failed-passes
    /// summary.
    pub verbose: bool,
    /// `--max-cost-usd`: stop between passes once actual spend reaches this many dollars. See
    /// [`camerata_server::cost_cap`].
    pub max_cost_usd: Option<f64>,
    /// `--efficiency name=on|off` entries (applied over `CAMERATA_EFFICIENCY`). See
    /// [`camerata_server::efficiency`].
    pub efficiency: Vec<String>,
    /// `--client`: who the inspection is for, printed in the export's confidentiality line on
    /// every page and sheet (the headless stand-in for a project's inspection-setup field).
    /// Required and checked by [`validate_args`] before anything is read or spent, so a run
    /// can never pay for an inspection whose export would then be refused.
    pub client: String,
    /// The run is a client engagement ([`camerata_server::client_lock`]): ON unless the operator
    /// passed `--internal` (the maintainer's own development). A client engagement refuses the
    /// `cli` backend and any non-Anthropic model before any file is read ([`validate_args`]),
    /// and skips every step that executes the client's own code unless `run_client_tooling`.
    pub client_engagement: bool,
    /// `--run-client-tooling`: the operator's explicit opt-in to run steps that execute the
    /// client's own code (today the `cargo clippy` scan preview, which builds the crate) in a
    /// client engagement. Recorded in the ledger and stated in the report either way.
    pub run_client_tooling: bool,
    /// `--consensus`: run the AI audit three times and keep what two runs agree on (see
    /// [`camerata_server::consensus`]). Off by default.
    pub consensus: bool,
    /// `--finder`, `--finder-model`, `--finder-force-pieces` and `--compare-with`. The default is
    /// the scan passes (`engine`); a run saved before the flags existed loads with the default.
    #[serde(default)]
    pub finder: finder::FinderArgs,
    /// `--exclude PATTERN` (repeatable): files the client and the operator agreed are not part of
    /// the inspection, the headless form of a project's exclusion list. A glob matched against
    /// `<repo name>/<path within the repo>`, for example `acme-field-data/seeds/**`. An
    /// excluded file is not read, counted or billed, and Coverage lists it as excluded by
    /// agreement. An invalid pattern is refused by name before anything is read.
    #[serde(default)]
    pub exclude: Vec<String>,
}

/// The name a repo goes by: `--repo-name` (validated), else the folder's own name. The ONE rule
/// `camerata inspect` and `camerata count` share, so an exclusion pattern means the same files in
/// both.
pub fn source_name(dir: &std::path::Path, repo_name: Option<&str>) -> Result<String, String> {
    match repo_name {
        Some(name) => {
            camerata_api_types::uow::validate_repo_name(name)
                .map_err(|e| format!("--repo-name: {e}"))?;
            Ok(name.to_string())
        }
        None => Ok(dir
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("repo")
            .to_string()),
    }
}

/// #995 (PO ruling): a `--repo` folder inside a repository whose root is elsewhere is refused,
/// naming the root, so the person can run again on it. git reads such a folder as the whole
/// repository, so a run of it would read and bill files outside the folder named. The app pauses a
/// project whose saved folder is a subfolder (#834); this is the same check
/// ([`camerata_server::repo_path_rule::enclosing_root_blocking`]), so the two agree. A folder the
/// check cannot read is refused with the reason (fail closed). Nothing lets a subfolder through:
/// inspecting one package of a larger repository on purpose is a separate future story.
fn refuse_subfolder(dir: &Path) -> Result<(), String> {
    refuse_subfolder_named(dir, "--repo ", "--repo")
}

/// [`refuse_subfolder`] for every folder in `dirs` that exists (one that does not is refused by
/// [`InspectArgs::resolve_sources`] with its own sentence). The entries call it before the key
/// lookup (EM ruling, review round 1 of #995), so a refused command never reads the Keychain:
/// `camerata inspect`, its resume and `camerata repeatability`.
pub fn refuse_subfolders(dirs: &[PathBuf]) -> Result<(), String> {
    dirs.iter()
        .filter(|dir| dir.is_dir())
        .try_for_each(|dir| refuse_subfolder(dir))
}

/// The refusal for a folder inside a repository, as each command words it: `named` goes before the
/// folder (`"--repo "` for a flag, empty for a plain path) and `rerun` before the root in the fix
/// (`"--repo"`, or `"camerata count"`). `Ok` for a repository's root and a folder in no repository.
pub fn refuse_subfolder_named(dir: &Path, named: &str, rerun: &str) -> Result<(), String> {
    match camerata_server::repo_path_rule::enclosing_root_blocking(dir) {
        Ok(None) => Ok(()),
        Ok(Some(root)) => Err(format!(
            "{named}{} is inside the repository at {}, not its root. Run again with {rerun} {}",
            dir.display(),
            root.display(),
            root.display()
        )),
        Err(why) => Err(format!("{named}{} cannot be checked: {why}", dir.display())),
    }
}

impl InspectArgs {
    /// Every repo folder of the run, in the order given.
    pub fn repo_dirs(&self) -> Vec<PathBuf> {
        std::iter::once(self.repo.clone())
            .chain(self.also_repos.iter().cloned())
            .collect()
    }

    /// The `(name, folder)` sources the scan reads, validated: every folder exists, the names
    /// are valid `OWNER/REPO` coordinates and unique, and no folder is given twice.
    ///
    /// One repo with no `--repo-name` keeps the old behaviour (named for its folder). Several
    /// repos each need a `--repo-name`: a folder name is not a repository name, and two clients'
    /// repos are routinely both called `api`.
    pub fn resolve_sources(&self) -> Result<Vec<(String, PathBuf)>, String> {
        let dirs = self.repo_dirs();
        for dir in &dirs {
            if !dir.is_dir() {
                return Err(format!(
                    "--repo {} does not exist or is not a directory",
                    dir.display()
                ));
            }
            refuse_subfolder(dir)?;
        }
        if !self.repo_names.is_empty() && self.repo_names.len() != dirs.len() {
            return Err(format!(
                "--repo-name was given {} time(s) for {} --repo; give one name per repo, in the \
                 same order as the repos",
                self.repo_names.len(),
                dirs.len()
            ));
        }
        if dirs.len() > 1 && self.repo_names.is_empty() {
            return Err(format!(
                "{} repos were given with --repo, so each needs a --repo-name OWNER/REPO (a folder \
                 name is not a repository name, and two repos can share one)",
                dirs.len()
            ));
        }
        let mut sources: Vec<(String, PathBuf)> = Vec::with_capacity(dirs.len());
        for (i, dir) in dirs.iter().enumerate() {
            let name = source_name(dir, self.repo_names.get(i).map(String::as_str))?;
            if let Some((_, other)) = sources.iter().find(|(n, _)| *n == name) {
                return Err(format!(
                    "--repo-name {name} is used for both {} and {}; each repo needs its own name",
                    other.display(),
                    dir.display()
                ));
            }
            let canonical = dir.canonicalize().unwrap_or_else(|_| dir.clone());
            if let Some((other, _)) = sources
                .iter()
                .find(|(_, d)| d.canonicalize().unwrap_or_else(|_| d.clone()) == canonical)
            {
                return Err(format!(
                    "{} was given more than once (as {other} and as {name})",
                    dir.display()
                ));
            }
            sources.push((name, dir.clone()));
        }
        Ok(sources)
    }

    /// Where this run's incremental-scan cache and integrity ledger live: the single repo's own
    /// pair (so every key already on disk stays valid), or ONE pair for the whole set of repos.
    pub fn state_paths(&self) -> (PathBuf, PathBuf) {
        let dirs = self.repo_dirs();
        if dirs.len() == 1 {
            (manifest_cache_path(&dirs[0]), ledger_path(&dirs[0]))
        } else {
            (
                camerata_server::scan_cache::state_dir::project_manifest_cache_path(&dirs),
                camerata_server::scan_cache::state_dir::project_ledger_path(&dirs),
            )
        }
    }

    /// The client-tooling decision this run carries into the preview pass, the ledger and the
    /// report.
    pub fn client_tooling(&self) -> camerata_server::client_lock::ClientTooling {
        camerata_server::client_lock::ClientTooling::new(
            self.client_engagement,
            self.run_client_tooling,
        )
    }

    /// The run's controls: the environment's efficiency switches, then the flags over them, and
    /// the validated cap. `Err` on an unknown measure, a malformed entry or a bad cap, before
    /// anything is read or spent.
    pub fn run_controls(&self) -> Result<camerata_server::cost_cap::RunControls, String> {
        let mut efficiency = camerata_server::efficiency::EfficiencyConfig::from_env()?;
        for entry in &self.efficiency {
            efficiency
                .apply_entry(entry)
                .map_err(|e| format!("--efficiency: {e}"))?;
        }
        let max_cost_usd = self
            .max_cost_usd
            .map(camerata_server::cost_cap::RunControls::validate_cap)
            .transpose()?;
        let defaults = camerata_api_types::project::ReviewSettings::default();
        let escalation_rate_per_kloc = match self.escalation_rate {
            None => defaults.escalation_rate_per_kloc,
            Some(rate) if rate.is_finite() && rate >= 0.0 => rate,
            Some(rate) => {
                return Err(format!(
                    "--escalation-rate must be zero or a positive number of escalations per \
                     1,000 lines (got {rate})"
                ))
            }
        };
        Ok(camerata_server::cost_cap::RunControls {
            scope: camerata_server::onboard::scope::ScanScope::from_patterns(&self.exclude)
                .map_err(|e| format!("--exclude: {e}"))?,
            stored_spend_usd: 0.0,
            review: camerata_api_types::project::ReviewSettings {
                escalation_rate_per_kloc,
                escalation_floor: self.escalation_floor.unwrap_or(defaults.escalation_floor),
                over_budget_reasons: defaults.over_budget_reasons,
                group_review_model: self.group_review_model.clone().unwrap_or_default(),
                dup_check_model: self.dup_check_model.clone().unwrap_or_default(),
                finder_model: String::new(),
                clone_judge_model: String::new(),
                rule_fit_model: self.rule_fit_model.clone().unwrap_or_default(),
                // The chat is not part of an inspection (#454).
                chat_model: String::new(),
                sample_size_per_run: defaults.sample_size_per_run,
                finder: defaults.finder,
                finder_moved_to_agent: false,
                finder_rule_index: self.finder.checked_rule_index(self.client_engagement)?,
            },
            efficiency,
            max_cost_usd,
            estimate_hint_usd: None,
            fix_model: self.fix_model.clone(),
            clone_judge_model: self.clone_judge_model.clone(),
            consensus: self.consensus,
            finder: self.finder.finder,
            finder_model: self.finder.model.clone(),
            finder_force_pieces: self.finder.force_pieces,
            checkpoint: camerata_server::cost_checkpoint::CheckpointSettings::default(),
            // No project on the command line: the setting's default (#1023).
            batch_highlight_budget: Default::default(),
            compare_app_and_server: camerata_api_types::features::Feature::CompareAppAndServer
                .on_in_environment(),
            compare_app_and_database: camerata_api_types::features::Feature::CompareAppAndDatabase
                .on_in_environment(),
            more_ends: camerata_server::more_ends::MoreEnds::from_env(),
            text_per_place: camerata_api_types::features::Feature::TextPerPlace.on_in_environment(),
            operator_lines: Default::default(),
        })
    }
}

/// Print each start warning as `warning: <text>`, the line the operator sees on stderr.
pub fn write_start_warnings(out: &mut impl std::io::Write, warnings: &[String]) {
    for w in warnings {
        let _ = writeln!(out, "warning: {w}");
    }
}

/// What [`run_inspect`] reports back to its caller. `main.rs`'s handler prints this; tests
/// assert on the struct directly rather than parsing stdout.
#[derive(Debug, Clone)]
pub struct InspectOutcome {
    pub export_path: PathBuf,
    pub export_zip_bytes: usize,
    pub backend: ProjectBackend,
    /// Whether the scan ran as a Message Batch (the resolved mode, forced or default).
    pub batch: bool,
    /// Real token usage + cost for this run's AI passes (audit + calibration), when the AI
    /// review actually ran. `None` on an AI-off / compliance-blocked (floor-only) run — see
    /// `ScanReport::actual_usage`'s own doc comment.
    pub actual_usage: Option<ActualUsage>,
    pub findings_count: usize,
    /// The pipeline-integrity ledger summary (see [`render_ledger_summary`]) — stages,
    /// detection families, not-run rules, and any `FailedPass` disclosures, rendered from
    /// `report.ledger`/`report.failed_passes` exactly as they stood after the scan's final
    /// reconciliation pass. Printed by [`format_outcome_report`]; tests assert on this field
    /// directly rather than parsing stdout, matching this module's existing convention.
    pub ledger_summary: String,
    /// Where this run's pipeline-integrity ledger was written, for passing to
    /// `camerata integrity-gate --ledger`.
    ///
    /// Reported because it is no longer guessable. It used to be
    /// `<repo>/.camerata-scan-ledger.json`, which an operator could type from memory; it now
    /// lives in a per-user state directory under a hashed key (see [`ledger_path`]). A path
    /// nobody can derive and nothing prints is a gate nobody runs.
    pub ledger_path: PathBuf,
    /// The release gate's verdict line (`release gate: passed (6 checks)`): proof, in the
    /// operator's output, that the gate ran over the zip that was just written.
    pub release_gate: String,
    /// Per-stage token, cache and cost telemetry for this run (also persisted on the operator
    /// ledger at [`ledger_path`]). Printed as a table at the end of the run; deliberately NOT
    /// part of the export. `None` when no model call ran.
    pub stage_telemetry: Option<camerata_server::stage_telemetry::StageTelemetry>,
    /// The pre-flight estimate that was printed before the first model call (`None` when no
    /// model call was going to be made).
    pub preflight: Option<String>,
    /// Which token-efficiency measures were on for this run.
    pub efficiency: camerata_server::efficiency::EfficiencyConfig,
    /// What the spend limit did, when one was set. Operator-only: it carries dollar figures.
    pub cost_cap: Option<camerata_server::cost_cap::CostCapRecord>,
    /// What an outage stop left undone, when the run stopped because the model provider could not
    /// be reached. Operator-only.
    pub outage: Option<camerata_server::run_health::OutageRecord>,
    /// Why the run did not complete ([`camerata_server::onboard::ScanReport::incomplete_reasons`]);
    /// empty for a complete run. Non-empty only on an `--internal` run, because a client run
    /// that is incomplete writes no export and returns [`InspectError::IncompleteRun`] instead.
    pub incomplete_reasons: Vec<String>,
    /// One structured line per failed part, for stderr (see
    /// [`camerata_server::failure_report`]). The full report is at the path the ledger summary
    /// names.
    pub failure_lines: Vec<String>,
    /// The saved run this inspection is (`camerata inspect --resume <id>` runs what remains).
    /// `None` when the run could not be saved.
    pub run_id: Option<String>,
    /// What the saved run wants the operator to know that is not a failure
    /// (`RunRecord::notes`: a model call made with no prompt seed in scope, say). Printed in the
    /// summary; empty when the run could not be saved or has nothing to say.
    pub run_notes: Vec<String>,
}

impl InspectOutcome {
    /// True when the run stopped because the model provider could not be reached, so the
    /// inspection is incomplete and can be run again later.
    pub fn outage_stopped(&self) -> bool {
        self.outage.is_some()
    }

    /// The process exit code this outcome calls for: [`EXIT_INCOMPLETE_RUN`] when an outage
    /// stopped the run (the stop reason is in run.json), [`EXIT_COST_CAPPED`] when the spend limit
    /// did, [`EXIT_INCOMPLETE_RUN`] for any other incomplete run, else 0.
    pub fn exit_code(&self) -> i32 {
        if self.outage_stopped() {
            EXIT_INCOMPLETE_RUN
        } else if self.cost_capped() {
            EXIT_COST_CAPPED
        } else if !self.incomplete_reasons.is_empty() {
            EXIT_INCOMPLETE_RUN
        } else {
            0
        }
    }

    /// True when the spend limit stopped part of the run, so the export is incomplete.
    pub fn cost_capped(&self) -> bool {
        self.cost_cap
            .as_ref()
            .is_some_and(camerata_server::cost_cap::CostCapRecord::stopped_the_run)
    }
}

/// The exit code `camerata inspect` uses when the release gate refuses the export (the
/// integrity gate's is 2). The zip is never written.
pub const EXIT_RELEASE_BLOCKED: i32 = 3;

/// The exit code when the spend limit (`--max-cost-usd`) stopped the run. A client export is
/// refused and nothing is written; an `--internal` export is written, marked incomplete.
pub const EXIT_COST_CAPPED: i32 = 4;

/// The exit code of an incomplete run that `--resume` finishes ("incomplete, resume me"): a part
/// failed after its retries and its second try, or the run stopped because the model provider
/// could not be reached (a dropped connection still down after the whole network wait, three
/// transport failures in a row, or one auth or billing failure). The stop reason is written in
/// run.json (`incomplete_reasons`), and every part an outage left unsent is on the ledger as not
/// run with class `outage_stop`. Nothing was written for a client; an `--internal` export is
/// written, marked INTERNAL INCOMPLETE. Owner's binding answer (2026-11-30): an outage stop has
/// no code of its own. Distinct from 3 (release gate refused) and 4 (spend limit).
pub const EXIT_INCOMPLETE_RUN: i32 = 6;

/// The exit code for an incomplete run: the plain incomplete code when an outage stopped it (an
/// outage outranks the spend limit), the spend-limit code when the limit did, else the plain
/// incomplete code.
fn incomplete_exit_code(outage: bool, cost_capped: bool) -> i32 {
    if outage {
        EXIT_INCOMPLETE_RUN
    } else if cost_capped {
        EXIT_COST_CAPPED
    } else {
        EXIT_INCOMPLETE_RUN
    }
}

/// Why an inspection produced no export.
#[derive(Debug)]
pub enum InspectError {
    /// A pipeline or argument failure, with its plain-language message.
    Failed(String),
    /// The release gate refused the export: a secret value (or an inconsistency) was found in
    /// the package it just built. Nothing was written.
    ReleaseBlocked(camerata_server::release_gate::GateFailure),
    /// A client export was refused because the run did not complete (raised by the package
    /// assembly; the pipeline wraps it as [`InspectError::IncompleteRun`] with the run's report).
    Incomplete(camerata_server::report_export::RunIncomplete),
    /// The same refusal, with what the run did and did not do. No zip was written.
    IncompleteRun(Box<IncompleteRun>),
    /// `--resume` was given a run that is already complete: nothing to do, and it says so.
    AlreadyComplete(String),
    /// The operator stopped the run (Ctrl+C or SIGTERM, #583): nothing more was sent, the live
    /// batches were canceled, and `--resume` runs what remains.
    StoppedByOperator(Box<operator_stop::OperatorStopped>),
}

/// A client export refused because the run did not complete, with the run's own account.
#[derive(Debug)]
pub struct IncompleteRun {
    /// The refusal and its reasons.
    pub refusal: camerata_server::report_export::RunIncomplete,
    /// The ledger summary (including FAILED PASSES), as for a run that exported.
    pub ledger_summary: String,
    /// Where the operator ledger was written.
    pub ledger_path: PathBuf,
    /// One structured line per failure, for stderr.
    pub failure_lines: Vec<String>,
    /// The saved run, so the operator can resume it.
    pub run_id: Option<String>,
    /// The saved run's notes (see [`InspectOutcome::run_notes`]), for stderr.
    pub run_notes: Vec<String>,
}

impl InspectError {
    /// The process exit code for this failure.
    pub fn exit_code(&self) -> i32 {
        match self {
            InspectError::Failed(_) => 1,
            InspectError::ReleaseBlocked(_) => EXIT_RELEASE_BLOCKED,
            InspectError::Incomplete(refusal) => {
                incomplete_exit_code(refusal.outage, refusal.cost_capped)
            }
            InspectError::IncompleteRun(run) => {
                incomplete_exit_code(run.refusal.outage, run.refusal.cost_capped)
            }
            InspectError::AlreadyComplete(_) => 0,
            InspectError::StoppedByOperator(stopped) => stopped.signal.exit_code(),
        }
    }
}

/// What to tell the operator when the gate refused because a rule is split between options with no
/// decision: the rules are named, and the decision is made in the desktop app, then exported.
/// `camerata inspect` cannot make it (convention model design, ruling A3).
fn split_rule_hint(failure: &camerata_server::release_gate::GateFailure) -> Option<String> {
    use camerata_server::release_gate::CheckId;
    let rules: Vec<&str> = failure
        .report
        .problems()
        .filter(|(check, _)| *check == CheckId::SplitRuleWithoutDecision)
        .map(|(_, p)| p.location.as_str())
        .collect();
    if rules.is_empty() {
        return None;
    }
    Some(format!(
        "A client package cannot be exported while a rule is split between options with no \
         decision: {}. Decide each split in the desktop app (accept an option, or leave it to the \
         client), then export from there. `camerata inspect` cannot make that decision.",
        rules.join(", ")
    ))
}

impl std::fmt::Display for InspectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InspectError::Failed(message) => write!(f, "{message}"),
            InspectError::ReleaseBlocked(failure) => {
                write!(f, "{failure}")?;
                if let Some(hint) = split_rule_hint(failure) {
                    write!(f, "\n{hint}")?;
                }
                Ok(())
            }
            InspectError::Incomplete(refusal) => write!(f, "{refusal}"),
            InspectError::IncompleteRun(run) => write!(
                f,
                "{}\n\n{}\nintegrity ledger: {}",
                run.refusal,
                run.ledger_summary,
                run.ledger_path.display()
            ),
            InspectError::AlreadyComplete(message) => write!(f, "{message}"),
            InspectError::StoppedByOperator(stopped) => write!(f, "{stopped}"),
        }
    }
}

impl std::error::Error for InspectError {}

impl From<String> for InspectError {
    fn from(message: String) -> Self {
        InspectError::Failed(message)
    }
}

/// Validate the arguments BEFORE touching the filesystem for real work or resolving a
/// backend — every case here is a user-fixable mistake, never a model call, so it's cheap to
/// check eagerly with a clear message rather than surfacing a deep-stack I/O error later.
///
/// `has_api_key` is passed in (rather than this function reading the environment itself) so
/// callers — including tests — can exercise the api+key / api+no-key / batch branches
/// deterministically without mutating real process env state. [`run_inspect`] is the only
/// production caller, and it passes the presence the shared resolver finds (the key saved in
/// the app first, `ANTHROPIC_API_KEY` as the fallback; see [`api_key_present`]).
pub fn validate_args(args: &InspectArgs, has_api_key: bool) -> Result<(), String> {
    let controls = args.run_controls()?;
    // The finder settings that cannot go together are refused here, before anything is read or
    // spent. A re-inspection of only what changed is checked once the run's baseline is known.
    camerata_server::ai_audit::agent_finder::run::refuse_unsupported_finder_settings(
        &controls,
        false,
        !args.client_engagement,
    )?;
    require_client_lock(args)?;
    let mut probe = ReportOptions {
        client_name: args.client.clone(),
        ..ReportOptions::default()
    };
    // As the package prints it: a name of nothing but a dash is no name.
    probe.put_client_punctuation();
    camerata_server::report_export::require_client_name(&probe)
        .map_err(|e| format!("--client: {e}"))?;
    args.resolve_sources()?;
    let export_dir: &Path = match args.export.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if !export_dir.is_dir() {
        return Err(format!(
            "--export directory {} does not exist",
            export_dir.display()
        ));
    }
    if args.batch && args.realtime {
        return Err("--batch and --realtime cannot both be given (pick one mode)".to_string());
    }
    if args.batch && !matches!(args.backend, ProjectBackend::Api) {
        return Err(
            "--batch requires --backend api (Anthropic Message Batches is an API-only feature; \
             the CLI/subscription backend has no batches endpoint)"
                .to_string(),
        );
    }
    if args.batch && !has_api_key {
        return Err(
            "--batch requires an Anthropic API key, either the one saved in the app (Settings, \
             Chat backend, API) or ANTHROPIC_API_KEY (Message Batches needs the API backend WITH \
             a configured key)"
                .to_string(),
        );
    }
    Ok(())
}

/// The client-engagement lock ([`camerata_server::client_lock::refusal`]) for this run: the
/// backend and every model the scan may use (each resolved exactly as the scan resolves it,
/// environment overrides included). Pure apart from those environment reads; runs before any
/// file is read.
pub fn require_client_lock(args: &InspectArgs) -> Result<(), String> {
    let controls = args.run_controls()?;
    let models = camerata_server::client_lock::models_a_scan_may_use(
        args.model.as_deref(),
        args.calibration_model.as_deref(),
        false,
        &controls,
    );
    match camerata_server::client_lock::refusal(args.client_engagement, args.backend, &models) {
        None => Ok(()),
        Some(why) => Err(format!(
            "{why} Run it with `--backend api` and Anthropic models (`--model claude-...`), or \
             pass `--internal` if this is your own development and not client work."
        )),
    }
}

/// The rule ids/directives a FRESH onboarding scan pre-checks with no human override — i.e.
/// every [`ProposedRule`] with `is_auto_recommended` set (grounded/verified rules; see that
/// field's own doc comment — `draft`/`needs_recheck` rules are listed but require an explicit
/// opt-in, so they're excluded here exactly like an untouched onboarding table would leave
/// them unchecked). This is the "curation defaults" half of the brownfield flow.
///
/// Mirrors `crates/ui/src/cockpit/rules.rs`'s `resolve_directive` closure evaluated with an
/// EMPTY "chosen" map (nothing manually picked) — precisely the state a first, human-untouched
/// scan is in. The model's OWN automatic alternative recommendation (deciding WHICH
/// alternative actually applies, e.g. by reading the codebase) still happens downstream,
/// inside `audit_repos`, whenever it is given the loaded corpus (see this module's own doc
/// comment); this function only decides which rules enter the scan at all, using each rule's
/// pre-declared `default_option` as the starting directive — exactly the directive a human who
/// changed nothing in the table would have sent.
///
/// The selection and its directives are made by the server's
/// [`camerata_server::onboard::curated_rule_selection`], the function the run import (#858) reads
/// a saved run's rule selection back through, so the two cannot drift apart.
pub fn curated_rule_selection(proposed: &[ProposedRule]) -> Vec<SelectedRule> {
    camerata_server::onboard::curated_rule_selection(proposed)
}

/// Remove a pre-2026-10-18 bookkeeping file from the scanned repository, if one is there.
///
/// Only removes a file that PARSES as the thing we claim it is. The `.camerata-` prefix is
/// ours by convention, but a convention is not proof, and deleting an unreadable file from a
/// client's repository on the strength of its name is not a trade worth making. Anything that
/// does not parse is left alone and reported, so an operator sees it rather than losing it.
fn clean_legacy_repo_file<T: serde::de::DeserializeOwned>(repo: &Path, basename: &str) {
    let legacy = repo.join(basename);
    if !legacy.exists() {
        return;
    }
    let parses = std::fs::read(&legacy)
        .ok()
        .and_then(|b| serde_json::from_slice::<T>(&b).ok())
        .is_some();
    if !parses {
        eprintln!(
            "camerata inspect: {} exists in the scanned repo but is not a readable Camerata \
             {basename}; leaving it alone rather than deleting a file we cannot identify.",
            legacy.display()
        );
        return;
    }
    match std::fs::remove_file(&legacy) {
        Ok(()) => eprintln!(
            "camerata inspect: removed {} — Camerata's bookkeeping now lives in {} and is no \
             longer written into the scanned repository.",
            legacy.display(),
            camerata_state_dir().display()
        ),
        Err(e) => eprintln!(
            "camerata inspect: could not remove the legacy {} ({e}); it is harmless (the scan \
             excludes it) but can be deleted by hand.",
            legacy.display()
        ),
    }
}

/// Best-effort load: any error (missing file, corrupt JSON, a schema from a future/older
/// binary version) degrades to `None` — exactly `audit_repos`'s own "no cache" full-scan path,
/// never a hard failure over a cache file that is, by construction, disposable.
///
/// A manifest from an older schema (`ScanManifest::is_current`) is never reused AND is deleted
/// on the spot: a version 1 manifest holds findings stored before construction-time secret
/// redaction, so it can hold a raw secret value, and "ignored" is not the same as "gone"
/// (docs/design/2026-10-23_secret-redaction-and-release-gate.md, path E2).
fn load_prior_manifest(path: &Path) -> Option<ScanManifest> {
    let bytes = std::fs::read(path).ok()?;
    let manifest: ScanManifest = serde_json::from_slice(&bytes).ok()?;
    if manifest.is_current() {
        return Some(manifest);
    }
    match std::fs::remove_file(path) {
        Ok(()) => eprintln!(
            "camerata inspect: removed the incremental-scan cache at {} (written by an older              version; the next run does a full scan)",
            path.display()
        ),
        Err(e) => eprintln!(
            "camerata inspect: could not remove the outdated incremental-scan cache at {}              ({e}); it will not be used, but delete it by hand",
            path.display()
        ),
    }
    None
}

/// Best-effort save. Failing to persist the cache never fails the inspection itself — it just
/// means the NEXT run does a full scan instead of an incremental one.
fn save_manifest(path: &Path, manifest: &ScanManifest) {
    let Ok(bytes) = serde_json::to_vec_pretty(manifest) else {
        return;
    };
    // Best-effort: a failure here surfaces as the write error below, which is already
    // non-fatal (the next run does a full scan instead).
    let _ = std::fs::create_dir_all(camerata_state_dir());
    if let Err(e) = std::fs::write(path, bytes) {
        eprintln!(
            "camerata inspect: could not persist the incremental-scan cache at {}: {e} (the \
             next run will do a full scan instead)",
            path.display()
        );
    }
}

/// Best-effort save of the completed scan's pipeline-integrity ledger, at [`ledger_path`]
/// (re-exported above; beside the manifest cache, likewise disposable and never in the repo).
///
/// # Why this file exists (W6 / I2)
///
/// Before this, a `ScanLedger` lived only in memory: `render_ledger_summary` printed a
/// human-readable digest and the ledger itself was dropped with the process. So the one
/// artifact that records whether everything which was SUPPOSED to run actually ran could not
/// be re-examined, diffed against a previous scan, or checked by anything other than a person
/// reading the digest at the moment it scrolled past. `camerata integrity-gate` reads this
/// file. A ledger is a few kB of JSON; the scan that produced it is dollars and hours.
///
/// A persistence failure never fails the
/// inspection — but unlike the scan cache (whose absence costs one full re-scan) the absence
/// of this file makes `camerata integrity-gate` exit `2` (gate unavailable) rather than `0`,
/// so a silent write failure can never read as a passing gate.
fn save_ledger(path: &Path, ledger: &camerata_server::scan_ledger::ScanLedger) {
    let Ok(bytes) = serde_json::to_vec_pretty(ledger) else {
        return;
    };
    // Unlike the scan cache, a missing ledger makes `camerata integrity-gate` exit 2 rather
    // than 0, so the directory must exist before the write is attempted.
    if let Err(e) = std::fs::create_dir_all(camerata_state_dir()) {
        eprintln!(
            "camerata inspect: could not create {} ({e}); the pipeline-integrity ledger will \
             not be persisted and `camerata integrity-gate` will report itself unavailable.",
            camerata_state_dir().display()
        );
        return;
    }
    if let Err(e) = std::fs::write(path, bytes) {
        eprintln!(
            "camerata inspect: could not persist the pipeline-integrity ledger at {}: {e} \
             (`camerata integrity-gate` will report itself unavailable rather than passing)",
            path.display()
        );
    }
}

/// Where the operator's triage log goes for the export zip at `export`: in the zip's own folder,
/// named for the zip and marked internal (`out.zip` gives `out-triage-log-INTERNAL.csv`).
pub fn triage_log_path_beside(export: &Path) -> PathBuf {
    let stem = export.file_stem().map_or_else(
        || "export".to_string(),
        |s| s.to_string_lossy().into_owned(),
    );
    export.with_file_name(format!("{stem}-triage-log-INTERNAL.csv"))
}

/// Write the operator's triage log beside the export zip at `export` (see
/// [`triage_log_path_beside`]) and return where it went. The same file the review screen's
/// "Download triage log" saves, built by the same function: its first line marks it internal. It
/// is never put in the zip.
pub fn write_triage_log_beside_zip(
    report: &camerata_server::onboard::SealedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    review: &camerata_api_types::project::ReviewSettings,
    export: &Path,
) -> Result<PathBuf, String> {
    let dispositions: HashMap<String, camerata_server::report_export::DispositionWire> =
        HashMap::new();
    // The escalation line is marked again from the run's rules and settings, as the app's
    // exports do ([`camerata_server::report_export::re_mark_line`]); the scan's own line was
    // marked before those rules were at hand.
    let marked = camerata_server::report_export::re_mark_line(report, review, corpus);
    let reviewed =
        camerata_server::report_export::ReviewedReport::unreviewed(&marked, &dispositions);
    let csv =
        camerata_server::xlsx_export::triage_log::operator_csv(&reviewed, corpus, &HashMap::new())
            .map_err(|e| format!("{e:#}"))?;
    let path = triage_log_path_beside(export);
    std::fs::write(&path, csv).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Build the product-export ZIP bytes for `report`, via the EXACT SAME `report_export` /
/// `xlsx_export` / zip-assembly functions the `POST /api/projects/:id/product-export` HTTP
/// handler (`export_product`) calls, in the same order, with the same "nothing manually
/// triaged yet" defaults a headless run implies: an empty client-disposition map and
/// `ReportOptions::default()` folded through `apply_env_defaults()` — exactly like that
/// handler. Pure aside from the `compile_pdf` shell-out to `typst`; no filesystem writes.
/// Returns `(filename_stem, zip_bytes)`.
///
/// `report: &SealedReport` (Pass-1 W1 seal fix) — the caller, [`run_inspect_with_key_presence`],
/// seals the report AFTER its own row-adding passes (the preview-linter merge, the dep-audit,
/// and the evidence-of-violation gate) have all already run, exactly mirroring the server's
/// `export_product` handler's own sealing point. See `ScanReport::seal`'s doc comment.
pub async fn build_product_export_bytes(
    report: &camerata_server::onboard::SealedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    review: &camerata_api_types::project::ReviewSettings,
    client: &str,
    clones: &camerata_server::export_recheck::RepoClones,
) -> Result<(String, Vec<u8>), InspectError> {
    let released =
        release_product_export(report, corpus, review, None, client, false, clones, &[]).await?;
    Ok((released.stem, released.bytes))
}

/// [`build_product_export_bytes`] with the gate's record of what it checked kept, for the
/// operator-facing summary line. `clones` are the inspected repositories' folders and are always
/// required: a client export (`internal` false) re-checks each row's evidence against them and is
/// refused when one cannot be read. There is no way to skip the re-check on a client export. `pub`
/// so the integration tests can drive the export without a scan.
#[allow(clippy::too_many_arguments)]
pub async fn release_product_export(
    report: &camerata_server::onboard::SealedReport,
    corpus: Option<&camerata_rules::RuleSet>,
    review: &camerata_api_types::project::ReviewSettings,
    model: Option<camerata_server::ModelRecord>,
    client: &str,
    internal: bool,
    clones: &camerata_server::export_recheck::RepoClones,
    repo_dirs: &[PathBuf],
) -> Result<camerata_server::release_gate::ReleasedZip, InspectError> {
    let dispositions: HashMap<String, camerata_server::report_export::DispositionWire> =
        HashMap::new();
    // The escalation line is marked again from the run's rules and the run's settings, as every
    // export of the app does ([`camerata_server::report_export::re_mark_line`]): the scan marked
    // its own line before those rules were at hand, so the saved line may read a row as not held
    // that the report's held bucket holds.
    let marked = camerata_server::report_export::re_mark_line(report, review, corpus);
    let mut reviewed =
        camerata_server::report_export::ReviewedReport::unreviewed(&marked, &dispositions);
    // A client export re-checks each row's evidence against the clone at the inspected commit
    // (#559); a clone that cannot be read refuses the export, and a row it holds has no reviewer
    // decision here, so the release gate refuses the export naming it. The operator's own
    // (internal) review is not re-checked.
    if !internal {
        let holds = camerata_server::export_recheck::find_holds(
            &marked,
            &reviewed.report().findings,
            clones,
        )
        .await
        .map_err(|refusal| InspectError::Failed(refusal.to_string()))?;
        reviewed = reviewed.with_recheck_holds(&camerata_server::export_recheck::records_at(
            &holds,
            &chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        ));
    }
    let mut options = ReportOptions::default();
    options.apply_env_defaults();
    options.model = model;
    options.client_name = client.to_string();
    options.put_client_punctuation();
    // `--internal` is the operator's own review: only then may an export come from a run that
    // did not complete, and it is marked INTERNAL INCOMPLETE.
    options.internal = internal;
    // The folders the run read: no client file may name one.
    options.operator_roots = repo_dirs.to_vec();

    let package = camerata_server::release_gate::build_product_package(&reviewed, corpus, &options)
        .await
        .map_err(|e| {
            // A client export of a run that did not complete is refused before anything is built.
            let e = match e.downcast::<camerata_server::report_export::RunIncomplete>() {
                Ok(incomplete) => return InspectError::Incomplete(incomplete),
                Err(e) => e,
            };
            match e.downcast::<camerata_server::release_gate::ReleaseError>() {
                // The assembly checks the PDF's data before it compiles it.
                Ok(camerata_server::release_gate::ReleaseError::Blocked(failure)) => {
                    InspectError::ReleaseBlocked(failure)
                }
                Ok(other) => InspectError::Failed(other.to_string()),
                Err(e) => InspectError::Failed(e.to_string()),
            }
        })?;
    let released = if internal {
        camerata_server::release_gate::release_internal(package)
    } else {
        camerata_server::release_gate::release(package)
    };
    released.map_err(|e| match e {
        camerata_server::release_gate::ReleaseError::Blocked(failure) => {
            InspectError::ReleaseBlocked(failure)
        }
        other => InspectError::Failed(other.to_string()),
    })
}

/// Render the run's actual token usage + cost for the CLI's final stdout line — the number
/// the refinement loop's budget depends on (see this module's doc comment). Sourced entirely
/// from [`ScanReport::actual_usage`] (`ai_audit::ActualUsage`), the SAME per-run meter
/// `audit_repos` stamps onto every report; this function only formats it, it does no
/// accounting of its own.
pub fn format_usage_report(usage: Option<&ActualUsage>, batch: bool) -> String {
    let mode = if batch {
        "batch (Anthropic Message Batches, ~50% off real-time pricing)"
    } else {
        "real-time"
    };
    match usage {
        None => format!("Token usage: none recorded (no AI review ran this scan) — mode: {mode}"),
        Some(u) => {
            let cost = if u.cost_complete {
                format!("${:.4}", u.cost_usd)
            } else if u.calls == 0 {
                "$0.0000".to_string()
            } else {
                format!(
                    "${:.4} (PARTIAL — not every call reported a cost)",
                    u.cost_usd
                )
            };
            format!(
                "Token usage — input: {}, output: {}, cache read: {}, cache write: {}, calls: \
                 {}, cost: {cost}, mode: {mode}",
                u.input_tokens,
                u.output_tokens,
                u.cache_read_input_tokens,
                u.cache_creation_input_tokens,
                u.calls,
            )
        }
    }
}

/// The real pipeline, parameterized by API-key presence so tests never depend on (or mutate)
/// process env state — see [`validate_args`]'s doc comment for the same rationale.
/// [`run_inspect`] is the thin, production-only wrapper that resolves the key from the real
/// Keychain (env fallback) and delegates to the same pipeline.
///
/// This entry point builds NO credential store of its own: it hands the pipeline an EMPTY
/// in-memory one, so a test that injects `has_api_key` never touches the real Keychain. (The
/// shared resolver still falls back to `ANTHROPIC_API_KEY`, exactly as it does everywhere.)
pub async fn run_inspect_with_key_presence(
    args: InspectArgs,
    has_api_key: bool,
) -> Result<InspectOutcome, InspectError> {
    run_inspect_pipeline(
        args,
        has_api_key,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Arc::new(camerata_server::operator_stop::RunControl::new()),
    )
    .await
}

/// The pipeline body shared by [`run_inspect`] and [`run_inspect_with_key_presence`]. `creds`
/// is the store the audit's `Llm` reads its Anthropic key from when it is built
/// (`credentials::anthropic_api_key`), so the key the app saved is the key this run uses.
async fn run_inspect_pipeline(
    args: InspectArgs,
    has_api_key: bool,
    creds: &dyn camerata_server::credentials::CredentialStore,
    control: Arc<camerata_server::operator_stop::RunControl>,
) -> Result<InspectOutcome, InspectError> {
    run_inspect_pipeline_controlled(
        args,
        has_api_key,
        creds,
        Seams {
            resume: None,
            llm: None,
            preflight_sink: &|text| print!("{text}"),
            tools: None,
        },
        control,
    )
    .await
}

/// The test seams of the pipeline. Production passes no model (the real `Llm` is built from the
/// credential store) and prints the pre-flight estimate to stdout the moment it is ready.
pub struct Seams<'a> {
    /// A scripted model to run the audit over instead of the real `Llm` (no network).
    pub llm: Option<&'a dyn camerata_server::llm::LlmPort>,
    /// Receives the pre-flight estimate text BEFORE the first model call is made.
    pub preflight_sink: &'a (dyn Fn(&str) + Sync),
    /// The id of a saved run to resume instead of starting a new one (see [`resume_inspect`]).
    pub resume: Option<String>,
    /// Where the pinned scan tools live and where a missing one downloads from (#587). `None`
    /// is the product's: the per-user tooling folder and the official release locations. Tests
    /// pass a temporary folder and a source that serves fake archives.
    pub tools: Option<&'a camerata_server::pinned_tools::ToolEnv>,
}

/// The one line a paid run refuses with on a machine Camerata does not run on (an Intel Mac: the
/// owner's ruling on #587), from the run's tool environment or, when it has none, this machine.
pub fn machine_refusal(
    tools: Option<&camerata_server::pinned_tools::ToolEnv>,
) -> Option<&'static str> {
    camerata_server::pinned_tools::platform::run_machine_refusal(tools)
}

/// The tool list's heading in the pre-start output and in `--plan-only`.
pub const TOOLS_HEADING: &str = "== TOOLS ==";

/// Decide this run's tool set from the stacks it detected and the rules it previews, print the
/// list to `sink`, then provision every missing tool, before the first model call (#587). The
/// same server functions the app's pre-flight calls
/// ([`camerata_server::pinned_tools::required_tool_set`], `provision_tool_set`).
///
/// A client run is refused when a tool cannot be provisioned on this machine; any run is refused
/// when provisioning a tool fails. The refusal says nothing was sent to a model, because nothing
/// was.
pub async fn provision_run_tools(
    tools: &camerata_server::pinned_tools::ToolEnv,
    sources: &[(String, PathBuf)],
    preview_rules: &[camerata_server::onboard::SelectedRule],
    corpus: Option<&camerata_rules::RuleSet>,
    scope: &camerata_server::onboard::scope::ScanScope,
    client_engagement: bool,
    sink: &(dyn Fn(&str) + Sync),
) -> Result<camerata_server::pinned_tools::ToolSetReport, InspectError> {
    // Intel Macs are not supported (the owner's ruling): one plain line, before anything else.
    if let Some(line) = tools.machine_refusal() {
        return Err(InspectError::Failed(line.to_string()));
    }
    // A run that needs the system git, on a machine without it (#587): one plain line, beside
    // the machine check, before anything is installed or sent.
    if let Some(line) = tools.git_refusal(sources) {
        return Err(InspectError::Failed(line));
    }
    let required = camerata_server::pinned_tools::required_tool_set(
        sources,
        preview_rules,
        corpus,
        scope,
        true,
    );
    let before = camerata_server::pinned_tools::tool_set_report(tools, &required);
    sink(&format!("{TOOLS_HEADING}\n{}", before.render()));
    camerata_server::pinned_tools::provision_tool_set(tools, &required, client_engagement)
        .await
        .map_err(|refusal| {
            let who = if client_engagement {
                "this client inspection"
            } else {
                "this inspection"
            };
            InspectError::Failed(format!(
                "{who} did not start: {refusal}. Nothing was sent to a model."
            ))
        })
}

/// [`run_inspect_pipeline`] with its seams explicit.
pub async fn run_inspect_pipeline_with(
    args: InspectArgs,
    has_api_key: bool,
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
) -> Result<InspectOutcome, InspectError> {
    run_inspect_pipeline_controlled(
        args,
        has_api_key,
        creds,
        seams,
        Arc::new(camerata_server::operator_stop::RunControl::new()),
    )
    .await
}

/// [`run_inspect_pipeline_with`] on the run control `control`: the handle the operator's stop
/// ([`operator_stop::run_stoppable`]) holds, carried into the run's model seam so a stop reaches
/// every send and every live batch.
pub async fn run_inspect_pipeline_controlled(
    args: InspectArgs,
    has_api_key: bool,
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
    control: Arc<camerata_server::operator_stop::RunControl>,
) -> Result<InspectOutcome, InspectError> {
    // Boxed: the pipeline is one very large future, and callers (a test thread, the command line)
    // hold this one on a small stack. The box keeps theirs a pointer.
    // The pipeline is boxed before it is handed on, so only the box moves.
    let pipeline = Box::pin(run_inspect_pipeline_as(
        args,
        has_api_key,
        creds,
        seams,
        false,
        control.clone(),
    ));
    let out = Box::pin(camerata_server::operator_stop::with_run_control(
        control.clone(),
        pipeline,
    ))
    .await;
    // The run's folder is let go when the pipeline ends, whoever still holds the control, so a
    // resume (even in this same process) can open it.
    control.release_store();
    out
}

/// The one pipeline, as a new run or a resume (`rerun` false) or as a rerun of a saved run's
/// deterministic stages on this build (`rerun` true, #588). A rerun is a resume whose model seam
/// has no client behind it: every stage runs again from the saved inputs, every model reply comes
/// from the run's store, and a reply the store does not hold refuses the whole rerun. `control`
/// is the run's stop handle (#583).
async fn run_inspect_pipeline_as(
    args: InspectArgs,
    has_api_key: bool,
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
    rerun: bool,
    control: Arc<camerata_server::operator_stop::RunControl>,
) -> Result<InspectOutcome, InspectError> {
    // #592: every repo folder is absolute before anything reads or saves it, so a resume from
    // another folder reads (and the release gate checks) the folder this run read.
    let args = repo_folders::pinned(args, seams.resume.as_deref())?;
    // #897: the folders the repo folders lead to as this attempt starts, kept as operator roots
    // whatever a link in their path does later.
    let resolved_at_start = repo_folders::resolved_folders(&args);
    validate_args(&args, has_api_key)?;
    let mut controls = args.run_controls()?;
    // A rerun makes no model call, so no spend gate may stop a stage of it: the run's limit is
    // cleared for the rerun (and the stored spend is not counted against nothing).
    if rerun {
        controls.max_cost_usd = None;
    }

    // The `(name, folder)` sources: one per `--repo`, named by `--repo-name` (a lone repo with
    // no name keeps its folder's name). The name tags every finding and provenance entry, the
    // role `spec` plays in `resolve_local_sources`. Several repos are ONE project: one scan,
    // one report, one cache and one ledger.
    let sources = args.resolve_sources()?;
    // A pattern that starts with a repo name two repos share is refused, naming both: it must
    // never silently exclude in both.
    let names: Vec<String> = sources.iter().map(|(n, _)| n.clone()).collect();
    controls.scope = controls
        .scope
        .clone()
        .check_names(&names)
        .map_err(|why| InspectError::Failed(format!("--exclude: {why}")))?;
    // A file over the read limit that is not excluded by agreement, and a pattern that matches
    // only files never read anyway, are warnings printed below, never refusals. A pattern that
    // matches nothing still refuses the run.
    let (refusal, warnings) =
        camerata_server::onboard::scope::start_checks(&sources, &controls.scope).await;
    if let Some(why) = refusal {
        let patterns = controls.scope.patterns();
        let why = repo_folders::with_rename_advice(why, &args, &names, patterns);
        return Err(InspectError::Failed(why));
    }
    write_start_warnings(&mut std::io::stderr(), &warnings);
    let (manifest_path, ledger_file) = args.state_paths();
    // The operator's stop records itself in the failure report beside this ledger.
    control.set_ledger_file(ledger_file.clone());
    // ── Phase 1: stack detection + rule proposal ────────────────────────────────────────
    // #1787: the languages whose rules this inspection leaves out: the setting, or what the run
    // that is resumed or rerun started with.
    let parking = seams
        .resume
        .as_deref()
        .and_then(camerata_server::run_store::languages_parked_in)
        .unwrap_or_else(camerata_server::parked_rules::operator_parking);
    let scan = camerata_server::onboard::scan_repos_parked(
        &sources,
        Vec::new(),
        &controls.scope,
        parking.clone(),
    )
    .await;
    let selected = curated_rule_selection(&scan.proposed_rules);

    // ── Phase 2: load the corpus ONCE + derive the preview list ─────────────────────────
    // W4: `split_scannable_rules` no longer excludes anything on CI-tier grounds —
    // `excluded_mechanical` is always empty now (kept only for tuple/JSON back-compat). It
    // still derives `preview_rules` (the scan-time preview linter pass). `audit_repos` gets
    // the FULL curated `selected` — it needs every id both to arm the deterministic
    // architectural engine (`repo_selected_ids`) and to build its own semantic/AI prompt,
    // which now includes every selected, code-auditable rule (CI-tier or not).
    let (_ai_scannable_only, excluded_mechanical, preview_rules, corpus, corpus_load_failures) =
        camerata_server::split_scannable_rules_parked(selected.clone(), parking).await;
    // #816: a rule library that did not load in full starts nothing: no estimate, no model call
    // and no run folder. The same sentence as the app's, naming each file or folder; exit 1.
    camerata_server::refuse_short_rule_library(&corpus_load_failures)
        .map_err(|refusal| InspectError::Failed(refusal.message))?;
    // A multi-repo run's one cache and one ledger cover several folders; record which, so that
    // deleting any one of them can find and remove the files (see `project_files_covering`).
    // Written after the rule library check (a refused start saves nothing) and before anything
    // is spent: a cache that deletion could not find must not exist.
    if args.repo_dirs().len() > 1 {
        camerata_server::scan_cache::state_dir::write_project_repos(&args.repo_dirs()).map_err(
            |e| {
                InspectError::Failed(format!(
                    "could not record which folders this run covers in {}: {e}",
                    camerata_state_dir().display()
                ))
            },
        )?;
    }

    // ── Backend resolution + the process-local usage ledger ────────────────────────────
    // A rerun asks no model, so it needs no key: the backend resolves as the run's own did.
    let backend_resolution = resolve_backend(args.backend, has_api_key || rerun);
    // The mode: forced by `--batch` / `--realtime`, else the run's default (rank 2: a Message
    // Batch on the API backend). The CLI backend cannot batch; that is said once, here, before
    // any model call.
    let requested = if args.batch {
        Some(ScanMode::Batch)
    } else if args.realtime {
        Some(ScanMode::Parallel)
    } else {
        None
    };
    let mode_choice = camerata_server::ai_audit::resolve_scan_mode(
        requested,
        &backend_resolution,
        controls.efficiency,
    );
    if let Some(notice) = &mode_choice.notice {
        (seams.preflight_sink)(&format!("camerata inspect: {notice}\n"));
    }
    let mode = mode_choice.mode;
    let batch = mode == ScanMode::Batch;
    let model = args.model.as_deref().filter(|m| !m.trim().is_empty());
    let calibration_model = args
        .calibration_model
        .as_deref()
        .filter(|m| !m.trim().is_empty());
    let ledger = Arc::new(UsageLedger::new());

    // Sweep up bookkeeping files left in the scanned repo by a pre-2026-10-18 binary. Done
    // before the scan so this run's file collection never sees them, independently of
    // `files::is_engine_artifact` — belt and braces on the defect that put 174,236 characters
    // of Camerata's own output into an audit prompt.
    for dir in args.repo_dirs() {
        clean_legacy_repo_file::<ScanManifest>(&dir, ".camerata-scan-cache.json");
        clean_legacy_repo_file::<camerata_server::scan_ledger::ScanLedger>(
            &dir,
            ".camerata-scan-ledger.json",
        );
    }

    // ── The run store: a new run, or the saved run being resumed ───────────────────────────
    let audit_model_resolved = camerata_server::ai_audit::resolve_audit_model(model);
    let ai_scan_key = camerata_server::scan_cache::AiScanKey::new(
        &audit_model_resolved,
        calibration_model,
        &selected,
    );
    // The resolved ids (what each stage calls), so a resume notices a changed default.
    let models_record = camerata_server::run_store::ModelsRecord::from_picks(
        model,
        calibration_model,
        &controls,
        &format!("{:?}", args.backend).to_ascii_lowercase(),
        &format!("{mode:?}").to_ascii_lowercase(),
    );
    let project_key = if args.repo_dirs().len() == 1 {
        camerata_server::scan_cache::state_dir::repo_state_key(&args.repo)
    } else {
        camerata_server::scan_cache::state_dir::project_state_key(&args.repo_dirs())
    };
    // The build and rule library this run starts on, read from the running binary and the rules it
    // loaded, never from the folder it runs in.
    let engine_pin =
        camerata_server::run_store::engine_pin::EnginePin::for_run(corpus.as_ref(), &controls);
    let resumed: Option<(Arc<camerata_server::run_store::RunStore>, String)> = match &seams.resume {
        Some(run_id) if rerun => Some(
            camerata_server::run_store::open_for_rerun(
                run_id,
                &sources,
                &ai_scan_key,
                &models_record,
                &engine_pin,
                args.client_engagement,
            )
            .map_err(|e| match e {
                camerata_server::run_store::RunStoreError::AlreadyComplete(m) => {
                    InspectError::AlreadyComplete(m)
                }
                other => InspectError::Failed(other.to_string()),
            })?,
        ),
        Some(run_id) => Some(open_for_resume(
            run_id,
            &sources,
            &ai_scan_key,
            &models_record,
            &engine_pin,
            controls.max_cost_usd,
        )?),
        None => None,
    };
    // The replies a rerun needed and the run did not hold; every model seam below records here.
    let rerun_misses = resumed
        .as_ref()
        .and_then(|(store, _)| store.rerun_misses().cloned());
    // A resumed run is held to the whole run's spend: what its stored replies cost counts toward
    // `--max-cost-usd`, every stored dollar of it, the finder's stored pieces included. The meter
    // takes off again whatever a checkpoint replays onto it, so a stored dollar is counted once,
    // at every moment. A stored reply that cannot be priced refuses a resume under a limit (#576).
    let mut group_review_notice: Option<String> = None;
    if let Some((store, _)) = &resumed {
        controls.stored_spend_usd = if rerun {
            0.0
        } else {
            store
                .stored_usd_for_limit(controls.max_cost_usd)
                .map_err(InspectError::Failed)?
        };
        // The batch gate counts the estimate the run saved, as the app's resume does; a batch
        // resume under a limit with none it can read is refused before any call (#926).
        if !rerun {
            controls.estimate_hint_usd = store
                .resume_batch_hint(controls.max_cost_usd, batch)
                .map_err(InspectError::Failed)?;
        }
        // The group reviewer stays on the model the run started with, whatever the default is now.
        let notice = store
            .hold_group_review_model(&mut controls, args.group_review_model.as_deref())
            .map_err(InspectError::Failed)?;
        group_review_notice = Some(notice);
        // The clone check stays on the model the run started with.
        if let Some(line) = store.hold_clone_judge_model(&mut controls) {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        // So does the rule fit judge (#616).
        if let Some(line) = store.hold_rule_fit_model(&mut controls) {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        // An agent finder run finishes its remaining pieces on the finder model it started with.
        if let Some(line) = store
            .hold_finder_model(&mut controls)
            .map_err(InspectError::Failed)?
        {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        // The run lists and compares the app and its server the way it started, or not at all.
        if let Some(line) = store.hold_compare_app_and_server(&mut controls) {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        if let Some(line) = store.hold_compare_app_and_database(&mut controls) {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        // And the other comparisons of two ends (#1808).
        if let Some(line) = store.hold_more_ends(&mut controls) {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        if let Some(line) = store.hold_text_per_place(&mut controls) {
            group_review_notice = group_review_notice.map(|n| format!("{n}\n{line}"));
        }
        // The kept model was not part of the pick the client lock checked at the top of this
        // run, so it is checked here, on every model the resumed run will call, before any call.
        let ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
        if let Some(why) = resume_client_lock_refusal(
            args.client_engagement,
            args.backend,
            model,
            calibration_model,
            &ids,
            &controls,
        ) {
            return Err(InspectError::Failed(why));
        }
    }
    let incremental_prior = match &resumed {
        // The baseline the run started from, not the one an attempt since may have replaced.
        Some((store, _)) => store.load_prior_manifest(),
        None if args.full => None,
        None => load_prior_manifest(&manifest_path),
    };

    // The agent finder reviews every file; it does not build on an earlier inspection. Refused
    // before the estimate, so before anything is spent.
    camerata_server::ai_audit::agent_finder::run::refuse_unsupported_finder_settings(
        &controls,
        incremental_prior.is_some(),
        !args.client_engagement,
    )
    .map_err(InspectError::Failed)?;

    // A spend limit needs every model priced; refuse before the estimate, before any model call.
    if !matches!(backend_resolution, BackendResolution::Blocked { .. }) {
        let ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
        let models = camerata_server::cost_cap::models_the_run_will_use(
            model,
            calibration_model,
            false,
            &ids,
            &controls,
        );
        if let Some(why) = controls.refuse_if_cap_unenforceable(&models) {
            return Err(InspectError::Failed(why));
        }
        // The cli backend launches the local Claude Code, which refuses a model it predates.
        // Check every model the run will call against its version now, not after a round of
        // failed calls. A scripted model (tests) launches no program, so nothing to check.
        if let Some(why) = cli_version_refusal(
            matches!(backend_resolution, BackendResolution::Cli),
            seams.llm.is_some() || rerun,
            &models,
            camerata_server::claude_version::check_run_models,
        ) {
            return Err(InspectError::Failed(why));
        }
    }

    // ── Tools: every scan tool and runtime this run needs, provisioned BEFORE the first model
    // call (#587). The list is printed first (what is ready, what will be installed, what cannot
    // be), then each missing one is installed. A tool set that cannot be provisioned refuses the
    // run here, with nothing spent.
    let product_tools;
    let tools: &camerata_server::pinned_tools::ToolEnv = match seams.tools {
        Some(t) => t,
        None => {
            product_tools =
                camerata_server::pinned_tools::ToolEnv::product().map_err(InspectError::Failed)?;
            &product_tools
        }
    };
    provision_run_tools(
        tools,
        &sources,
        &preview_rules,
        corpus.as_ref(),
        &controls.scope,
        args.client_engagement,
        seams.preflight_sink,
    )
    .await?;

    // Every refusal of the resume has passed: the limit it runs under is now the run's limit
    // (#746). A refused resume saves nothing.
    if let Some((store, _)) = &resumed {
        store
            .save_spend_limit(controls.max_cost_usd)
            .map_err(|e| InspectError::Failed(e.to_string()))?;
    }

    // ── Pre-flight: the estimate, printed BEFORE the first model call ──────────────────────
    // Skipped when no model call will be made (the compliance gate blocked the AI review).
    let mut preflight_text: Option<String> = None;
    if let Some((store, estimate_text)) = &resumed {
        // A resume prices only what remains, and says beside the limit what the stored replies
        // already count against it, before any call.
        let mut text = estimate_text.clone();
        if let Some(notice) = &group_review_notice {
            text.push_str(notice);
            text.push('\n');
        }
        if let Some(cap) = controls.max_cost_usd {
            text.push_str(&camerata_server::cost_cap::resume_limit_line(
                cap,
                if rerun {
                    store.stored_usd()
                } else {
                    controls.stored_spend_usd
                },
            ));
            text.push('\n');
        }
        (seams.preflight_sink)(&text);
        preflight_text = Some(text);
    } else if !matches!(backend_resolution, BackendResolution::Blocked { .. }) {
        let facts = camerata_server::preflight::gather_scan_facts(
            &sources,
            &selected,
            corpus.as_ref(),
            &controls.scope,
        )
        .await;
        // A repo that cannot be read is a repo the inspection would silently leave out. Refuse
        // before any model call, naming it, rather than price (and later run) a smaller job.
        if let Some(bad) = facts.iter().find(|f| f.read_error.is_some()) {
            return Err(InspectError::Failed(format!(
                "could not read {}: {}",
                bad.repo,
                bad.read_error.as_deref().unwrap_or("unknown error")
            )));
        }
        // The exact size of one pass: API backend only, and never for a scripted model.
        let exact = if seams.llm.is_none() && matches!(backend_resolution, BackendResolution::Api) {
            let llm = camerata_server::onboard::build_llm(
                creds,
                camerata_server::llm::Backend::Api,
                None,
            );
            camerata_server::preflight::exact_sample_tokens(
                &llm,
                &facts,
                mode,
                model,
                controls.efficiency,
            )
            .await
        } else {
            None
        };
        let audit_model = camerata_server::ai_audit::resolve_audit_model(model);
        // The models the run calls beyond the scan, resolved the way the stages resolve them: the
        // fix stage, and the clone judge when a clone rule is selected. Both are in the figure.
        let ids: Vec<&str> = selected.iter().map(|r| r.id.as_str()).collect();
        let judge_selected = camerata_server::cost_cap::models_the_run_will_use(
            model,
            calibration_model,
            false,
            &ids,
            &controls,
        )
        .iter()
        .any(|(roles, _)| roles.contains("the clone judge"));
        let preflight_inputs = preflight::PreflightInputs {
            backend: args.backend,
            batch,
            fix_model: Some(camerata_server::ai_audit::resolve_audit_model(
                controls.fix_model_for(model, calibration_model),
            )),
            clone_judge_model: judge_selected.then(|| controls.clone_judge_model_for()),
            calibration_model: camerata_server::ai_audit::resolve_calibration_model(
                calibration_model,
                &audit_model,
            ),
            group_review_model: controls.group_review_model_for(),
            rule_fit_model: controls.rule_fit_model_for(),
            duplicate_check_model: controls.dup_check_model_for(),
            model: audit_model,
            repos: &facts,
            incremental: incremental_prior.is_some(),
            cap_usd: controls.max_cost_usd,
            exact,
            terse_output: controls.efficiency.terse_output,
            consensus: controls.consensus,
            // `camerata inspect` has no project: every stage at its default effort, as it runs.
            efforts: camerata_api_types::limits::StageEfforts::default(),
            compares: controls.compares(),
        };
        // The agent finder is priced by its own formula, never by the engine's scan passes, for
        // the model its finder runs.
        let finder_model = camerata_server::ai_audit::agent_finder::finder_model_for(&controls);
        let pf = if controls.finder == camerata_server::ai_audit::agent_finder::FinderChoice::Agent
        {
            preflight::build_agent_finder(
                &preflight_inputs,
                controls.finder_force_pieces,
                &finder_model,
            )
        } else {
            preflight::build(&preflight_inputs)
        };
        (seams.preflight_sink)(&pf.text);
        controls.estimate_hint_usd = pf.estimate_usd;
        // The cost checkpoint's pre-flight plan, from the one producer `--plan-only` and the app's
        // scan job also call (#635). A repo that could not be read was refused above.
        if let Some(plan) =
            camerata_server::preflight::checkpoint_plan_for_run(&controls, &preflight_inputs)
                .map_err(InspectError::Failed)?
        {
            controls.checkpoint.plan = Some(plan);
        }
        preflight_text = Some(pf.text);
    }

    // ── Phase 3: the two-tier scan (deterministic floor + AI review), calibration, and
    // per-rule alternative recommendation (when the corpus resolves a rule's alternatives —
    // the "investigation" of which option actually applies) — ALL inside `audit_repos`, the
    // function the app's scan job (`start_audit_job`) calls. `chosen_options` stays empty: no
    // project-level override exists headlessly, so the model recommends fully automatically —
    // the curation-default state. ──
    // The run is saved from here on: every model reply is stored as it returns, so an
    // interruption or a failed part costs only that part (see `camerata_server::run_store`).
    let store: Option<Arc<camerata_server::run_store::RunStore>> = match resumed {
        Some((store, _)) => Some(store),
        None => {
            match camerata_server::run_store::RunStore::create(camerata_server::run_store::NewRun {
                project_key: project_key.clone(),
                repos: sources.clone(),
                models: models_record.clone(),
                ai_scan_key: ai_scan_key.clone(),
                args: serde_json::to_value(&args).unwrap_or(serde_json::Value::Null),
                estimate_usd: controls.estimate_hint_usd,
                include_alternatives: corpus.is_some(),
                origin: camerata_server::run_store::RunOrigin::Cli,
                restarted_from: None,
                project_id: None,
                pin: engine_pin.clone(),
                rules: corpus.as_ref(),
            })
            .and_then(|store| {
                store.start_more_ends(controls.more_ends)?;
                store
                    .start_text_per_place(controls.writes_text_per_place())
                    .map(|()| store)
            }) {
                Ok(store) => {
                    if let Some(prior) = &incremental_prior {
                        store.save_prior_manifest(prior);
                    }
                    let pruned = camerata_server::run_store::prune_runs(
                        &project_key,
                        camerata_server::run_store::DEFAULT_KEEP_RUNS,
                        camerata_server::client_source::storage::StorageRoots::from_environment()
                            .claude_projects_dir
                            .as_deref(),
                    );
                    for (run_id, why) in &pruned.failed {
                        eprintln!(
                            "The cleanup of older saved runs could not remove run {run_id} \
                             ({why}). It is kept, and the next cleanup or delete finishes it."
                        );
                    }
                    Some(store)
                }
                // A client engagement is paid for: without its run folder an interruption or a
                // failed part could not be resumed and its sealed report would have no home, so it
                // does not start. Only an internal run goes on without one.
                Err(e) if args.client_engagement => {
                    return Err(InspectError::Failed(format!(
                        "this client inspection did not start: its run folder could not be \
                         created ({e}). A client inspection is saved as it goes, so that an \
                         interruption or a failed part can be resumed and its report is kept. \
                         Nothing was sent to a model. Make the state folder writable, then \
                         start again."
                    )));
                }
                Err(e) => {
                    // On the Claude Code backend a run with no folder has no place for the list
                    // of its sessions (#889): it does not start.
                    if let Some(why) = camerata_server::session_lists::refusal_without_run_folder(
                        matches!(backend_resolution, BackendResolution::Cli),
                        seams.llm.is_some(),
                        false,
                        "make the state folder writable, then start again",
                    ) {
                        return Err(InspectError::Failed(format!("{why} ({e})")));
                    }
                    eprintln!(
                        "camerata inspect: this run cannot be saved ({e}); on the API backend it \
                         will run, but it cannot be resumed if it is interrupted or a part fails"
                    );
                    None
                }
            }
        }
    };
    // The cost checkpoint records into the run's folder and prints each line as the run goes.
    // A resume has no pre-flight estimate: it starts from what the earlier attempt recorded (the
    // app's scan job arms it through the same function).
    if let Some(s) = &store {
        s.arm_checkpoint(&mut controls);
    }
    controls.checkpoint.sink = camerata_server::cost_checkpoint::CheckpointSink::new(|cp| {
        println!("{}", cp.operator_text());
    });
    // Delimiter tokens drawn from the run's own seed, so a resumed run asks the model the same
    // questions as the run it resumes and a stored reply still matches its prompt.
    let token_seed = store.as_ref().map(|s| s.nonce_seed());

    // The model this run asks: the scripted one a test hands in, else the real client for the
    // resolved transport (EXACTLY the resolution's Cli/Api choice, as `audit_repos_controlled`
    // builds it; every `claude -p` it spawns is remembered so source deletion can find the
    // session files). Held for the whole run: the audit uses it, and so does the group reviewer
    // once every row-adding pass is done.
    // Each session goes on the run's list in its folder before its call is made (#889), so a run
    // that fails, is killed or is never imported still leaves the ids "Delete source" reads. A run
    // that could not be saved has no list: its Claude Code calls are refused.
    let sessions = camerata_server::session_lists::sink_for_run(store.as_deref());
    let ai_review_blocked = matches!(&backend_resolution, BackendResolution::Blocked { .. });
    let llm_backend = match &backend_resolution {
        BackendResolution::Api => camerata_server::llm::Backend::Api,
        BackendResolution::Cli | BackendResolution::Blocked { .. } => {
            camerata_server::llm::Backend::Cli
        }
    };
    // A rerun has no model client at all: the seam is the store-only provider, whatever a test
    // handed in, so no call can reach a real or scripted model.
    let store_only_seam = rerun_misses.clone().map(|misses| {
        camerata_server::run_store::store_only::seam(
            misses,
            matches!(backend_resolution, BackendResolution::Api),
        )
    });
    let real = match (seams.llm, &store_only_seam) {
        (Some(_), _) | (_, Some(_)) => None,
        (None, None) => Some(
            camerata_server::onboard::build_llm(creds, llm_backend, Some(ledger.clone()))
                .with_session_sink(sessions.clone()),
        ),
    };
    let base: &dyn camerata_server::llm::LlmPort =
        match (&store_only_seam, seams.llm, real.as_ref()) {
            (Some(seam), _, _) => seam,
            (None, Some(llm), _) => llm,
            (None, None, Some(real)) => real,
            (None, None, None) => {
                return Err(InspectError::Failed(
                    "no model client could be built for this run".to_string(),
                ))
            }
        };
    // The run's seam: journaled into the run folder, and with the long network wait around every
    // send, so a short blip costs minutes and not the run (#582). The app builds its seam with the
    // same function. A rerun's store-only seam has no network behind it, so it never waits.
    let run_seam: Option<Box<dyn camerata_server::llm::LlmPort + '_>> = if store_only_seam.is_some()
    {
        camerata_server::network_wait::rerun_model_seam(base, store.clone())
    } else {
        Some(camerata_server::network_wait::run_model_seam(
            base,
            store.clone(),
            control.clone(),
        ))
    };
    let model_seam: &dyn camerata_server::llm::LlmPort = run_seam.as_deref().unwrap_or(base);
    // The agent finder's setup: one value, built once here and carried into the audit. The run
    // builds the agent from it on its own shared meter. A test that already stands an agent in
    // (`with_agent_override`) keeps its own. A missing key stops the run before the first call.
    // A rerun builds no agent (and needs no key): the finder answers from its stored pieces.
    let finder_setup = if rerun {
        None
    } else {
        camerata_server::ai_audit::agent_finder::run::finder_setup_for_run(
            &controls,
            ai_review_blocked,
            llm_backend,
            creds,
            store.as_ref().map(|s| s.dir()),
            args.client_engagement,
        )
        .map_err(InspectError::Failed)?
    };
    let no_chosen_options: HashMap<String, String> = HashMap::new();
    let (mut report, manifest) = {
        // Every layer is boxed from the inside out: a future built by value inside another is
        // copied through each wrapper's poll frame, and a debug build keeps a slot for every copy,
        // so the audit boxed only on the outside overflowed a 2 MiB thread stack.
        let audit = Box::pin(camerata_server::checkpoint::with_rerun_scope(
            rerun,
            camerata_server::checkpoint::with_run_checkpoints(
                store.as_ref().map(|s| s.checkpoint_dir()),
                camerata_server::prompt_frame::with_seed(
                    token_seed,
                    Box::pin(camerata_server::onboard::audit_repos_with_llm_controlled(
                        model_seam,
                        &sources,
                        &selected,
                        Vec::new(),
                        model,
                        calibration_model,
                        mode,
                        false, // thorough: not exposed on Step 0's flag surface; matches AuditReq's default
                        None,  // feedback: no live transcript sink headlessly
                        None,  // job: no job store headlessly (this call blocks until done)
                        incremental_prior.as_ref(),
                        false, // deep: the opt-in compliance tier; not exposed on Step 0's flag surface
                        true,  // soc2_enabled: irrelevant with `deep` off
                        true,  // run_ai_review
                        true,  // run_deterministic
                        backend_resolution,
                        corpus.as_ref(),
                        &no_chosen_options,
                        controls.clone(),
                    )),
                ),
            ),
        ));
        let (mut report, manifest) =
            camerata_server::ai_audit::agent_finder::run::with_optional_store_only(
                rerun_misses.clone(),
                camerata_server::ai_audit::agent_finder::run::with_optional_finder_setup(
                    finder_setup,
                    audit,
                ),
            )
            .await;
        if seams.llm.is_none() {
            report.provenance.model_sessions = sessions.snapshot();
        }
        (report, manifest)
    };
    report.excluded_mechanical_rules = excluded_mechanical;

    // ── Phase 4: the SAME scan-time preview-linter + dep-audit passes the app's scan job runs
    // A tool that could not be provisioned mid-run stops the run (#587, the run-integrity rule
    // of #582): no report is written, and the stop is never a coverage note.
    // Each deterministic stage below is boxed, as in the app's scan job (#738): awaited by value,
    // a stage's state would sit in this function's future and in every poll frame that holds it,
    // and the two paths would spend their stack differently (`stage_boxing_parity` pins it).
    Box::pin(camerata_server::merge_scan_preview(
        &mut report,
        &sources,
        &preview_rules,
        corpus.as_ref(),
        None,
        args.client_tooling(),
        &controls.scope,
        tools,
    ))
    .await
    .map_err(|stop| InspectError::Failed(format!("{stop}. No report was written.")))?;
    // Pass-1 W1 seal fix: one ledger stage entry for this loop's net additions — mirrors
    // the app's scan job (`start_audit_job` in `camerata_server::lib`) exactly (see
    // `camerata_server::scan_ledger::record_addition_stage`'s doc comment).
    // Runtime and framework end of life and known runtime vulnerabilities, before the dependency
    // pass so that the KEV / EPSS enrichment below covers these rows too.
    let runtime_rows_in = report.findings.len();
    Box::pin(camerata_server::runtime_audit::run_runtime_audit(
        &mut report,
        &sources,
        &controls.scope,
    ))
    .await;
    let dep_audit_rows_in = report.findings.len();
    let mut osv_runs: Vec<camerata_server::vuln_intel::OsvRun> = Vec::new();
    for (spec, dir) in camerata_server::dep_audit::sources_to_audit(&mut report, &sources) {
        let (dep_findings, dep_note, dep_files) =
            Box::pin(camerata_server::dep_audit::run_dep_audit_listed(
                spec,
                dir,
                &controls.scope.for_repo(spec),
                tools,
            ))
            .await
            .map_err(|stop| InspectError::Failed(format!("{stop}. No report was written.")))?;
        osv_runs.push(camerata_server::vuln_intel::OsvRun::from_note(
            spec,
            dep_note.as_ref(),
        ));
        camerata_server::dep_audit::record_audited_files(&mut report, dep_files, osv_runs.last());
        if !dep_findings.is_empty() {
            report.findings.extend(dep_findings);
        }
        if let Some(note) = dep_note {
            report.coverage_notes.push(note);
        }
    }
    // KEV / EPSS enrichment and the "vulnerability data as of" stamp: the SAME single
    // implementation the app's scan job calls, once per run over the rows the loop above added.
    // ORDER: before `apply_scan_severity_bounds` below, never after (see `vuln_intel::apply`).
    Box::pin(camerata_server::vuln_intel::enrich_dependency_findings(
        &mut report,
        runtime_rows_in,
        &osv_runs,
    ))
    .await;
    camerata_server::scan_ledger::record_addition_stage(
        &mut report.ledger,
        "dependency-audit-merge",
        dep_audit_rows_in,
        report.findings.len(),
        "dep_audit_findings",
    );

    // ── Pass-1 W1 seal fix: evidence-of-violation gate — LAST row-adding pass ──────────
    // Mirrors the call site in `start_audit_job` (`camerata_server::lib`)
    // exactly — see `camerata_server::report_export::apply_evidence_gate`'s doc comment. Must
    // run before the ledger summary below (so a fired gate's stage shows up in it) and before
    // `report` is sealed.
    camerata_server::report_export::apply_evidence_gate(&mut report);
    // Corpus severity bounds over the FINAL row set (preview, dep-audit and evidence-gate rows
    // are appended after `audit_repos`' own bounding), as the app's scan job does.
    camerata_server::severity_bounds::apply_scan_severity_bounds(
        &mut report.findings,
        corpus.as_ref(),
    );

    // What comparing the app with its server left open (#1776), as the app's job does.
    for line in camerata_server::app_server::stage::note_in_scan(&mut report) {
        eprintln!("{line}");
    }
    if let Some(store) = &store {
        store.note_app_and_server_compared(&report);
    }
    // The same for the app and its database.
    for line in camerata_server::app_database::note_in_scan(&mut report) {
        eprintln!("{line}");
    }
    // And for the other comparisons of two ends (#1808), which only the operator sees.
    for line in controls.operator_lines.take() {
        eprintln!("{line}");
    }

    // ── Stage 2, the group reviewer: the architect's first reader of each rule ───────
    // Runs on the final row set (the preview, dependency and evidence-gate rows included) and on
    // a meter that continues the scan's, so `--max-cost-usd` counts the whole run. Never runs
    // where the compliance gate blocked the AI review. Its failed parts join the report's.
    if !ai_review_blocked {
        let rules: Vec<(String, String)> = selected
            .iter()
            .map(|r| (r.id.clone(), r.directive.clone()))
            .collect();
        camerata_server::checkpoint::with_rerun_scope(
            rerun,
            camerata_server::checkpoint::with_run_checkpoints(
                store.as_ref().map(|s| s.checkpoint_dir()),
                // Boxed from the inside out, as the audit is: each stage future is copied through
                // every wrapper's poll frame otherwise.
                camerata_server::prompt_frame::with_seed(
                    token_seed,
                    Box::pin(async {
                        // Rule fit (#616), before the group reviewer so a fitted finding is read
                        // with its library rule's group. A failed judge call is a failed part, and
                        // an id left not judged holds the run until a recheck has had it judged.
                        Box::pin(
                            camerata_server::rule_fit::judge::fit_invented_rules_in_scan(
                                &mut report,
                                model_seam,
                                &controls,
                                corpus.as_ref(),
                                &selected,
                                llm_backend == camerata_server::llm::Backend::Cli,
                                batch,
                                None,
                                None,
                            ),
                        )
                        .await;
                        Box::pin(camerata_server::ai_audit::group_review::review_scan_report(
                            &mut report,
                            model_seam,
                            &controls,
                            &rules,
                            llm_backend == camerata_server::llm::Backend::Cli,
                            batch,
                            None,
                            None,
                            corpus.as_ref(),
                        ))
                        .await;
                        // The possible-duplicate check reads the Fix ids the group reviewer just
                        // made; a failure of it is a note, never a failed part.
                        Box::pin(
                            camerata_server::possible_duplicate::check::check_possible_duplicates(
                                &mut report,
                                model_seam,
                                &controls,
                                llm_backend == camerata_server::llm::Backend::Cli,
                                batch,
                                None,
                                None,
                            ),
                        )
                        .await;
                    }),
                ),
            ),
        )
        .await;
    }
    // Every Claude Code session the run created, stage 2's included (#890): the snapshot after
    // stage 1 misses the rule fit judge, the group reviewer and the duplicate check, whose prompts
    // carry the client's paths, findings and code excerpts. Taken again after the last model call
    // and before the report is sealed and saved, as the app's paths do (#831).
    if seams.llm.is_none() {
        report.provenance.model_sessions = sessions.snapshot();
    }
    // The group reviewer and the duplicate check were the last model stages. A rerun that needed
    // a reply the run does not hold is refused here as a whole, naming every missing reply of
    // every model stage (the stages above ran on, answered by the store alone, so the list is
    // complete), before anything is sealed, saved or exported.
    refuse_rerun_with_misses(&store)?;
    // The tool causes are decided after the group reviewer, which re-sorts the rows of a rule.
    camerata_server::settle_tool_causes(&mut report, corpus.as_ref());

    // The incremental baseline becomes reusable only when the scan is complete: a run with a
    // failed or unrun part leaves the previous baseline in place, and its own stored replies are
    // what a resume uses.
    // The agent finder's problems are not an incremental baseline for the other finder; they are
    // recorded for `--compare-with` instead (below, beside the ledger).
    if report.incomplete_reasons().is_empty()
        && controls.finder != camerata_server::ai_audit::agent_finder::FinderChoice::Agent
    {
        save_manifest(&manifest_path, &manifest);
    }
    // The scan's own tools (a build) can leave files in the checkout. Record the tree as it stands
    // now, so a run killed from here on (during the export, say) still resumes against it.
    if let Some(store) = &store {
        store.record_tree_end();
    }

    // The ledger summary is rendered from `report.ledger`/`report.failed_passes` AS THEY STAND
    // right here — after `audit_repos` (Phase 3), `merge_scan_preview` (Phase 4, which runs
    // `reconcile_external_tool_ledger` and is the LAST thing that corrects the ledger's
    // `ExternalTool` entries from speculative to real; see that function's own doc comment), the
    // dependency audit, and the evidence gate — i.e. after every row-adding pass this pipeline
    // runs. Computed before export so a PDF/typst failure below still leaves `report` fully
    // reconciled, even though the summary itself is only surfaced via the returned
    // `InspectOutcome`, never written into the export.
    let ledger_summary = render_ledger_summary(&report.ledger, &report.failed_passes, args.verbose);

    // W6 / I2: persist the ledger at the SAME point the summary is computed — fully
    // reconciled, before sealing — so `camerata integrity-gate` evaluates exactly the facts
    // this run's summary describes, never a different snapshot. See `ledger_path`.
    // The engagement this run was made under, with the models that actually ran.
    let model_record = camerata_server::ModelRecord::anthropic(args.backend)
        .with_client_engagement(args.client_engagement)
        .with_models_from(&report.provenance);
    report
        .ledger
        .record_engagement(camerata_server::client_lock::EngagementRecord::new(
            &model_record,
            args.client_tooling(),
        ));
    // A rerun names both builds in the ledger: the model work and the deterministic checks.
    // Only a rerun that got here (every reply served from the store) is recorded.
    if let Some(rerun) = store.as_ref().and_then(|s| s.commit_rerun()) {
        report.ledger.record_rerun(rerun);
    }
    save_ledger(&ledger_file, &report.ledger);
    // The operator's failure report, next to the ledger (never in the export): every failed part
    // with every attempt's status, provider error, request id and waits.
    let failure_report = camerata_server::failure_report::build(&report);
    let failure_report_path =
        match camerata_server::failure_report::write(&ledger_file, &failure_report) {
            Ok(paths) => paths.map(|(json, _md)| json),
            Err(e) => {
                eprintln!("camerata inspect: could not write the failure report: {e}");
                None
            }
        };
    let failure_lines = failure_report.stderr_lines();
    let ledger_summary = match &failure_report_path {
        Some(path) => format!("{ledger_summary}\nfailure report: {}", path.display()),
        None => ledger_summary,
    };

    let run_id = store.as_ref().map(|s| s.run_id());
    let ledger_summary = match &run_id {
        Some(id) => format!(
            "{ledger_summary}\nrun: {id} (camerata inspect --resume {id} runs only what remains)"
        ),
        None => ledger_summary,
    };

    // Pass-1 W1 seal fix: THE sealing point — every row-adding pass above has already run, and
    // every exporter the rest of this function calls now takes `&SealedReport`, never
    // `&ScanReport` (see `ScanReport::seal`'s doc comment for the compile-time guarantee this
    // establishes).
    report.run_id.clone_from(&run_id);
    // The build this inspection was scanned with (issue #341): the saved run's pin, which a resume
    // keeps, else the pin this run computed. An export by any later build states it as it was.
    report.provenance.scanned_with = Some(store.as_ref().and_then(|s| s.record().pin).map_or_else(
        || camerata_server::run_store::engine_pin::ScanBuild::from_pin(&engine_pin),
        |pin| camerata_server::run_store::engine_pin::ScanBuild::from_pin(&pin),
    ));
    // The inspection date (#780): the saved run's start, which a resume keeps, so a run resumed
    // after midnight still prints the day it started.
    camerata_server::run_store::stamp_inspection_date(
        &mut report,
        store.as_ref().map(|s| s.record()).as_ref(),
    );
    let report = report.seal();

    // The sealed report, saved in the run's own folder (never in the export) so the app can
    // review a command line run. Saved before anything can mark the run complete. A complete run
    // whose report could not be saved ends here, incomplete and resumable, and its resume saves
    // it. A run that did not complete ends as it would have, with its own exit code and account,
    // and says the report was not saved too; it is never marked complete either.
    let report_path = match &store {
        Some(store) => store.dir().join(camerata_server::run_store::REPORT_FILE),
        // Only an internal run has no run folder (a client engagement does not start without one).
        None => saved_report_beside(&ledger_file),
    };
    let not_saved = camerata_server::run_store::write_report(&report_path, &report)
        .err()
        .map(|e| report_not_saved(&report_path, &e, run_id.as_deref()));
    let ledger_summary = match &not_saved {
        None => format!(
            "{ledger_summary}\nsaved report (never exported): {}",
            report_path.display()
        ),
        Some(message) if report.incomplete_reasons().is_empty() => {
            // Without its saved report the run is not a held export: the reason is written with
            // the record, and the run stays resumable.
            finish_run(
                store.as_ref(),
                &report,
                false,
                ExportRefusal::Other("the sealed report could not be saved".to_string()),
            );
            return Err(InspectError::Failed(format!(
                "{message}\nNo export was written."
            )));
        }
        Some(message) => format!("{ledger_summary}\n{message}"),
    };

    // The operator's rewrite advisory, beside the failure report in the state directory and never
    // in any zip (owner ruling: fix or rewrite is the architect's call alone). Computed from the
    // sealed report, whose review tree holds the Fixes, and written before the export so a run the
    // gate refuses still leaves its note. A failed write is said and never stops the run.
    let advisory = camerata_server::rewrite_advisory::compute(&report, corpus.as_ref());
    let ledger_summary = match camerata_server::rewrite_advisory::write(&ledger_file, &advisory) {
        Ok((_json, md)) => format!(
            "{ledger_summary}\noperator note (never exported): {}",
            md.display()
        ),
        Err(e) => {
            eprintln!("camerata inspect: could not write the operator note: {e}");
            ledger_summary
        }
    };

    // The agent finder's problems, recorded beside the ledger for a later `--compare-with`, and
    // the comparison with the earlier run the operator named. Operator side only: neither is in
    // any file the client reads.
    let ledger_summary =
        if controls.finder == camerata_server::ai_audit::agent_finder::FinderChoice::Agent {
            let mut summary = ledger_summary;
            if let Err(e) =
                finder::write_finder_run(&finder::finder_run_path(&ledger_file), &report.findings)
            {
                eprintln!("camerata inspect: could not record the run for a later comparison: {e}");
            }
            if let Some(folder) = &args.finder.compare_with {
                match finder::compare_with_earlier_run(folder, &report.findings) {
                    Ok(note) => {
                        let path = finder::comparison_note_path(&ledger_file);
                        match std::fs::write(&path, &note) {
                            Ok(()) => summary.push_str(&format!(
                                "\ncomparison with {} (never exported): {}",
                                folder.display(),
                                path.display()
                            )),
                            Err(e) => eprintln!(
                                "camerata inspect: could not write the comparison note: {e}"
                            ),
                        }
                    }
                    Err(e) => eprintln!("camerata inspect: {e}"),
                }
            }
            summary
        } else {
            ledger_summary
        };

    // ── After the operator's stop, nothing is exported (#583) ───────────────────────────
    // The command line's stop keeps the run polled for up to `STOP_DRAIN` (7 s) so a batch submit
    // on its way is canceled. A run can finish inside that window: it must
    // write no export, internal or for a client, because the operator stopped it. The run is
    // saved as incomplete and `--resume` finishes it.
    if control.is_stopped() {
        let _ = finish_run(
            store.as_ref(),
            &report,
            false,
            ExportRefusal::Other(
                "the operator stopped the run, so nothing was exported".to_string(),
            ),
        );
        return Err(InspectError::Failed(
            "the operator stopped the run before its export; nothing was exported".to_string(),
        ));
    }

    // ── After an outage stop, nothing is exported (#582) ─────────────────────────────────
    // Issue #582: once the outage stop fires, no later stage runs, the export included, and no
    // ruling allows an `--internal` one. The run is saved as incomplete with
    // the stop reason, nothing is written, and the outcome says so: an outage-stopped outcome
    // never has an export (`InspectOutcome::export_zip_bytes` is 0). It exits 6 and `--resume`
    // finishes it. A client run is refused below as before (exit 6, nothing written).
    if report.ledger.is_outage_stopped() && !args.client_engagement {
        let run_notes = finish_run(
            store.as_ref(),
            &report,
            false,
            ExportRefusal::Other(
                "the run stopped because the model provider could not be reached, so nothing \
                 was exported"
                    .to_string(),
            ),
        );
        return Ok(InspectOutcome {
            export_path: args.export,
            export_zip_bytes: 0,
            backend: args.backend,
            batch,
            actual_usage: report.actual_usage.clone(),
            findings_count: report.findings.len(),
            ledger_summary,
            ledger_path: ledger_file,
            release_gate: "release gate: not run (nothing was exported)".to_string(),
            stage_telemetry: report.ledger.stage_telemetry().cloned(),
            preflight: preflight_text,
            efficiency: controls.efficiency,
            cost_cap: report.ledger.cost_cap().cloned(),
            outage: report.ledger.outage().cloned(),
            incomplete_reasons: report.incomplete_reasons(),
            failure_lines,
            run_id,
            run_notes,
        });
    }

    // ── Phase 5: export — the exact `export_product` HTTP handler's assembly ───────────
    // The rules the package carries are the run's own snapshot, read back from the run's folder
    // and verified against its pin exactly as any later export reads them (#560), never the
    // library loaded above. An internal run that could not create its run folder (it goes on, and
    // keeps its report beside the ledger, #561) keeps its snapshot beside the ledger too and reads
    // it back the same verified way; a client run never gets here without a run folder. A run
    // whose rule corpus did not load in full is refused first, naming the file (#628): its
    // snapshot is that short corpus, and a run with no corpus folder kept none at all.
    // Since #816 no run starts on a short library, so a report here never carries the record
    // (`unloaded_rule_files`); the check stays as defense for the one writer that still can
    // (`record_corpus_load_failures`). The refusal itself is proven where an export meets such a
    // saved report: `corpus_fail_closed_e2e` in the server crate.
    let rules = match camerata_server::run_store::rule_snapshot::refuse_unloaded_rules(&report)
        .and_then(|()| {
            store.as_ref().map_or_else(
                || {
                    if args.client_engagement {
                        Err(
                            camerata_server::run_store::rule_snapshot::SnapshotRefusal::new(
                                None,
                                camerata_server::run_store::rule_snapshot::RefusalKind::NoRun,
                            ),
                        )
                    } else {
                        snapshot_beside_ledger(
                            &ledger_file,
                            corpus.as_ref(),
                            &engine_pin.corpus_version,
                        )
                    }
                },
                |s| camerata_server::run_store::rule_snapshot::read_run_dir(s.dir()),
            )
        }) {
        Ok(snapshot) => snapshot.rules,
        Err(refusal) => {
            // The run is incomplete for this reason, recorded with it (never read as held).
            let _ = finish_run(
                store.as_ref(),
                &report,
                false,
                ExportRefusal::Other(refusal.to_string()),
            );
            return Err(InspectError::Failed(refusal.to_string()));
        }
    };
    // `release_product_export` is the release gate: it returns bytes only when every check
    // passed, and `std::fs::write` below runs only on `Ok`, so a blocked export is never on disk.
    let released = match release_product_export(
        &report,
        Some(&rules),
        &controls.review,
        Some(model_record),
        &args.client,
        !args.client_engagement,
        &camerata_server::export_recheck::RepoClones::from_sources(sources.iter().cloned()),
        &repo_folders::operator_roots(
            &args,
            &repo_folders::resolved_folders_of_run(&resolved_at_start, store.as_ref()),
        ),
    )
    .await
    {
        Ok(released) => released,
        Err(e) => {
            // Held for the owner's decisions only when every block is a missing reviewer decision;
            // any other refusal leaves an incomplete run whose reason names it, written in the
            // same record.
            let run_notes = finish_run(store.as_ref(), &report, false, export_refusal_of(&e));
            return Err(match e {
                // The refusal still tells the operator what the run did and did not do.
                InspectError::Incomplete(refusal) => {
                    InspectError::IncompleteRun(Box::new(IncompleteRun {
                        refusal,
                        ledger_summary: ledger_summary.clone(),
                        ledger_path: ledger_file.clone(),
                        failure_lines: failure_lines.clone(),
                        run_id: run_id.clone(),
                        run_notes,
                    }))
                }
                other => {
                    // The refusal keeps its own exit code; the report that was not saved is said
                    // beside it.
                    if let Some(message) = &not_saved {
                        eprintln!("camerata inspect: {message}");
                    }
                    other
                }
            });
        }
    };
    if let Some(warning) = released.report.warnings_text() {
        eprintln!("camerata inspect: {warning}");
    }
    let zip_bytes = released.bytes;
    let release_gate = format!(
        "release gate: passed ({} checks)",
        released.report.checks.len()
    );
    let written = std::fs::write(&args.export, &zip_bytes);
    let refusal = if written.is_ok() {
        ExportRefusal::None
    } else {
        ExportRefusal::Other("the export file could not be written".to_string())
    };
    let run_notes = finish_run(store.as_ref(), &report, written.is_ok(), refusal);
    written.map_err(|e| format!("could not write {}: {e}", args.export.display()))?;
    // `CAMERATA_EXPORT_TRIAGE_LOG` asks for the operator's triage log. It is written beside the
    // zip, never inside it: the client package carries no triage log, whatever is set.
    if camerata_server::report_export::triage_log_env_on(
        std::env::var(camerata_server::report_export::EXPORT_TRIAGE_LOG_ENV)
            .ok()
            .as_deref(),
    ) {
        match write_triage_log_beside_zip(&report, Some(&rules), &controls.review, &args.export) {
            Ok(path) => eprintln!(
                "camerata inspect: triage log (internal, not part of the client package): {}",
                path.display()
            ),
            Err(e) => eprintln!("camerata inspect: could not write the triage log: {e}"),
        }
    }

    Ok(InspectOutcome {
        export_path: args.export,
        export_zip_bytes: zip_bytes.len(),
        backend: args.backend,
        batch,
        actual_usage: report.actual_usage.clone(),
        findings_count: report.findings.len(),
        ledger_summary,
        ledger_path: ledger_file,
        release_gate,
        stage_telemetry: report.ledger.stage_telemetry().cloned(),
        preflight: preflight_text,
        efficiency: controls.efficiency,
        cost_cap: report.ledger.cost_cap().cloned(),
        outage: report.ledger.outage().cloned(),
        incomplete_reasons: report.incomplete_reasons(),
        failure_lines,
        run_id,
        run_notes,
    })
}

/// Refuse a rerun (#588) that needed a model reply its saved run does not hold, naming every
/// one. Nothing is exported and nothing was sent. A run that is not a rerun has no list.
fn refuse_rerun_with_misses(
    store: &Option<Arc<camerata_server::run_store::RunStore>>,
) -> Result<(), InspectError> {
    let refusal = store
        .as_ref()
        .and_then(|s| s.rerun_misses())
        .and_then(camerata_server::run_store::store_only::StoreOnlyMisses::refusal);
    match refusal {
        Some(text) => {
            // The tools of the stages above may have left files in the checkout: record where
            // the tree ended, as any run does, so the next attempt is not refused on them.
            if let Some(s) = store {
                s.record_tree_end();
            }
            Err(InspectError::Failed(text))
        }
        None => Ok(()),
    }
}

/// Open the saved run `run_id` to resume it (the one implementation lives in
/// [`camerata_server::run_store::open_for_resume`]; the cockpit's button uses it too), and the
/// text of its estimate under `max_cost_usd`: the limit this run's spend guard holds it to, so an
/// estimate that is not known says the run stops there (#576).
fn open_for_resume(
    run_id: &str,
    sources: &[(String, PathBuf)],
    ai_scan_key: &camerata_server::scan_cache::AiScanKey,
    models: &camerata_server::run_store::ModelsRecord,
    pin: &camerata_server::run_store::engine_pin::EnginePin,
    max_cost_usd: Option<f64>,
) -> Result<(Arc<camerata_server::run_store::RunStore>, String), InspectError> {
    camerata_server::run_store::open_for_resume(run_id, sources, ai_scan_key, models, pin)
        .map(|(store, estimate)| (store, estimate.under_limit(max_cost_usd).render()))
        .map_err(|e| match e {
            camerata_server::run_store::RunStoreError::AlreadyComplete(m) => {
                InspectError::AlreadyComplete(m)
            }
            other => InspectError::Failed(other.to_string()),
        })
}

/// The rule snapshot of an internal run with no run folder: written beside the ledger
/// (`<state>/rules/sha256-<hex>.json`, content addressed like a run's own) from the rules the
/// run loaded, then read back and verified against the run's pinned digest exactly as an export
/// of a saved run reads its snapshot.
fn snapshot_beside_ledger(
    ledger_file: &Path,
    loaded: Option<&camerata_rules::RuleSet>,
    pinned: &str,
) -> Result<
    camerata_server::run_store::rule_snapshot::RunSnapshot,
    camerata_server::run_store::rule_snapshot::SnapshotRefusal,
> {
    use camerata_server::run_store::rule_snapshot::{self as snap, RefusalKind, SnapshotRefusal};
    let refuse = |kind| SnapshotRefusal::new(None, kind);
    let Some(loaded) = loaded.filter(|_| !pinned.trim().is_empty()) else {
        return Err(refuse(RefusalKind::NoRules));
    };
    let dir = ledger_file.parent().unwrap_or_else(|| Path::new("."));
    let written =
        snap::write_in(dir, loaded).map_err(|e| refuse(RefusalKind::Unreadable(e.to_string())))?;
    if written != pinned {
        return Err(refuse(RefusalKind::Unreadable(format!(
            "the rules this run loaded ({written}) are not the rules its build recorded ({pinned})"
        ))));
    }
    let path = snap::path_in(dir, pinned).ok_or_else(|| {
        refuse(RefusalKind::Unreadable(format!(
            "the run recorded the rule digest `{pinned}`, which is not a sha256 digest"
        )))
    })?;
    let bytes = std::fs::read(&path).map_err(|e| refuse(RefusalKind::Unreadable(e.to_string())))?;
    let rules = snap::decode(&bytes, pinned).map_err(refuse)?;
    Ok(snap::RunSnapshot {
        rules,
        digest: pinned.to_string(),
        bytes,
    })
}

/// Where the sealed report goes for a run with no run folder (its store could not be created):
/// beside the ledger, as `<stem>.report.json`.
fn saved_report_beside(ledger_file: &Path) -> PathBuf {
    let name = ledger_file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = name.strip_suffix(".ledger.json").unwrap_or(&name);
    ledger_file
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!("{stem}.report.json"))
}

/// The plain message of a run whose sealed report could not be saved.
fn report_not_saved(path: &Path, error: &std::io::Error, run_id: Option<&str>) -> String {
    let next = match run_id {
        Some(id) => format!(
            "Run {id} is kept and is not complete: `camerata inspect --resume {id}` saves the \
             report and finishes the run, once that folder can be written to."
        ),
        None => "This run has no saved run to resume: run it again once that folder can be \
                 written to."
            .to_string(),
    };
    format!(
        "the report was not saved: could not write {} ({error}). {next}",
        path.display()
    )
}

/// Why the export of a run was refused, for the run's record. The release gate refusing for
/// missing reviewer decisions alone is the one refusal the owner clears by deciding the named rows
/// in the app (the run is then held). Any other refusal (another gate check such as a secret in a
/// path, or any other error) is recorded as an incomplete run with a reason that names the
/// refusing checks, never their text. A run whose report already says it is incomplete needs no
/// extra reason.
pub(crate) fn export_refusal_of(e: &InspectError) -> ExportRefusal {
    match e {
        InspectError::ReleaseBlocked(f) if f.report.only_missing_decisions() => {
            ExportRefusal::HeldForDecisions
        }
        InspectError::ReleaseBlocked(f) => {
            let names: Vec<&str> = f
                .report
                .blocking_checks()
                .into_iter()
                .map(|c| c.label())
                .collect();
            ExportRefusal::Other(format!(
                "the release gate refused the export ({})",
                names.join(", ")
            ))
        }
        InspectError::Incomplete(_) | InspectError::IncompleteRun(_) => ExportRefusal::None,
        _ => ExportRefusal::Other("the export could not be produced".to_string()),
    }
}

/// What the run was before the attempt whose record could not be written opened it, which is what
/// its on-disk record still says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunWas {
    /// Held for the owner's decisions.
    Held,
    /// Only its export part failed and the record does not say why.
    ExportRefused,
    /// Complete (#646): a recheck of a complete run opened it.
    Complete,
    /// Anything else: a new run, or an ordinary resumed one.
    Other,
}

impl RunWas {
    fn of(record: &camerata_server::run_store::RunRecord) -> Self {
        match record.reopened_from {
            Some(camerata_server::run_store::ReopenedFrom::Held) => Self::Held,
            Some(camerata_server::run_store::ReopenedFrom::ExportRefused) => Self::ExportRefused,
            Some(camerata_server::run_store::ReopenedFrom::Complete) => Self::Complete,
            None => Self::Other,
        }
    }
}

/// What to tell the operator when the run's record could not be written at the end of an attempt.
/// Every clause is true for the case it is printed in. The attempt had already opened the run: the
/// record on disk was written then, marked running with the attempt number raised, and the sealed
/// report in the run folder may be newer than it. What the run reads as now depends on what it was
/// before ([`RunWas`]).
pub(crate) fn record_not_saved_message(
    run_id: &str,
    error: &dyn std::fmt::Display,
    was: RunWas,
) -> String {
    let now = match was {
        RunWas::Held => format!(
            "The run still reads as held for your decisions: a resume is refused and \
             `camerata inspect --recheck-saved {run_id}` is accepted. Run it again once the run \
             folder can be written to."
        ),
        RunWas::ExportRefused => format!(
            "The run still reads as one whose export was refused: run \
             `camerata inspect --recheck-saved {run_id}` again once the run folder can be \
             written to."
        ),
        RunWas::Complete => format!(
            "The run still reads as complete: a resume is refused and \
             `camerata inspect --recheck-saved {run_id}` is accepted. Run it again once the run \
             folder can be written to."
        ),
        RunWas::Other => format!(
            "The run is marked running and reads as interrupted, and any reasons it recorded \
             before were cleared when this attempt opened it: run \
             `camerata inspect --resume {run_id}` once the run folder can be written to."
        ),
    };
    format!(
        "the run's record could not be saved ({error}). This attempt had already marked the run \
         running and raised its attempt number, and the report in the run folder may already be \
         newer than the record. {now}"
    )
}

/// The end of an attempt: tell the store which parts failed and whether the run is complete. The
/// record is written once; a write that fails is said (see [`record_not_saved_message`]).
fn finish_run(
    store: Option<&Arc<camerata_server::run_store::RunStore>>,
    report: &camerata_server::onboard::ScanReport,
    export_written: bool,
    refusal: ExportRefusal,
) -> Vec<String> {
    let Some(store) = store else {
        return Vec::new();
    };
    if let Err(e) = camerata_server::run_store::finish_run(store, report, export_written, refusal) {
        eprintln!(
            "camerata inspect: {}",
            record_not_saved_message(&store.run_id(), &e, RunWas::of(&store.record()))
        );
    }
    store.record().notes
}

/// Production entry point for `camerata inspect --resume`: the key and the credential store are
/// the real ones, as for [`run_inspect`].
pub async fn run_resume(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
) -> Result<InspectOutcome, InspectError> {
    let store = &camerata_server::credentials::KeyringCredentialStore;
    // Looked up only once the resume's folders pass the root check (#995).
    let has_api_key = || api_key_present(store);
    // Ctrl+C and SIGTERM stop the resume as they stop a run (#583).
    operator_stop::run_stoppable(operator_stop::spawn_stop_listener(), |control| {
        resume_inspect_controlled(
            run,
            repos,
            export,
            max_cost_usd,
            &has_api_key,
            store,
            Seams {
                resume: None,
                llm: None,
                preflight_sink: &|text| print!("{text}"),
                tools: None,
            },
            control,
        )
    })
    .await
}

/// Resume the saved run `run` (an id, or `latest`): run only the parts that are not done and
/// export once everything is. `args_override` carries what a resume may change: where the export
/// goes and the spend limit for the work that remains.
pub async fn resume_inspect(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
    has_api_key: bool,
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
) -> Result<InspectOutcome, InspectError> {
    resume_inspect_controlled(
        run,
        repos,
        export,
        max_cost_usd,
        &|| has_api_key,
        creds,
        seams,
        Arc::new(camerata_server::operator_stop::RunControl::new()),
    )
    .await
}

/// [`resume_inspect`] on the run control `control` (see [`run_inspect_pipeline_controlled`]).
/// `has_api_key` is asked only after the folders typed and the run's saved folders pass the root
/// check (#995), so a resume of a subfolder never looks the key up.
#[allow(clippy::too_many_arguments)]
pub async fn resume_inspect_controlled(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    max_cost_usd: Option<f64>,
    has_api_key: &(dyn Fn() -> bool + Sync),
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
    control: Arc<camerata_server::operator_stop::RunControl>,
) -> Result<InspectOutcome, InspectError> {
    use camerata_server::run_store as rs;
    // #995: a subfolder typed with `--resume` is refused before anything is looked up.
    refuse_subfolders(repos)?;
    let project_key = match repos {
        [] => None,
        [one] => Some(camerata_server::scan_cache::state_dir::repo_state_key(one)),
        many => Some(camerata_server::scan_cache::state_dir::project_state_key(
            many,
        )),
    };
    let run_id = rs::resolve_run_to_resume(run, project_key.as_deref(), rs::RunOrigin::Cli)
        .map_err(|e| InspectError::Failed(e.to_string()))?;
    let record = rs::read_record(&run_id).map_err(|e| InspectError::Failed(e.to_string()))?;
    // A run the cockpit started saved the cockpit's scan request, not these flags, and it needs
    // the project's settings to be read back: the cockpit is the place to resume it.
    if record.origin == rs::RunOrigin::Cockpit {
        return Err(InspectError::Failed(format!(
            "run {run_id} was started from the cockpit, so it is resumed there: open the \
             project's scan screen and choose Run what remains. `camerata inspect --resume` \
             resumes runs started from the command line"
        )));
    }
    repo_folders::refuse_repeatability_pass(&run_id, record.origin, "--resume")?;
    let mut args = repo_folders::saved_args(&run_id, &record.args)?;
    // #995: a run saved on a subfolder (before the rule) is refused, naming the root, before the
    // key lookup below.
    refuse_subfolders(&args.repo_dirs())?;
    if let Some(export) = export {
        args.export = export;
    }
    if max_cost_usd.is_some() {
        args.max_cost_usd = max_cost_usd;
    }
    // A resume keeps its build, but its finish (the date version 1 is sealed by) would read a
    // test clock: a client run refuses while one is set (#780), before any key lookup.
    if let Some(why) = camerata_server::run_clock::client_refusal(args.client_engagement) {
        return Err(InspectError::Failed(why));
    }
    let has_api_key = has_api_key();
    if seams.llm.is_none() {
        require_api_key_for_client_inspection(args.backend, has_api_key)?;
    }
    run_inspect_pipeline_controlled(
        args,
        has_api_key,
        creds,
        Seams {
            resume: Some(run_id),
            ..seams
        },
        control,
    )
    .await
}

/// The client lock on every model a resumed run will call, checked on the controls it will run
/// with (the kept models included), before any call: the refusal as the command line words it,
/// or `None` when the resume may run. A model refusal gets [`RESUME_MODEL_LOCK_FIX`] and a rule
/// index refusal gets [`RESUME_RULE_INDEX_FIX`] (#885).
pub(crate) fn resume_client_lock_refusal(
    client_engagement: bool,
    backend: ProjectBackend,
    model: Option<&str>,
    calibration_model: Option<&str>,
    selected_rule_ids: &[&str],
    controls: &camerata_server::cost_cap::RunControls,
) -> Option<String> {
    camerata_server::client_lock::refusal_for_run_models(
        client_engagement,
        backend,
        model,
        calibration_model,
        false,
        selected_rule_ids,
        controls,
    )
    .map(|why| why.worded(RESUME_MODEL_LOCK_FIX, RESUME_RULE_INDEX_FIX))
}

/// What the command line tells the operator to change when the client lock refuses a model a
/// resumed run keeps.
pub(crate) const RESUME_MODEL_LOCK_FIX: &str = "The run being resumed keeps the group review \
     model it started on. Start a new run with `--backend api` and Anthropic models, or pass \
     `--internal` if this is your own development and not client work.";

/// What the command line tells the operator to change when a resume is refused for the rule
/// index (#885). A resume reloads the arguments the run was saved with, so leaving the flag out
/// of the resume changes nothing: only a new run does.
pub(crate) const RESUME_RULE_INDEX_FIX: &str = "The run being resumed keeps the rule index it \
     started with (on). Start a new run without `--finder-rule-index`, or with `--internal` if \
     this is your own development and not client work.";

/// Production entry point for `camerata inspect --rerun-deterministic <RUN>` (#588): rerun the
/// deterministic stages of a saved run on this build with no model calls. No key is read and none
/// is needed. Everything a stored reply depends on must be unchanged; a reply the run does not
/// hold refuses the whole rerun. The shared work is in
/// [`camerata_server::run_store::open_for_rerun`].
pub async fn run_rerun_deterministic(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
) -> Result<InspectOutcome, InspectError> {
    rerun_deterministic_inspect(
        run,
        repos,
        export,
        &camerata_server::credentials::MemoryCredentialStore::new(),
        Seams {
            resume: None,
            llm: None,
            preflight_sink: &|text| print!("{text}"),
            tools: None,
        },
    )
    .await
}

/// [`run_rerun_deterministic`] with its credential store and seams explicit. A model handed in
/// through `seams.llm` is never called: a rerun's model seam is the store-only provider.
pub async fn rerun_deterministic_inspect(
    run: &str,
    repos: &[PathBuf],
    export: Option<PathBuf>,
    creds: &dyn camerata_server::credentials::CredentialStore,
    seams: Seams<'_>,
) -> Result<InspectOutcome, InspectError> {
    use camerata_server::run_store as rs;
    let project_key = match repos {
        [] => None,
        [one] => Some(camerata_server::scan_cache::state_dir::repo_state_key(one)),
        many => Some(camerata_server::scan_cache::state_dir::project_state_key(
            many,
        )),
    };
    let run_id = rs::resolve_run_to_resume(run, project_key.as_deref(), rs::RunOrigin::Cli)
        .map_err(|e| InspectError::Failed(e.to_string()))?;
    let record = rs::read_record(&run_id).map_err(|e| InspectError::Failed(e.to_string()))?;
    if record.origin == rs::RunOrigin::Cockpit {
        return Err(InspectError::Failed(format!(
            "run {run_id} was started from the cockpit; `camerata inspect --rerun-deterministic` \
             reruns runs started from the command line"
        )));
    }
    repo_folders::refuse_repeatability_pass(&run_id, record.origin, "--rerun-deterministic")?;
    let mut args = repo_folders::saved_args(&run_id, &record.args)?;
    if let Some(export) = export {
        args.export = export;
    }
    Box::pin(run_inspect_pipeline_as(
        args,
        true,
        creds,
        Seams {
            resume: Some(run_id),
            ..seams
        },
        true,
        // A rerun makes no model call: there is nothing for an operator's stop to cancel.
        Arc::new(camerata_server::operator_stop::RunControl::new()),
    ))
    .await
}

/// Render the scan's pipeline-integrity ledger (`crate::scan_ledger::ScanLedger`) into a
/// concise, human-scannable block for `camerata inspect`'s final stdout — see this module's
/// doc comment and the ledger module's own: a scan that completes "successfully" while an
/// entire detection layer (e.g. the external-tool/taint pass) silently never ran was, before
/// this, invisible from the console. The ledger already recorded the facts; nothing printed
/// them to a human.
///
/// Pure function — deterministic given `ledger`/`failed_passes`, no I/O, no wall-clock —
/// which is what makes it unit-testable directly against hand-built ledgers (see this module's
/// `tests` below) rather than only through a full scan.
///
/// Four sections, always in this order, concise mode (`verbose == false`):
/// 1. **PIPELINE STAGES** — every stage's `rows_in -> rows_out` plus its accounted
///    dispositions; any stage with `unaccounted > 0` gets a loud `!!` marker (never silently
///    folded into a clean-looking line).
/// 2. **DETECTION FAMILIES** — one line per [`RuleTier`] (`RuleTier::all()`, so a family with
///    NO recorded rules still gets a line, not silent omission), each showing how many rules
///    ran/were skipped and how many findings it emitted, plus the most common skip reasons. A
///    family with zero rules recorded OR zero rules that actually ran is flagged with `!!` —
///    the exact "an entire detection layer never executed" shape this was built to catch.
/// 3. **NOT RUN** — every rule [`ScanLedger::excluded_rules`] confirms did not run, with its
///    real reason, so a dark layer can never hide even when every stage happens to reconcile
///    cleanly.
/// 4. **FAILED PASSES** — every `FailedPass` disclosure, printed plainly (repo, pass name,
///    reason), verbatim — never summarized or truncated. When the batch runner kept notes about
///    spend the ledger cannot count, a **BATCH RUNNER NOTES** section follows.
///
/// `verbose == true` appends a fifth PER-RULE DETAIL section: one line per rule (id, ran?,
/// files evaluated, findings), sorted by rule id for stable output.
pub fn render_ledger_summary(
    ledger: &ScanLedger,
    failed_passes: &[FailedPass],
    verbose: bool,
) -> String {
    let mut out = String::new();

    writeln!(out, "== PIPELINE STAGES ==").ok();
    if ledger.stages().is_empty() {
        writeln!(out, "  (no stages recorded this scan)").ok();
    } else {
        for stage in ledger.stages() {
            let marker = if stage.unaccounted > 0 {
                "  !! UNACCOUNTED"
            } else {
                ""
            };
            writeln!(
                out,
                "  {:<28} rows {:>5} -> {:<5}  merged={:<3} held={:<3} informational={:<3} \
                 deduped={:<3} unaccounted={}{}",
                stage.stage,
                stage.rows_in,
                stage.rows_out,
                stage.merged_into.len(),
                stage.routed_held,
                stage.routed_informational,
                stage.deduped,
                stage.unaccounted,
                marker,
            )
            .ok();
        }
    }

    // The escalation formula's outcome: how many sites the group reviewer put in the architect's
    // queue against the budget, and which reasons took any past it.
    if let Some(block) = ledger.escalation() {
        writeln!(out, "\n== ESCALATION ==").ok();
        writeln!(out, "  {}", block.sentence()).ok();
        // Sites are the unit of the budget; the rows behind them are stated beside, when known.
        let rows = |n: usize| {
            if n == 0 {
                String::new()
            } else {
                format!(" ({n} rows)")
            }
        };
        writeln!(
            out,
            "  Escalated {} sites{}; {} candidate sites{}, {} below the line; group review model {}",
            block.escalated,
            rows(block.escalated_rows),
            block.candidates,
            rows(block.candidate_rows),
            block.candidates.saturating_sub(block.escalated),
            block.model.as_deref().unwrap_or("(none recorded)")
        )
        .ok();
        if !block.unplaced.is_empty() {
            writeln!(
                out,
                "  {} site(s) no rule group named were kept together as unplaced",
                block.unplaced.len()
            )
            .ok();
        }
        if block.rules_failed > 0 {
            writeln!(
                out,
                "  !! {} rule(s) could not be read by the group reviewer (see the failed \
                 passes)",
                block.rules_failed
            )
            .ok();
        }
    }

    writeln!(out, "\n== DETECTION FAMILIES ==").ok();
    for tier in RuleTier::all() {
        let rules: Vec<&RuleLedgerEntry> =
            ledger.rules_merged().filter(|r| r.tier == tier).collect();
        let ran = rules.iter().filter(|r| r.ran).count();
        let skipped = rules.len() - ran;
        let findings: usize = rules.iter().map(|r| r.findings_emitted).sum();

        // W13: `RuleTier::Unloaded` is the ONE member of this enum that is not an engine — it
        // holds rules whose own corpus file would not parse (see its doc comment). For it, and
        // only for it, ZERO recorded rules is the GOOD state, so the `!!` alarm polarity is
        // inverted: an empty bucket is a positive disclosure ("the rule library loaded
        // cleanly") and a NON-empty one is the alarm. Printing "this family never ran at all"
        // here would be the gate-cries-wolf failure mode on every single correct scan.
        if tier == RuleTier::Unloaded {
            if rules.is_empty() {
                writeln!(
                    out,
                    "  {:<40} none — the rule library loaded cleanly",
                    tier.family_label(),
                )
                .ok();
            } else {
                writeln!(
                    out,
                    "  {:<40} !! {} rule file(s) FAILED TO PARSE — those rules did not enter \
                     this scan at all; see NOT RUN below and the operator log for each path",
                    tier.family_label(),
                    rules.len(),
                )
                .ok();
            }
            continue;
        }
        if rules.is_empty() {
            writeln!(
                out,
                "  {:<40} !! ZERO RULES RECORDED — this family never ran at all this scan",
                tier.family_label(),
            )
            .ok();
            continue;
        }
        if ran == 0 {
            writeln!(
                out,
                "  {:<40} !! ran=0 skipped={skipped} findings={findings} — NO rule in this \
                 family ran this scan",
                tier.family_label(),
            )
            .ok();
        } else {
            writeln!(
                out,
                "  {:<40} ran={ran} skipped={skipped} findings={findings}",
                tier.family_label(),
            )
            .ok();
        }
        if skipped > 0 {
            let mut reason_counts: HashMap<&str, usize> = HashMap::new();
            for r in rules.iter().filter(|r| !r.ran) {
                *reason_counts
                    .entry(r.skip_reason.as_deref().unwrap_or("(no reason given)"))
                    .or_insert(0) += 1;
            }
            let mut reasons: Vec<(&str, usize)> = reason_counts.into_iter().collect();
            reasons.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            for (reason, count) in reasons.into_iter().take(3) {
                writeln!(out, "      skipped x{count}: {reason}").ok();
            }
        }
    }

    let excluded = ledger.excluded_rules();
    writeln!(out, "\n== NOT RUN ({}) ==", excluded.len()).ok();
    if excluded.is_empty() {
        writeln!(out, "  (every selected rule ran this scan)").ok();
    } else {
        for (id, reason) in &excluded {
            writeln!(out, "  {id:<40} {reason}").ok();
        }
    }

    writeln!(out, "\n== FAILED PASSES ({}) ==", failed_passes.len()).ok();
    if failed_passes.is_empty() {
        writeln!(out, "  (none)").ok();
    } else {
        for fp in failed_passes {
            writeln!(out, "  [{}] {}: {}", fp.repo, fp.pass, fp.reason).ok();
        }
    }

    // What the batch runner told the operator about spend the ledger cannot count: a batch the
    // provider no longer has, a submission that may have been orphaned. Printed in full, with or
    // without a spend limit; absent on a run with nothing to say.
    if !ledger.runner_notes().is_empty() {
        writeln!(
            out,
            "\n== BATCH RUNNER NOTES ({}) ==",
            ledger.runner_notes().len()
        )
        .ok();
        for note in ledger.runner_notes() {
            writeln!(out, "  {note}").ok();
        }
    }

    // What the model judged not a problem here: always listed when there is any, so the reviewer
    // reads it with the run, failures or none.
    if !ledger.not_a_problem_notes().is_empty() {
        writeln!(
            out,
            "\n== JUDGED NOT A PROBLEM HERE ({}) ==",
            ledger.not_a_problem_notes().len()
        )
        .ok();
        for note in ledger.not_a_problem_notes() {
            writeln!(out, "  {note}").ok();
        }
    }

    if verbose {
        // One line per (rule, repo): a rule that ran on one repo and not on another is two
        // lines, each naming its repo.
        let mut rules: Vec<&RuleLedgerEntry> = ledger.rules().collect();
        rules.sort_by(|a, b| (&a.rule_id, &a.repo).cmp(&(&b.rule_id, &b.repo)));
        writeln!(out, "\n== PER-RULE DETAIL ({}) ==", rules.len()).ok();
        for r in rules {
            let repo = if r.repo.is_empty() {
                String::new()
            } else {
                format!(" [{}]", r.repo)
            };
            writeln!(
                out,
                "  {:<40} ran={:<5} files_evaluated={:<6} findings={}{repo}",
                r.rule_id, r.ran, r.files_evaluated, r.findings_emitted,
            )
            .ok();
        }
    }

    out.trim_end().to_string()
}

/// The production-only key requirement: a client inspection on the `api` backend with no key
/// FAILS, naming the fix. It never degrades to a floor-only run or to the CLI backend (an
/// explicit `--backend cli` is the only way onto the subscription). Pure, so it is testable
/// without mutating process env. It lives here, not in [`validate_args`], because the
/// key-presence-injecting entry point deliberately runs `api` without a key to exercise the
/// deterministic floor with zero API spend.
pub fn require_api_key_for_client_inspection(
    backend: ProjectBackend,
    has_api_key: bool,
) -> Result<(), InspectError> {
    // The decision is the app's own `resolve_backend` (one rule for the CLI and the app); only
    // the wording is CLI-specific.
    if matches!(
        resolve_backend(backend, has_api_key),
        BackendResolution::Blocked { .. }
    ) {
        return Err(InspectError::Failed(
            "client inspections run on the Anthropic API, but no API key is configured. Add an \
             Anthropic API key in the app (Settings, Chat backend, API) or set ANTHROPIC_API_KEY, \
             and re-run. For your own development only (never client work), choose the Claude \
             Code subscription explicitly with `--internal --backend cli`."
                .to_string(),
        ));
    }
    Ok(())
}

/// Whether an Anthropic API key is available to this run: exactly whether the shared resolver
/// ([`camerata_server::credentials::anthropic_api_key`], the one the app and every model call
/// use) finds one in `store`, with `ANTHROPIC_API_KEY` as the fallback. The single place the
/// inspect path decides key presence, so `camerata inspect` uses the key saved in the app.
pub fn api_key_present(store: &dyn camerata_server::credentials::CredentialStore) -> bool {
    camerata_server::credentials::anthropic_api_key(store).is_some()
}

/// A client inspection is not started on a build with uncommitted changes or no commit, so the
/// build that starts it can be named exactly. `client_engagement` is false for `--internal`, which
/// is never refused. Checked at the production starts only (after the key check); a resume goes
/// through [`resume_inspect`], and the scripted test entries are not refused.
pub fn refuse_unfit_build_for_client(
    client_engagement: bool,
    build: &camerata_server::run_store::engine_pin::BuildId,
) -> Result<(), InspectError> {
    match camerata_server::run_store::engine_pin::client_start_refusal(client_engagement, build) {
        Some(why) => Err(InspectError::Failed(why)),
        None => Ok(()),
    }
}

/// Production entry point: resolves the Anthropic key from the REAL Keychain (the one the app's
/// Settings writes), with `ANTHROPIC_API_KEY` as the fallback, then runs
/// [`run_inspect_with_store`].
pub async fn run_inspect(args: InspectArgs) -> Result<InspectOutcome, InspectError> {
    // Ctrl+C and SIGTERM stop the run the way the app's stop does (#583).
    operator_stop::run_stoppable(operator_stop::spawn_stop_listener(), |control| {
        run_inspect_with_store_controlled(
            args,
            &camerata_server::credentials::KeyringCredentialStore,
            control,
        )
    })
    .await
}

/// [`run_inspect`] with the credential store injected (tests pass an in-memory one so nothing
/// touches the real Keychain). Requires a key for the `api` backend
/// ([`require_api_key_for_client_inspection`]) and runs the pipeline with this same store, so
/// the audit's `Llm` is built with the key the check just found. See
/// [`run_inspect_with_key_presence`], and [`validate_args`]'s doc comment, for why the key
/// check is a separate, injectable parameter.
pub async fn run_inspect_with_store(
    args: InspectArgs,
    store: &dyn camerata_server::credentials::CredentialStore,
) -> Result<InspectOutcome, InspectError> {
    run_inspect_with_store_controlled(
        args,
        store,
        Arc::new(camerata_server::operator_stop::RunControl::new()),
    )
    .await
}

/// [`run_inspect_with_store`] on the run control `control`.
async fn run_inspect_with_store_controlled(
    args: InspectArgs,
    store: &dyn camerata_server::credentials::CredentialStore,
    control: Arc<camerata_server::operator_stop::RunControl>,
) -> Result<InspectOutcome, InspectError> {
    // A test clock refuses a client run before anything else is looked up (#780).
    if let Some(why) = camerata_server::run_clock::client_refusal(args.client_engagement) {
        return Err(InspectError::Failed(why));
    }
    // #995: a subfolder is refused before the key lookup, so the refusal names the root and a
    // refused command never reads the Keychain.
    refuse_subfolders(&args.repo_dirs())?;
    let has_api_key = api_key_present(store);
    require_api_key_for_client_inspection(args.backend, has_api_key)?;
    refuse_unfit_build_for_client(
        args.client_engagement,
        &camerata_server::run_store::engine_pin::BuildId::current(),
    )?;
    run_inspect_pipeline(args, has_api_key, store, control).await
}

/// The stderr line for a run its outage stop ended: why it stopped, that nothing was exported and
/// how to resume it.
pub fn outage_stop_line(outcome: &InspectOutcome) -> String {
    // The stop record's own reason: a rate limit or a billing refusal is not "could not be
    // reached".
    let why = outcome
        .outage
        .as_ref()
        .map_or(camerata_server::run_health::STOP_PHRASE_UNREACHABLE, |o| {
            o.trigger.phrase()
        });
    format!(
        "camerata inspect: THE RUN STOPPED because {why}. Nothing was exported, internal or for a \
         client (see the passes listed as NOT RUN above). Resume it when the provider is back \
         (camerata inspect --resume); the stop reason is in the run's run.json."
    )
}

/// Format the final report block `main.rs` prints after a successful run.
pub fn format_outcome_report(outcome: &InspectOutcome) -> String {
    let backend_label = match outcome.backend {
        ProjectBackend::Cli => "cli",
        ProjectBackend::Api => "api",
    };
    let telemetry = outcome
        .stage_telemetry
        .as_ref()
        .map(|t| format!("\n{}", t.render_table()))
        .unwrap_or_default();
    let cap = outcome
        .cost_cap
        .as_ref()
        .map(render_cost_cap)
        .unwrap_or_default()
        + &outcome
            .outage
            .as_ref()
            .map(render_outage)
            .unwrap_or_default();
    // What the saved run wants the operator to know that is not a failure: in the summary, not in
    // run.json alone.
    let notes: String = outcome
        .run_notes
        .iter()
        .map(|note| format!("run note: {note}\n"))
        .collect();
    format!(
        "camerata inspect: {} — backend: {backend_label}, findings: {}\n\
         {}\nintegrity ledger: {}\n{}\nefficiency measures: {}\n{cap}{notes}\n{}{telemetry}",
        // An outage-stopped run exports nothing (#582).
        if outcome.outage_stopped() {
            "nothing exported (the run stopped; resume it to finish)".to_string()
        } else {
            format!(
                "wrote {} ({} bytes)",
                outcome.export_path.display(),
                outcome.export_zip_bytes
            )
        },
        outcome.findings_count,
        outcome.release_gate,
        outcome.ledger_path.display(),
        format_usage_report(outcome.actual_usage.as_ref(), outcome.batch),
        outcome.efficiency.render(),
        outcome.ledger_summary,
    )
}

/// The outage block of the final report: what stopped the run and how much was never sent.
fn render_outage(outage: &camerata_server::run_health::OutageRecord) -> String {
    format!(
        "RUN STOPPED: {} ({}). This inspection is INCOMPLETE: {} scan pass(es) and {} stage(s) \
         were never sent (listed under FAILED PASSES as NOT RUN), and nothing was exported. Resume \
         it when the provider is reachable.\n",
        outage.trigger.detail,
        outage.trigger.class.as_str(),
        outage.not_run_passes.len(),
        outage.not_run_stages.len()
    )
}

/// How every pause message starts: a pause note older than the record (a late piece refreshes
/// the stop) is not printed a second time.
const PAUSE_NOTE_START: &str = "Paused before going over the approved amount";

/// The spend-limit block of the final report: what was set, what was spent, and, when the limit
/// stopped the run, that the export is incomplete and what was not run. Operator-only (dollar
/// figures live here, never in the export).
fn render_cost_cap(cap: &camerata_server::cost_cap::CostCapRecord) -> String {
    let mut out = format!(
        "spend limit: ${:.2}, spent ${:.2}",
        cap.cap_usd, cap.spent_usd
    );
    let pause = cap
        .checkpoint
        .as_ref()
        .filter(|c| c.stopped)
        .map(camerata_server::cost_checkpoint::CostCheckpoint::pause_message);
    if let Some(message) = &pause {
        // The cost checkpoint paused the run before it went over the approved amount: not the
        // limit reached, and nothing was spent past it.
        write!(
            out,
            ". {message} This inspection is INCOMPLETE: {} scan pass(es) and {} stage(s) were NOT \
             RUN (listed under FAILED PASSES).",
            cap.not_run_passes.len(),
            cap.not_run_stages.len()
        )
        .ok();
    } else if cap.stopped_the_run() {
        // The limit was reached, or it could not be enforced because a call's cost could not be
        // determined: two different things, and the operator is told which (the note that
        // follows names the model and the call).
        let how = if cap.cost_unknown {
            "COULD NOT BE ENFORCED (a call's cost could not be determined, so the run stopped \
             instead of running past the limit unseen)."
        } else {
            "REACHED."
        };
        write!(
            out,
            " -- {how} This inspection is INCOMPLETE: {} scan pass(es) and {} stage(s) were NOT RUN \
             (listed under FAILED PASSES). Passes already started finish, so a run can end about one pass \
             over the limit.",
            cap.not_run_passes.len(),
            cap.not_run_stages.len()
        )
        .ok();
    } else if cap.spent_usd >= cap.cap_usd {
        // The run's spend is at or past the limit and nothing was refused: the stored replies of
        // a resume, or a last call that crossed the line with nothing left to send.
        out.push_str(" -- reached; nothing was left to send, so the inspection is complete");
    } else {
        out.push_str(" (not reached)");
    }
    for note in cap
        .notes
        .iter()
        .filter(|n| pause.is_none() || !n.starts_with(PAUSE_NOTE_START))
    {
        write!(out, "\n  {note}").ok();
    }
    out.push('\n');
    out
}

#[cfg(test)]
mod redaction_tests;

#[cfg(test)]
mod exit_code_tests;

/// The refusal message when the run is on the cli backend with a real Claude Code that is too
/// old (or unreadable) for a model the run will call; `None` when nothing needs refusing.
pub(crate) fn cli_version_refusal(
    on_cli: bool,
    scripted: bool,
    models: &[(String, String)],
    check: impl FnOnce(&[(String, String)]) -> Result<(), String>,
) -> Option<String> {
    if !on_cli || scripted {
        return None;
    }
    check(models).err()
}

#[cfg(test)]
mod finder_tests;

#[cfg(test)]
mod resume_lock_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use camerata_server::scan_ledger::StageAccounting;

    fn gate_failure(checks: &[camerata_server::release_gate::CheckId]) -> InspectError {
        use camerata_server::release_gate::{CheckOutcome, GateFailure, GateReport, Problem};
        InspectError::ReleaseBlocked(GateFailure {
            stem: "acme-app".to_string(),
            report: GateReport {
                checks: checks
                    .iter()
                    .map(|c| CheckOutcome {
                        check: *c,
                        problems: vec![Problem::new("f", "l", "m", None)],
                    })
                    .collect(),
            },
        })
    }

    /// A gate block holds the run for the owner's decisions only when every blocking check is a
    /// missing reviewer decision; a secret, a parity mismatch or any other block records a reason
    /// instead, and a block mixing the two does too.
    #[test]
    fn only_a_block_that_is_nothing_but_missing_decisions_holds_the_run() {
        use camerata_server::release_gate::CheckId;
        assert_eq!(
            export_refusal_of(&gate_failure(&[
                CheckId::CriticalOrUnsureWithoutDecision,
                CheckId::EvidenceUnverified,
            ])),
            ExportRefusal::HeldForDecisions
        );
        let other = |e: InspectError| matches!(export_refusal_of(&e), ExportRefusal::Other(_));
        assert!(other(gate_failure(&[CheckId::Secrets])));
        assert!(other(gate_failure(&[
            CheckId::CriticalOrUnsureWithoutDecision,
            CheckId::OperatorPaths,
        ])));
        assert!(other(gate_failure(&[])));
        assert!(other(InspectError::Failed("x".to_string())));
        match export_refusal_of(&gate_failure(&[CheckId::Secrets])) {
            ExportRefusal::Other(reason) => {
                assert!(reason.contains("release gate refused") && reason.contains("secrets"));
            }
            other => panic!("{other:?}"),
        }
    }

    /// The message after a failed write of the run's record says, for each kind of run, what changed
    /// and what to run next, and never claims the run is untouched.
    #[test]
    fn the_record_not_saved_message_is_true_for_each_kind_of_run() {
        let common = "the run's record could not be saved (disk full). This attempt had already \
                      marked the run running and raised its attempt number, and the report in \
                      the run folder may already be newer than the record. ";
        assert_eq!(
            record_not_saved_message("run-1", &"disk full", RunWas::Held),
            format!(
                "{common}The run still reads as held for your decisions: a resume is refused \
                 and `camerata inspect --recheck-saved run-1` is accepted. Run it again once \
                 the run folder can be written to."
            )
        );
        assert_eq!(
            record_not_saved_message("run-1", &"disk full", RunWas::ExportRefused),
            format!(
                "{common}The run still reads as one whose export was refused: run `camerata \
                 inspect --recheck-saved run-1` again once the run folder can be written to."
            )
        );
        assert_eq!(
            record_not_saved_message("run-1", &"disk full", RunWas::Other),
            format!(
                "{common}The run is marked running and reads as interrupted, and any reasons it \
                 recorded before were cleared when this attempt opened it: run `camerata \
                 inspect --resume run-1` once the run folder can be written to."
            )
        );
        for was in [RunWas::Held, RunWas::ExportRefused, RunWas::Other] {
            let m = record_not_saved_message("run-1", &"x", was);
            assert!(
                !m.contains("not updated") && !m.contains("left as it was"),
                "{m}"
            );
            assert!(!m.contains('\u{2014}') && !m.contains('\u{2013}'), "{m}");
        }
    }

    /// A run with no run folder saves its report beside the ledger, under the ledger's stem.
    #[test]
    fn a_run_with_no_run_folder_saves_its_report_beside_the_ledger() {
        assert_eq!(
            saved_report_beside(Path::new("/state/camerata/acme-one-1234abcd.ledger.json")),
            PathBuf::from("/state/camerata/acme-one-1234abcd.report.json")
        );
    }

    /// The message says the report was not saved, where, and how to finish the run.
    #[test]
    fn the_report_not_saved_message_says_what_happened_and_what_to_do() {
        let e = std::io::Error::other("read-only folder");
        let saved = report_not_saved(Path::new("/state/runs/r1/report.json"), &e, Some("r1"));
        assert!(saved.starts_with("the report was not saved"), "{saved}");
        assert!(saved.contains("/state/runs/r1/report.json"), "{saved}");
        assert!(saved.contains("read-only folder"), "{saved}");
        assert!(
            saved.contains("`camerata inspect --resume r1` saves the report and finishes the run"),
            "{saved}"
        );
        assert!(saved.contains("can be written to."), "{saved}");
        assert!(!saved.contains("stored replies"), "{saved}");
        let unsaved = report_not_saved(Path::new("/x.report.json"), &e, None);
        assert!(unsaved.contains("no saved run to resume"), "{unsaved}");
    }

    /// A refusal for a split rule names the rule and says where it is decided.
    #[test]
    fn a_split_rule_refusal_names_the_rule_and_points_to_the_desktop_app() {
        use camerata_server::release_gate::{CheckId, GateFailure, GateReport, Problem};
        let mut report = GateReport::default();
        report.record(
            CheckId::SplitRuleWithoutDecision,
            vec![Problem::new(
                "json/all-findings.json",
                "acme/app ARCH-TRIGGER-ENV-1",
                "the rule ARCH-TRIGGER-ENV-1 is split between options and has no decision.",
                None,
            )],
        );
        let shown = InspectError::ReleaseBlocked(GateFailure {
            stem: "acme-app".into(),
            report,
        })
        .to_string();
        assert!(shown.contains("ARCH-TRIGGER-ENV-1"), "{shown}");
        assert!(shown.contains("desktop app"), "{shown}");
        assert!(shown.contains("then export"), "{shown}");
    }

    #[test]
    fn the_triage_log_is_named_for_the_zip_and_marked_internal_in_its_folder() {
        assert_eq!(
            triage_log_path_beside(Path::new("/out/run.zip")),
            PathBuf::from("/out/run-triage-log-INTERNAL.csv")
        );
        assert_eq!(
            triage_log_path_beside(Path::new("run.zip")),
            PathBuf::from("run-triage-log-INTERNAL.csv")
        );
    }

    #[test]
    fn the_operator_triage_log_is_written_beside_the_zip_and_never_touches_it() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("run.zip");
        std::fs::write(&zip, b"zip bytes").unwrap();
        let report =
            camerata_server::onboard::ScanReport::gated(&["acme/portal".to_string()]).seal();
        let written =
            write_triage_log_beside_zip(&report, None, &Default::default(), &zip).unwrap();
        assert_eq!(written, dir.path().join("run-triage-log-INTERNAL.csv"));
        let text = std::fs::read_to_string(&written).unwrap();
        let mut lines = text.lines();
        assert!(
            lines
                .next()
                .unwrap()
                .starts_with(camerata_server::xlsx_export::triage_log::INTERNAL_MARK),
            "{text}"
        );
        assert!(lines.next().unwrap().starts_with("Rule ID,"), "{text}");
        assert_eq!(
            std::fs::read(&zip).unwrap(),
            b"zip bytes",
            "the zip is untouched"
        );
    }

    fn base_args(repo: PathBuf, export: PathBuf) -> InspectArgs {
        InspectArgs {
            repo,
            also_repos: Vec::new(),
            repo_names: Vec::new(),
            export,
            backend: ProjectBackend::Cli,
            batch: false,
            realtime: false,
            model: None,
            calibration_model: None,
            fix_model: None,
            clone_judge_model: None,
            group_review_model: None,
            dup_check_model: None,
            rule_fit_model: None,
            escalation_rate: None,
            escalation_floor: None,
            full: false,
            verbose: false,
            max_cost_usd: None,
            efficiency: Vec::new(),
            client: "Example Client Ltd".to_string(),
            // The maintainer's own run: these tests exercise the `cli` backend's validation.
            client_engagement: false,
            run_client_tooling: false,
            consensus: false,
            finder: Default::default(),
            exclude: Vec::new(),
        }
    }

    // ── run controls: --efficiency and --max-cost-usd ───────────────────────────────

    #[test]
    fn efficiency_flags_switch_exactly_the_named_measures() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("o.zip"));
        args.efficiency = vec![
            "warm_schedule=off".to_string(),
            "truncation_retry=off".to_string(),
            "warm_schedule=on".to_string(),
        ];
        let controls = args.run_controls().unwrap();
        assert_eq!(controls.efficiency.disabled(), vec!["truncation_retry"]);
        assert_eq!(controls.max_cost_usd, None);
    }

    #[test]
    fn an_unknown_measure_or_a_bad_cap_is_refused_before_anything_runs() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("o.zip"));
        args.efficiency = vec!["warm_shedule=off".to_string()];
        let err = validate_args(&args, false).expect_err("a typo must not silently leave it on");
        assert!(
            err.contains("--efficiency") && err.contains("warm_schedule"),
            "{err}"
        );

        args.efficiency.clear();
        for bad in [0.0, -3.0, f64::NAN] {
            args.max_cost_usd = Some(bad);
            let err = validate_args(&args, false).expect_err("a non-positive cap");
            assert!(err.contains("--max-cost-usd"), "{err}");
        }
        args.max_cost_usd = Some(12.5);
        validate_args(&args, false).unwrap();
        assert_eq!(args.run_controls().unwrap().max_cost_usd, Some(12.5));
    }

    #[test]
    fn the_fix_model_flag_reaches_the_run_controls() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("o.zip"));
        assert_eq!(args.run_controls().unwrap().fix_model, None);
        args.fix_model = Some("claude-opus-5".to_string());
        let controls = args.run_controls().unwrap();
        assert_eq!(controls.fix_model.as_deref(), Some("claude-opus-5"));
        assert_eq!(
            controls.fix_model_for(Some("claude-sonnet-5"), None),
            Some("claude-opus-5"),
            "an explicit fix model wins over the switch"
        );
    }

    /// `--clone-judge-model` is the only way to move the duplicate-code checker on the command
    /// line; unset, it runs on the built-in fast default (Haiku 5.5). The environment has no
    /// say, and the client lock checks the judge's model like any other.
    #[test]
    #[serial_test::serial(process_env)]
    fn the_clone_judge_model_flag_reaches_the_run_controls_and_the_client_lock() {
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_CLONE_JUDGE_MODEL", "env-judge");
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("o.zip"));
        let controls = args.run_controls().unwrap();
        assert_eq!(controls.clone_judge_model, None);
        assert_eq!(controls.clone_judge_model_for(), "claude-haiku-5-5");
        args.clone_judge_model = Some("claude-haiku-4-5-20251001".to_string());
        let controls = args.run_controls().unwrap();
        assert_eq!(
            controls.clone_judge_model_for(),
            "claude-haiku-4-5-20251001",
            "the older id stays selectable"
        );
        args.clone_judge_model = Some("other-vendor/judge".to_string());
        args.client_engagement = true;
        args.backend = ProjectBackend::Api;
        let refusal = require_client_lock(&args).unwrap_err();
        assert!(
            refusal.contains("the clone judge") && refusal.contains("other-vendor/judge"),
            "{refusal}"
        );
        // The agent finder's model is checked too: a client engagement (no --internal) with the
        // agent finder on another vendor's model is refused before anything is read.
        args.clone_judge_model = None;
        args.finder.finder = camerata_server::ai_audit::agent_finder::FinderChoice::Agent;
        args.finder.model = Some("other-vendor/x".to_string());
        let refusal = validate_args(&args, true).unwrap_err();
        assert!(
            refusal.contains("the finder") && refusal.contains("other-vendor/x"),
            "{refusal}"
        );
        args.finder.model = Some("claude-opus-5-5".to_string());
        assert!(require_client_lock(&args).is_ok());
    }

    #[test]
    fn the_final_report_states_the_efficiency_set_and_the_spend_limit() {
        use camerata_server::cost_cap::{CostCapRecord, NotRunPass};
        let mut efficiency = camerata_server::efficiency::EfficiencyConfig::default();
        efficiency.set("result_cache", false).unwrap();
        let mut outcome = InspectOutcome {
            run_id: None,
            export_path: PathBuf::from("/tmp/out.zip"),
            export_zip_bytes: 1,
            backend: ProjectBackend::Api,
            batch: false,
            actual_usage: None,
            findings_count: 0,
            ledger_summary: String::new(),
            ledger_path: PathBuf::from("/tmp/l.json"),
            release_gate: "release gate: passed (6 checks)".to_string(),
            stage_telemetry: None,
            preflight: None,
            efficiency,
            cost_cap: Some(CostCapRecord {
                repos_not_finished: Vec::new(),
                cost_unknown: false,
                checkpoint: None,
                cap_usd: 5.0,
                spent_usd: 5.4,
                not_run_passes: vec![NotRunPass {
                    files: Vec::new(),
                    repo: "r".into(),
                    group: "pass[all]".into(),
                    chunk: 1,
                    n_chunks: 1,
                    rule_batch: 2,
                    n_rule_batches: 2,
                    rule_ids: vec!["A-1".into()],
                    class: camerata_server::cost_cap::FailureClass::SpendLimit,
                }],
                not_run_stages: Vec::new(),
                notes: Vec::new(),
            }),
            outage: None,
            incomplete_reasons: Vec::new(),
            failure_lines: Vec::new(),
            run_notes: Vec::new(),
        };
        let text = format_outcome_report(&outcome);
        assert!(
            text.contains("result_cache=off") && text.contains("warm_schedule=on"),
            "{text}"
        );
        assert!(
            text.contains("spend limit: $5.00, spent $5.40 -- REACHED"),
            "{text}"
        );
        assert!(
            text.contains("INCOMPLETE") && text.contains("NOT RUN"),
            "{text}"
        );
        assert!(outcome.cost_capped());

        outcome.cost_cap.as_mut().unwrap().not_run_passes.clear();
        assert!(
            !outcome.cost_capped(),
            "a cap that stopped nothing is not a capped run"
        );
        // Spend of $5.40 against $5.00 with nothing refused (the last call crossed the line, or a
        // resume's stored replies did): reached, and nothing was left to send. "(not reached)"
        // beside a spend over the limit was the old, wrong line.
        let past = format_outcome_report(&outcome);
        assert!(!past.contains("(not reached)"), "{past}");
        assert!(past.contains("nothing was left to send"), "{past}");
        outcome.cost_cap.as_mut().unwrap().spent_usd = 3.0;
        assert!(format_outcome_report(&outcome).contains("(not reached)"));
    }

    /// A run stopped because a call's cost could not be determined did not reach its limit: the
    /// operator's summary line says the limit could not be enforced, with the amounts, never
    /// "REACHED" (the 2026-10-29 run had spent under a cent of $10 when it was told that).
    #[test]
    fn the_spend_limit_line_says_could_not_be_enforced_when_a_cost_was_unknown() {
        use camerata_server::cost_cap::{CostCapRecord, NotRunPass};
        let record = CostCapRecord {
            repos_not_finished: Vec::new(),
            cost_unknown: true,
            checkpoint: None,
            cap_usd: 10.0,
            spent_usd: 0.0095,
            not_run_passes: vec![NotRunPass {
                files: Vec::new(),
                repo: "r".into(),
                group: "pass[all]".into(),
                chunk: 1,
                n_chunks: 1,
                rule_batch: 2,
                n_rule_batches: 2,
                rule_ids: vec!["A-1".into()],
                class: camerata_server::cost_cap::FailureClass::SpendLimit,
            }],
            not_run_stages: Vec::new(),
            notes: vec![
                "The spend limit could not be enforced past this point: a call to \
                         `claude-unlisted-9` reported no cost."
                    .to_string(),
            ],
        };
        let text = render_cost_cap(&record);
        assert!(text.contains("spend limit: $10.00, spent $0.01"), "{text}");
        assert!(text.contains("COULD NOT BE ENFORCED"), "{text}");
        assert!(text.contains("could not be determined"), "{text}");
        assert!(!text.contains("REACHED"), "{text}");
        assert!(
            text.contains("INCOMPLETE") && text.contains("NOT RUN"),
            "{text}"
        );
        assert!(
            text.contains("`claude-unlisted-9`"),
            "the note follows: {text}"
        );
        // The plain reached case is unchanged.
        let reached = CostCapRecord {
            cost_unknown: false,
            spent_usd: 10.4,
            ..record
        };
        assert!(render_cost_cap(&reached).contains("-- REACHED."));
    }

    /// A run the cost checkpoint paused is reported as a pause, never as the limit reached.
    #[test]
    fn a_paused_run_renders_the_pause_message_not_reached() {
        use camerata_server::cost_cap::CostCapRecord;
        // A run the cost checkpoint paused is not a limit reached.
        let paused = CostCapRecord {
            checkpoint: Some(camerata_server::cost_checkpoint::CostCheckpoint {
                approved_usd: 5.0,
                spent_usd: 3.0,
                projected_usd: 6.0,
                pieces_done: 1,
                pieces_left: 1,
                stopped: true,
                new_estimate_usd: Some(6.0),
                difference_usd: Some(1.0),
                stopped_before: "agent finder".into(),
                reserve_usd: 0.0,
            }),
            cap_usd: 5.0,
            spent_usd: 3.0,
            ..CostCapRecord::default()
        };
        let text = render_cost_cap(&paused);
        assert!(
            text.contains("Paused before going over the approved amount"),
            "{text}"
        );
        assert!(!text.contains("REACHED"), "{text}");
        assert!(!text.contains(" -- "), "{text}");
    }

    /// A late piece refreshes the stop, so the note stored at the first pause is older than the
    /// record: the report says the pause once.
    #[test]
    fn a_pause_is_rendered_once_whatever_older_pause_notes_were_stored() {
        use camerata_server::cost_cap::CostCapRecord;
        use camerata_server::cost_checkpoint::CostCheckpoint;
        let stop = |spent: f64| CostCheckpoint {
            approved_usd: 5.0,
            spent_usd: spent,
            projected_usd: 8.0,
            pieces_done: 1,
            pieces_left: 1,
            stopped: true,
            new_estimate_usd: Some(8.0),
            difference_usd: Some(3.0),
            stopped_before: "agent finder".into(),
            reserve_usd: 0.0,
        };
        let record = CostCapRecord {
            cap_usd: 5.0,
            spent_usd: 6.0,
            checkpoint: Some(stop(6.0)),
            notes: vec![stop(3.0).pause_message(), "another note".into()],
            ..CostCapRecord::default()
        };
        let text = render_cost_cap(&record);
        assert_eq!(text.matches("Paused before").count(), 1, "{text}");
        assert!(text.contains("spent $6.00, 1 piece left"), "{text}");
        assert!(text.contains("another note"), "{text}");
    }

    /// A resume whose stored replies already cost more than the limit (tutorly, 2026-11-06:
    /// $43.51 stored against $25) sent nothing and finished, so the report said "(not reached)"
    /// beside a spend over the limit. It says the limit was reached and that nothing was left
    /// to send, which is not the same as the inspection being cut short.
    #[test]
    fn a_limit_passed_with_nothing_refused_is_not_reported_as_not_reached() {
        use camerata_server::cost_cap::CostCapRecord;
        let record = CostCapRecord {
            cap_usd: 25.0,
            spent_usd: 43.51,
            ..CostCapRecord::default()
        };
        let text = render_cost_cap(&record);
        assert!(text.contains("spend limit: $25.00, spent $43.51"), "{text}");
        assert!(!text.contains("not reached"), "{text}");
        assert!(
            text.contains("reached") && text.contains("nothing was left to send"),
            "{text}"
        );
        assert!(
            !text.contains("INCOMPLETE"),
            "nothing was refused, so the inspection is complete: {text}"
        );
        // Under the limit the line is unchanged.
        let under = CostCapRecord {
            spent_usd: 3.0,
            ..record
        };
        assert!(render_cost_cap(&under).contains("(not reached)"));
    }

    // ── validate_args ────────────────────────────────────────────────────────────────

    #[test]
    fn validate_args_rejects_a_missing_repo_directory() {
        let dir = tempfile::tempdir().unwrap();
        let args = base_args(dir.path().join("does-not-exist"), dir.path().to_path_buf());
        let err = validate_args(&args, false).expect_err("must reject a missing --repo");
        assert!(err.contains("does not exist"), "{err}");
        assert!(err.contains("--repo"), "{err}");
    }

    #[test]
    fn validate_args_rejects_a_repo_path_that_is_a_file_not_a_directory() {
        let dir = tempfile::tempdir().unwrap();
        let file_path = dir.path().join("not-a-dir.txt");
        std::fs::write(&file_path, "x").unwrap();
        let args = base_args(file_path, dir.path().to_path_buf());
        assert!(validate_args(&args, false).is_err());
    }

    #[test]
    fn validate_args_rejects_a_missing_export_directory() {
        let dir = tempfile::tempdir().unwrap();
        let args = base_args(
            dir.path().to_path_buf(),
            dir.path().join("nope").join("out.zip"),
        );
        let err = validate_args(&args, false).expect_err("must reject a missing --export dir");
        assert!(err.contains("--export directory"), "{err}");
    }

    #[test]
    fn validate_args_accepts_an_export_path_with_no_directory_component() {
        // `--export out.zip` (relative, no leading dir) must resolve against ".", not error.
        let dir = tempfile::tempdir().unwrap();
        let args = base_args(dir.path().to_path_buf(), PathBuf::from("out.zip"));
        assert!(validate_args(&args, false).is_ok());
    }

    // ── M11: several repos, one project ───────────────────────────────────────────────

    /// Two folders, each with a `src/index.ts` (the same path in both repos).
    fn two_repos() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("api");
        let b = root.path().join("web");
        for dir in [&a, &b] {
            std::fs::create_dir_all(dir.join("src")).unwrap();
            std::fs::write(dir.join("src/index.ts"), "export const x = 1;\n").unwrap();
        }
        (root, a, b)
    }

    fn multi(a: PathBuf, b: PathBuf, names: &[&str], export: PathBuf) -> InspectArgs {
        let mut args = base_args(a, export);
        args.also_repos = vec![b];
        args.repo_names = names.iter().map(|n| n.to_string()).collect();
        args
    }

    #[test]
    fn a_lone_repo_without_a_name_is_still_named_for_its_folder() {
        let (root, a, _) = two_repos();
        let args = base_args(a.clone(), root.path().join("o.zip"));
        assert_eq!(
            args.resolve_sources().unwrap(),
            vec![("api".to_string(), a)]
        );
        validate_args(&args, false).unwrap();
    }

    #[test]
    fn several_repos_resolve_to_one_named_source_each() {
        let (root, a, b) = two_repos();
        let args = multi(
            a.clone(),
            b.clone(),
            &["acme/api", "acme/web"],
            root.path().join("o.zip"),
        );
        assert_eq!(
            args.resolve_sources().unwrap(),
            vec![("acme/api".to_string(), a), ("acme/web".to_string(), b)]
        );
        validate_args(&args, false).unwrap();
    }

    #[test]
    fn several_repos_without_names_are_refused_with_the_fix() {
        let (root, a, b) = two_repos();
        let args = multi(a, b, &[], root.path().join("o.zip"));
        let err = validate_args(&args, false).expect_err("a folder name is not a repo name");
        assert!(err.contains("--repo-name OWNER/REPO"), "{err}");
    }

    #[test]
    fn a_name_count_that_does_not_match_the_repo_count_is_refused() {
        let (root, a, b) = two_repos();
        let args = multi(a, b, &["acme/api"], root.path().join("o.zip"));
        let err = validate_args(&args, false).expect_err("one name for two repos");
        assert!(err.contains("one name per repo"), "{err}");
    }

    /// The names go through `validate_repo_name`: a folder-style name, a name with a space and a
    /// path-escaping name are all refused, naming the flag.
    #[test]
    fn repo_names_are_validated_as_owner_slash_repo() {
        let (root, a, b) = two_repos();
        for bad in ["api", "acme/we b", "acme/../x", "acme/web/extra", ""] {
            let args = multi(
                a.clone(),
                b.clone(),
                &["acme/api", bad],
                root.path().join("o.zip"),
            );
            let err = validate_args(&args, false).expect_err(bad);
            assert!(err.contains("--repo-name"), "{bad}: {err}");
        }
    }

    #[test]
    fn two_repos_may_not_share_a_name_or_a_folder() {
        let (root, a, b) = two_repos();
        let same_name = multi(
            a.clone(),
            b,
            &["acme/api", "acme/api"],
            root.path().join("o.zip"),
        );
        let err = same_name.resolve_sources().expect_err("same name");
        assert!(err.contains("needs its own name"), "{err}");
        let same_dir = multi(
            a.clone(),
            a,
            &["acme/api", "acme/web"],
            root.path().join("o.zip"),
        );
        let err = same_dir.resolve_sources().expect_err("same folder");
        assert!(err.contains("more than once"), "{err}");
    }

    #[test]
    fn a_missing_second_repo_is_named() {
        let (root, a, b) = two_repos();
        let gone = b.join("nope");
        let args = multi(
            a,
            gone.clone(),
            &["acme/api", "acme/web"],
            root.path().join("o.zip"),
        );
        let err = validate_args(&args, false).expect_err("missing second repo");
        assert!(err.contains(&gone.display().to_string()), "{err}");
    }

    /// One project has ONE cache and ONE ledger, whatever order the repos were named in, and
    /// they are not the files of either repo alone.
    ///
    /// Each path read resolves the state dir from process environment, which other tests in
    /// this binary mutate, so it takes the `process_env` key like
    /// `bookkeeping_is_never_written_into_the_scanned_repo` (it flaked once in a full run).
    #[test]
    #[serial_test::serial(process_env)]
    fn several_repos_share_one_cache_and_one_ledger() {
        let (root, a, b) = two_repos();
        let ab = multi(
            a.clone(),
            b.clone(),
            &["acme/api", "acme/web"],
            root.path().join("o.zip"),
        );
        let ba = multi(
            b.clone(),
            a.clone(),
            &["acme/web", "acme/api"],
            root.path().join("o.zip"),
        );
        assert_eq!(ab.state_paths(), ba.state_paths());
        let (cache, ledger) = ab.state_paths();
        assert_ne!(cache, ledger);
        let alone_a = base_args(a, root.path().join("o.zip")).state_paths();
        let alone_b = base_args(b, root.path().join("o.zip")).state_paths();
        assert_ne!(cache, alone_a.0);
        assert_ne!(cache, alone_b.0);
        // A single repo keeps the key it always had.
        assert_eq!(alone_a.0, manifest_cache_path(&ab.repo));
        assert_eq!(alone_a.1, ledger_path(&ab.repo));
    }

    #[test]
    fn validate_args_rejects_batch_on_the_cli_backend() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().to_path_buf());
        args.batch = true;
        args.backend = ProjectBackend::Cli;
        let err = validate_args(&args, true).expect_err("batch must require the api backend");
        assert!(err.contains("--batch requires --backend api"), "{err}");
    }

    #[test]
    fn validate_args_rejects_forcing_batch_and_realtime_together() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().to_path_buf());
        args.backend = ProjectBackend::Api;
        args.batch = true;
        args.realtime = true;
        let err = validate_args(&args, true).expect_err("one mode at a time");
        assert!(err.contains("--batch and --realtime"), "{err}");
        args.batch = false;
        assert!(
            validate_args(&args, true).is_ok(),
            "--realtime alone is fine"
        );
    }

    #[test]
    fn validate_args_rejects_batch_on_api_without_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().to_path_buf());
        args.batch = true;
        args.backend = ProjectBackend::Api;
        let err = validate_args(&args, false).expect_err("batch must require a key");
        assert!(err.contains("ANTHROPIC_API_KEY"), "{err}");
    }

    #[test]
    fn validate_args_accepts_batch_on_api_with_a_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().to_path_buf());
        args.batch = true;
        args.backend = ProjectBackend::Api;
        assert!(validate_args(&args, true).is_ok());
    }

    #[test]
    fn validate_args_accepts_a_healthy_cli_backend_request() {
        let dir = tempfile::tempdir().unwrap();
        let args = base_args(dir.path().to_path_buf(), dir.path().to_path_buf());
        assert!(validate_args(&args, false).is_ok());
    }

    /// Confidentiality: a blank or multi-line `--client` is refused before anything is read or
    /// spent, so a run never pays for an inspection whose export would then be refused.
    #[test]
    fn validate_args_rejects_a_blank_or_multi_line_client() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["", "   ", "Example\nClient", "\u{2014}"] {
            let mut args = base_args(dir.path().to_path_buf(), dir.path().to_path_buf());
            args.client = bad.to_string();
            let err = validate_args(&args, false).expect_err("a bad --client is refused");
            assert!(err.starts_with("--client: "), "{err}");
        }
    }

    // ── the shared key resolver (the app-saved key is the key the CLI uses) ───────────

    fn memory_store_with(key: Option<&str>) -> camerata_server::credentials::MemoryCredentialStore {
        use camerata_server::credentials::CredentialStore;
        let store = camerata_server::credentials::MemoryCredentialStore::new();
        if let Some(k) = key {
            store
                .set(camerata_server::credentials::ANTHROPIC_API_KEY, k)
                .unwrap();
        }
        store
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn a_key_saved_in_the_app_store_satisfies_the_inspect_gate_with_no_env() {
        let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        let store = memory_store_with(Some("sk-ant-saved-in-app"));
        assert!(api_key_present(&store));
        require_api_key_for_client_inspection(ProjectBackend::Api, api_key_present(&store))
            .expect("a key in the store must pass the client-inspection gate with env unset");
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn an_empty_or_blank_store_and_no_env_fails_the_inspect_gate_naming_both_fixes() {
        let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        for store in [memory_store_with(None), memory_store_with(Some("  "))] {
            assert!(!api_key_present(&store));
            let err =
                require_api_key_for_client_inspection(ProjectBackend::Api, api_key_present(&store))
                    .expect_err("no key anywhere must fail");
            let text = err.to_string();
            assert!(text.contains("in the app"), "{text}");
            assert!(text.contains("ANTHROPIC_API_KEY"), "{text}");
            assert!(
                !text.contains('\u{2014}'),
                "no em-dash in user-facing text: {text}"
            );
        }
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn the_env_var_is_only_the_fallback_for_the_inspect_gate() {
        let _env = camerata_test_env::EnvGuard::set("ANTHROPIC_API_KEY", "sk-ant-env-only");
        assert!(api_key_present(&memory_store_with(None)));
    }

    /// `run_inspect_with_store` is the production path with the store injected: it must gate on
    /// the STORE's key (no env), failing with the key message when absent and getting past the
    /// key check (to argument validation) when a key was saved in the app.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn run_inspect_with_store_uses_the_store_key_not_env() {
        let _env = camerata_test_env::EnvGuard::remove("ANTHROPIC_API_KEY");
        // The API is a local address that refuses every call at once, naming it (#887).
        let _dead_api = camerata_server::api_base::DeadApiGuard::set();
        let dir = tempfile::tempdir().unwrap();
        // A --repo that does not exist: validation fails AFTER the key check passes.
        let mut args = base_args(dir.path().join("nope"), dir.path().to_path_buf());
        args.backend = ProjectBackend::Api;

        let err = run_inspect_with_store(args.clone(), &memory_store_with(None))
            .await
            .expect_err("no key must fail");
        assert!(
            err.to_string().contains("no API key is configured"),
            "{err}"
        );

        let err = run_inspect_with_store(args, &memory_store_with(Some("sk-ant-saved")))
            .await
            .expect_err("the bogus --repo must still fail");
        let text = err.to_string();
        assert!(
            text.contains("--repo"),
            "a store key must get past the key gate to argument validation: {text}"
        );
    }

    // ── require_api_key_for_client_inspection ────────────────────────────────────────

    #[test]
    fn api_without_a_key_fails_clearly_and_never_falls_back_to_cli() {
        let err = require_api_key_for_client_inspection(ProjectBackend::Api, false)
            .expect_err("api with no key must fail");
        let text = err.to_string();
        assert!(text.contains("Anthropic API key"), "{text}");
        assert!(
            text.contains("--backend cli"),
            "names the explicit escape: {text}"
        );
    }

    #[test]
    fn api_with_a_key_and_an_explicit_cli_choice_both_pass() {
        assert!(require_api_key_for_client_inspection(ProjectBackend::Api, true).is_ok());
        assert!(require_api_key_for_client_inspection(ProjectBackend::Cli, false).is_ok());
        assert!(require_api_key_for_client_inspection(ProjectBackend::Cli, true).is_ok());
    }

    // ── curated_rule_selection ───────────────────────────────────────────────────────

    fn opt(id: &str, directive: &str) -> camerata_server::onboard::RuleOptionView {
        camerata_server::onboard::RuleOptionView {
            id: id.to_string(),
            label: id.to_string(),
            directive: directive.to_string(),
            why: String::new(),
            violates: false,
        }
    }

    fn proposed(id: &str, is_auto_recommended: bool) -> ProposedRule {
        ProposedRule {
            id: id.to_string(),
            title: format!("Title for {id}"),
            kind: "review".to_string(),
            enforcement: "structured".to_string(),
            options: Vec::new(),
            default_option: None,
            verification: "grounded".to_string(),
            sources: Vec::new(),
            decision_question: None,
            decision_why: None,
            scope: "repo-local".to_string(),
            domain: "architecture".to_string(),
            enforcement_point: "content".to_string(),
            repos: Vec::new(),
            placement: "content".to_string(),
            finding_count: 0,
            recommended: is_auto_recommended,
            is_auto_recommended,
        }
    }

    #[test]
    fn curated_rule_selection_keeps_only_auto_recommended_rules() {
        let proposed_rules = vec![proposed("RULE-A", true), proposed("RULE-B", false)];
        let selected = curated_rule_selection(&proposed_rules);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].id, "RULE-A");
    }

    #[test]
    fn curated_rule_selection_uses_the_default_options_directive() {
        let mut rule = proposed("RULE-A", true);
        rule.options = vec![opt("a", "Do it the A way"), opt("b", "Do it the B way")];
        rule.default_option = Some("b".to_string());
        let selected = curated_rule_selection(&[rule]);
        assert_eq!(selected[0].directive, "Do it the B way");
    }

    #[test]
    fn curated_rule_selection_falls_back_to_the_title_with_no_options() {
        let rule = proposed("RULE-A", true);
        let selected = curated_rule_selection(&[rule]);
        assert_eq!(selected[0].directive, "Title for RULE-A");
    }

    #[test]
    fn curated_rule_selection_falls_back_to_the_title_when_default_option_is_unresolvable() {
        let mut rule = proposed("RULE-A", true);
        rule.options = vec![opt("a", "Do it the A way")];
        rule.default_option = Some("missing-id".to_string());
        let selected = curated_rule_selection(&[rule]);
        assert_eq!(selected[0].directive, "Title for RULE-A");
    }

    // ── format_usage_report / format_outcome_report ─────────────────────────────────

    fn synthetic_usage() -> ActualUsage {
        ActualUsage {
            input_tokens: 123_456,
            output_tokens: 7_890,
            cost_usd: 2.5,
            calls: 4,
            cost_complete: true,
            cache_read_input_tokens: 50_000,
            cache_creation_input_tokens: 1_000,
            resumed_cost_usd: 0.0,
        }
    }

    #[test]
    fn format_usage_report_shows_input_output_cache_and_cost() {
        let usage = synthetic_usage();
        let text = format_usage_report(Some(&usage), false);
        assert!(text.contains("input: 123456"), "{text}");
        assert!(text.contains("output: 7890"), "{text}");
        assert!(text.contains("cache read: 50000"), "{text}");
        assert!(text.contains("cache write: 1000"), "{text}");
        assert!(text.contains("calls: 4"), "{text}");
        assert!(text.contains("$2.5000"), "{text}");
        assert!(text.contains("mode: real-time"), "{text}");
    }

    #[test]
    fn format_usage_report_labels_batch_mode() {
        let usage = synthetic_usage();
        let text = format_usage_report(Some(&usage), true);
        assert!(text.to_lowercase().contains("batch"), "{text}");
    }

    #[test]
    fn format_usage_report_flags_a_partial_cost_total() {
        let mut usage = synthetic_usage();
        usage.cost_complete = false;
        let text = format_usage_report(Some(&usage), false);
        assert!(text.contains("PARTIAL"), "{text}");
    }

    #[test]
    fn format_usage_report_handles_no_ai_review_having_run() {
        let text = format_usage_report(None, false);
        assert!(text.contains("none recorded"), "{text}");
    }

    /// W20 (second half) — Camerata's bookkeeping never lands in the client's repository.
    ///
    /// The first half stopped the engine READING its own cache back as source, which is what
    /// put 174,236 characters of prior output into a hearth audit prompt. This is the half
    /// that stops it being written there at all, so a client running an audit does not find
    /// two unexplained vendor-named files in their `git status` afterwards.
    ///
    /// The state dir is process environment (`CAMERATA_STATE_DIR`, `HOME`, `XDG_DATA_HOME`),
    /// and the `redaction_tests` in this same binary mutate `HOME`. The test therefore takes the
    /// workspace `process_env` key and pins the state dir with an `EnvGuard`, so the three
    /// `state_dir::dir()` reads below can never straddle another test's mutation (it flaked
    /// once in a full run, ~5% of isolated loops, before this).
    #[test]
    #[serial_test::serial(process_env)]
    fn bookkeeping_is_never_written_into_the_scanned_repo() {
        let state = tempfile::tempdir().expect("state dir");
        let _state = camerata_test_env::EnvGuard::set(
            camerata_server::scan_cache::state_dir::STATE_DIR_ENV,
            state.path(),
        );
        let repo = PathBuf::from("/Users/auditor/clients/acme-platform");
        for path in [manifest_cache_path(&repo), ledger_path(&repo)] {
            assert!(
                !path.starts_with(&repo),
                "{} is inside the scanned repo; that is the defect this test exists for",
                path.display()
            );
            assert!(
                path.starts_with(camerata_state_dir()),
                "{} should live under the per-user state dir",
                path.display()
            );
        }
        // The two must not collide, or the ledger overwrites the cache.
        assert_ne!(manifest_cache_path(&repo), ledger_path(&repo));
    }

    /// The key must be stable across runs (or every scan is a cold scan) and distinct per
    /// repo (or two clients share one cache, which would be a confidentiality problem as
    /// well as a correctness one).
    #[test]
    fn repo_state_key_is_stable_distinct_and_filesystem_safe() {
        let a = PathBuf::from("/Users/auditor/clients/acme-platform");
        let b = PathBuf::from("/Users/auditor/clients/other-client");

        assert_eq!(repo_state_key(&a), repo_state_key(&a), "must be stable");
        assert_ne!(
            repo_state_key(&a),
            repo_state_key(&b),
            "two repos must never share a cache key"
        );

        // Same basename, different parents, must still differ — the hash covers the full
        // absolute path precisely so two clients' `web` directories do not collide.
        assert_ne!(
            repo_state_key(Path::new("/clients/one/web")),
            repo_state_key(Path::new("/clients/two/web")),
        );

        let key = repo_state_key(&a);
        assert!(
            key.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
            "key `{key}` must be filesystem-safe"
        );
        assert!(
            key.contains("acme-platform"),
            "key `{key}` should stay human-readable so an operator can tell which cache is which"
        );
    }

    #[test]
    fn format_outcome_report_names_the_export_path_and_backend() {
        let outcome = InspectOutcome {
            run_id: None,
            export_path: PathBuf::from("/tmp/out.zip"),
            export_zip_bytes: 4096,
            backend: ProjectBackend::Api,
            batch: false,
            actual_usage: Some(synthetic_usage()),
            findings_count: 3,
            ledger_summary: "== PIPELINE STAGES ==\n  (no stages recorded this scan)".to_string(),
            ledger_path: PathBuf::from("/tmp/state/out-deadbeef.ledger.json"),
            release_gate: "release gate: passed (6 checks)".to_string(),
            stage_telemetry: None,
            preflight: None,
            efficiency: camerata_server::efficiency::EfficiencyConfig::default(),
            cost_cap: None,
            outage: None,
            incomplete_reasons: Vec::new(),
            failure_lines: Vec::new(),
            run_notes: Vec::new(),
        };
        let text = format_outcome_report(&outcome);
        assert!(text.contains("/tmp/out.zip"), "{text}");
        assert!(text.contains("4096"), "{text}");
        assert!(text.contains("backend: api"), "{text}");
        assert!(text.contains("findings: 3"), "{text}");
        assert!(
            text.contains("PIPELINE STAGES"),
            "the ledger summary must be appended to the final report block: {text}"
        );
        assert!(
            !text.contains("STAGE TELEMETRY"),
            "a scan that made no model call has no telemetry table: {text}"
        );
    }

    /// A note the saved run carries (a model call made with no prompt seed in scope, which a
    /// resume cannot replay) is in the summary the operator reads, not in run.json alone; a run
    /// with no notes prints no such block.
    #[test]
    fn format_outcome_report_prints_the_runs_notes() {
        let mut outcome = InspectOutcome {
            run_id: Some("run-1".to_string()),
            export_path: PathBuf::from("/tmp/out.zip"),
            export_zip_bytes: 1,
            backend: ProjectBackend::Cli,
            batch: false,
            actual_usage: None,
            findings_count: 0,
            ledger_summary: String::new(),
            ledger_path: PathBuf::from("/tmp/l.json"),
            release_gate: "release gate: passed (6 checks)".to_string(),
            stage_telemetry: None,
            preflight: None,
            efficiency: camerata_server::efficiency::EfficiencyConfig::default(),
            cost_cap: None,
            outage: None,
            incomplete_reasons: Vec::new(),
            failure_lines: Vec::new(),
            run_notes: Vec::new(),
        };
        let text = format_outcome_report(&outcome);
        assert!(!text.contains("run note"), "{text}");
        outcome.run_notes = vec![
            "a model call was made with no prompt seed in scope".to_string(),
            "second".to_string(),
        ];
        let text = format_outcome_report(&outcome);
        assert!(
            text.contains("run note: a model call was made with no prompt seed in scope"),
            "{text}"
        );
        assert!(text.contains("run note: second"), "{text}");
    }

    /// Rank 1: the per-stage cost table closes the operator's output, so the next sweep can read
    /// where the money went without hand-summing a log.
    #[test]
    fn format_outcome_report_prints_the_per_stage_telemetry_table() {
        let meter = camerata_server::stage_telemetry::StageMeter::default();
        meter.record(
            camerata_server::stage_telemetry::Stage::ScanPass,
            &camerata_server::llm::LlmResponse {
                reported_model: None,
                cli_cost_usd: None,
                elapsed_ms: None,
                text: String::new(),
                model: "m".to_string(),
                backend: "api".to_string(),
                cost_usd: Some(2.0),
                input_tokens: Some(9_000),
                output_tokens: Some(700),
                cache_read_input_tokens: 4_000,
                cache_creation_input_tokens: 2_000,
                or_cache_discount: None,
                truncated: false,
            },
        );
        let outcome = InspectOutcome {
            run_id: None,
            export_path: PathBuf::from("/tmp/out.zip"),
            export_zip_bytes: 1,
            backend: ProjectBackend::Api,
            batch: false,
            actual_usage: Some(synthetic_usage()),
            findings_count: 0,
            ledger_summary: String::new(),
            ledger_path: PathBuf::from("/tmp/state/x.ledger.json"),
            release_gate: String::new(),
            stage_telemetry: Some(meter.snapshot(8_000)),
            preflight: None,
            efficiency: camerata_server::efficiency::EfficiencyConfig::default(),
            cost_cap: None,
            outage: None,
            incomplete_reasons: Vec::new(),
            failure_lines: Vec::new(),
            run_notes: Vec::new(),
        };
        let text = format_outcome_report(&outcome);
        assert!(text.contains("STAGE TELEMETRY"), "{text}");
        assert!(text.contains("$/1K lines"), "{text}");
        assert!(text.contains("counted lines: 8000"), "{text}");
    }

    // ── render_ledger_summary ────────────────────────────────────────────────────────

    /// A fully healthy ledger: one rule per family, all ran, a single cleanly-reconciled
    /// stage, no not-run rules, no failed passes. No `!!` marker anywhere — a clean scan must
    /// read as unambiguously clean.
    #[test]
    fn the_group_review_flags_become_the_runs_review_settings() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("out.zip"));
        // Unset: the design values, and the built-in group review model.
        let defaults = args.run_controls().unwrap();
        assert!((defaults.review.escalation_rate_per_kloc - 1.0).abs() < f32::EPSILON);
        assert_eq!(defaults.review.escalation_floor, 20);
        assert_eq!(defaults.group_review_model_for(), "claude-opus-5-5");
        assert_eq!(defaults.dup_check_model_for(), "claude-sonnet-5-5");
        args.dup_check_model = Some("claude-opus-5-5".to_string());
        assert_eq!(
            args.run_controls().unwrap().dup_check_model_for(),
            "claude-opus-5-5",
            "the flag wins"
        );
        args.dup_check_model = None;
        // The flags win.
        args.group_review_model = Some("claude-opus-5-5".to_string());
        args.escalation_rate = Some(0.5);
        args.escalation_floor = Some(7);
        let controls = args.run_controls().unwrap();
        assert!((controls.review.escalation_rate_per_kloc - 0.5).abs() < f32::EPSILON);
        assert_eq!(controls.review.escalation_floor, 7);
        assert_eq!(controls.group_review_model_for(), "claude-opus-5-5");
        // A blank model is no model.
        args.group_review_model = Some("  ".to_string());
        assert_eq!(
            args.run_controls().unwrap().group_review_model_for(),
            "claude-opus-5-5"
        );
    }

    #[test]
    fn a_bad_escalation_rate_is_refused_before_anything_is_read_or_spent() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("out.zip"));
        for bad in [-1.0_f32, f32::NAN, f32::INFINITY] {
            args.escalation_rate = Some(bad);
            let err = validate_args(&args, false).expect_err("a bad rate is refused");
            assert!(err.contains("--escalation-rate"), "{err}");
        }
        args.escalation_rate = Some(0.0);
        assert!(
            validate_args(&args, false).is_ok(),
            "zero leaves only the floor"
        );
    }

    #[test]
    fn the_client_lock_checks_the_group_review_model_like_every_other_model() {
        let dir = tempfile::tempdir().unwrap();
        let mut args = base_args(dir.path().to_path_buf(), dir.path().join("out.zip"));
        args.backend = ProjectBackend::Api;
        args.client_engagement = true;
        args.group_review_model = Some("vendor/other-model".to_string());
        let err = require_client_lock(&args).expect_err("a non-Anthropic stage 2 model is refused");
        assert!(err.contains("group review"), "{err}");
        args.group_review_model = Some("claude-opus-5-5".to_string());
        assert!(require_client_lock(&args).is_ok());
    }

    #[test]
    fn the_ledger_summary_states_the_escalation_sentence() {
        let mut ledger = ScanLedger::new();
        ledger.record_escalation(camerata_server::scan_ledger::EscalationBlock {
            budget: 20,
            escalated: 24,
            over_budget: 4,
            over_budget_by_reason: [("secret_exposure".to_string(), 4)].into_iter().collect(),
            ..Default::default()
        });
        let text = render_ledger_summary(&ledger, &[], false);
        assert!(
            text.contains(
                "Escalated 24 of a budget of 20 (4 over, all secret exposure at high or critical)"
            ),
            "{text}"
        );
        let none = render_ledger_summary(&ScanLedger::new(), &[], false);
        assert!(!none.contains("Escalated"), "{none}");
    }

    #[test]
    fn render_ledger_summary_clean_ledger_has_no_alarms() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            true,
            None,
            10,
            0,
        );
        ledger.record_rule(
            "",
            "ARCH-STRICT-LAYERING-1",
            RuleTier::Architectural,
            true,
            None,
            5,
            0,
        );
        ledger.record_rule(
            "",
            "SEC-NO-RAW-SQL-CONCAT-1",
            RuleTier::ExternalTool,
            true,
            None,
            8,
            0,
        );
        ledger.record_rule("", "AI-SITE-DEFECT-1", RuleTier::Semantic, true, None, 3, 1);
        ledger.record_stage("cross-family-merge", 1, 1, StageAccounting::default());

        let text = render_ledger_summary(&ledger, &[], false);

        assert!(text.contains("PIPELINE STAGES"), "{text}");
        assert!(text.contains("DETECTION FAMILIES"), "{text}");
        assert!(text.contains("NOT RUN (0)"), "{text}");
        assert!(text.contains("FAILED PASSES (0)"), "{text}");
        assert!(
            !text.contains("!!"),
            "a clean ledger must raise no alarm markers: {text}"
        );
    }

    /// req_w13: the `Unloaded` family's alarm polarity is INVERTED, and this is the one place
    /// in the summary where that is true.
    ///
    /// It is not an engine — it holds rules whose own corpus file would not parse — so an
    /// empty bucket means "the rule library loaded cleanly" and a non-empty one is the alarm.
    /// The generic "ZERO RULES RECORDED — this family never ran at all" line would otherwise
    /// fire on EVERY correct scan, which is the cries-wolf failure mode that gets a gate
    /// switched off (it did fire, on
    /// `render_ledger_summary_clean_ledger_has_no_alarms`, the moment the tier was added).
    #[test]
    fn req_w13_the_unloaded_family_alarms_on_a_broken_rule_file_not_on_an_empty_bucket() {
        // Empty bucket: a positive disclosure, no alarm.
        let mut clean = ScanLedger::new();
        clean.record_rule(
            "",
            "SEC-NO-RAW-SQL-CONCAT-1",
            RuleTier::Deterministic,
            true,
            None,
            4,
            0,
        );
        let clean_text = render_ledger_summary(&clean, &[], false);
        let clean_line = clean_text
            .lines()
            .find(|l| l.contains(RuleTier::Unloaded.family_label()))
            .expect("the family must always get its own line, never silent omission");
        assert!(
            !clean_line.contains("!!"),
            "an empty Unloaded bucket is the GOOD state: {clean_line}"
        );
        assert!(
            clean_line.contains("the rule library loaded cleanly"),
            "and it must say so positively rather than printing a bare zero: {clean_line}"
        );

        // A broken rule file: the alarm.
        let mut broken = clean.clone();
        broken.record_corpus_load_failure("SUPABASE-RLS-ENABLED-1");
        let broken_text = render_ledger_summary(&broken, &[], false);
        let broken_line = broken_text
            .lines()
            .find(|l| l.contains(RuleTier::Unloaded.family_label()))
            .expect("the family line must still be present");
        assert!(
            broken_line.contains("!!") && broken_line.contains("FAILED TO PARSE"),
            "a rule file that would not parse must raise the loud marker: {broken_line}"
        );
        // And the rule itself is named in NOT RUN, so a reader gets the id, not just a count.
        assert!(
            broken_text.contains("SUPABASE-RLS-ENABLED-1"),
            "the NOT RUN section must name it: {broken_text}"
        );
    }

    /// The core integrity check, surfaced to a human: a stage that lost a row with no recorded
    /// disposition must render with the loud `!!` marker, never blend into a normal-looking
    /// line.
    #[test]
    fn render_ledger_summary_flags_a_stage_with_unaccounted_rows() {
        let mut ledger = ScanLedger::new();
        ledger.record_stage("lossy-stage", 10, 8, StageAccounting::default()); // 2 vanish

        let text = render_ledger_summary(&ledger, &[], false);

        let stage_line = text
            .lines()
            .find(|l| l.contains("lossy-stage"))
            .expect("the lossy stage must have its own line");
        assert!(
            stage_line.contains("!!"),
            "a stage with unaccounted rows must carry a loud marker: {stage_line}"
        );
        assert!(stage_line.contains("unaccounted=2"), "{stage_line}");
    }

    /// The exact defect this feature exists to catch: an entire detection family (here,
    /// external-tool/taint) recorded ZERO rules this scan. It must be impossible to miss —
    /// flagged loudly, not silently absent from the output.
    #[test]
    fn render_ledger_summary_flags_a_family_with_zero_rules_recorded() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            true,
            None,
            10,
            0,
        );
        // No ExternalTool, Architectural, or Semantic rule recorded at all this scan.

        let text = render_ledger_summary(&ledger, &[], false);

        let family_line = text
            .lines()
            .find(|l| l.contains(RuleTier::ExternalTool.family_label()))
            .expect("every family must get its own line even with zero rules");
        assert!(
            family_line.contains("!!") && family_line.to_uppercase().contains("ZERO"),
            "a family with no recorded rules must be flagged loudly, not silently omitted: {family_line}"
        );
    }

    /// The flip side of the same defect: a family DID get ledger entries, but every single one
    /// is recorded as not-run (e.g. the commodity taint pass's rules were all corrected to
    /// `ran = false` after the tool failed to provision). `ran == 0` must be flagged exactly
    /// like zero rules recorded — the family never actually executed either way.
    #[test]
    fn render_ledger_summary_flags_a_family_whose_rules_all_failed_to_run() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "SEC-NO-RAW-SQL-CONCAT-1",
            RuleTier::ExternalTool,
            false,
            Some("commodity taint pass did not run: semgrep binary not found".to_string()),
            0,
            0,
        );

        let text = render_ledger_summary(&ledger, &[], false);

        let family_line = text
            .lines()
            .find(|l| l.contains(RuleTier::ExternalTool.family_label()))
            .expect("the external-tool family line must be present");
        assert!(
            family_line.contains("!!") && family_line.contains("ran=0"),
            "a family with rules recorded but none that ran must be flagged: {family_line}"
        );
    }

    /// Not-run rules (any reason) must render with their real reason text in the NOT RUN
    /// section, so a dark layer can never hide even when every stage happens to reconcile.
    #[test]
    fn render_ledger_summary_renders_not_run_reasons() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "ARCH-NO-PAN-STORAGE-1",
            RuleTier::Architectural,
            false,
            Some("declares mechanical enforcement but has no wired detector".to_string()),
            0,
            0,
        );
        ledger.record_rule(
            "",
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            false,
            Some("deterministic scan deselected for this run".to_string()),
            0,
            0,
        );

        let text = render_ledger_summary(&ledger, &[], false);

        assert!(text.contains("NOT RUN (2)"), "{text}");
        assert!(
            text.contains("ARCH-NO-PAN-STORAGE-1") && text.contains("no wired detector"),
            "{text}"
        );
        assert!(
            text.contains("SEC-NO-HARDCODED-SECRETS-1")
                && text.contains("deterministic scan deselected for this run"),
            "{text}"
        );
    }

    /// `FailedPass` disclosures must be printed plainly — repo, pass name, and the real reason
    /// text verbatim, never summarized away.
    #[test]
    fn render_ledger_summary_prints_failed_passes_plainly() {
        let ledger = ScanLedger::new();
        let failed_passes = vec![FailedPass {
            repo: "acme/widgets".to_string(),
            pass: "commodity taint pass".to_string(),
            reason: "SEC-NO-RAW-SQL-CONCAT-1: commodity taint pass did not run: semgrep absent"
                .to_string(),
            files_not_reviewed: 0,
            class: camerata_server::ai_audit::FailureClass::Content,
            files: Vec::new(),
            attempts: Vec::new(),
            scope_note: false,
        }];

        let text = render_ledger_summary(&ledger, &failed_passes, false);

        assert!(text.contains("FAILED PASSES (1)"), "{text}");
        assert!(text.contains("acme/widgets"), "{text}");
        assert!(text.contains("commodity taint pass"), "{text}");
        assert!(text.contains("semgrep absent"), "{text}");
    }

    /// What the model judged not a problem here is listed in the closing report with no failure
    /// present, and the section is absent when there is nothing to list.
    #[test]
    fn render_ledger_summary_lists_what_was_judged_not_a_problem_here() {
        let mut ledger = ScanLedger::new();
        assert!(!render_ledger_summary(&ledger, &[], false).contains("JUDGED NOT A PROBLEM HERE"));
        ledger.record_not_a_problem_notes(vec![
            "acme/w: piece-1: ARCH-X-1 at src/a.rs:2: The input is checked first.".to_string(),
        ]);
        let text = render_ledger_summary(&ledger, &[], false);
        assert!(text.contains("JUDGED NOT A PROBLEM HERE (1)"), "{text}");
        assert!(text.contains("The input is checked first."), "{text}");
    }

    /// What the batch runner told the operator about spend the ledger cannot count (a lost or
    /// orphaned batch) is printed in the summary, whether or not a spend limit was set.
    #[test]
    fn render_ledger_summary_prints_the_batch_runners_notes() {
        let mut ledger = ScanLedger::new();
        assert!(
            !render_ledger_summary(&ledger, &[], false).contains("BATCH RUNNER NOTES"),
            "a quiet run has no such section"
        );
        ledger.record_runner_notes(vec![
            "Batch msgbatch_x no longer exists at the provider.".to_string()
        ]);

        let text = render_ledger_summary(&ledger, &[], false);

        assert!(text.contains("BATCH RUNNER NOTES (1)"), "{text}");
        assert!(
            text.contains("Batch msgbatch_x no longer exists at the provider."),
            "{text}"
        );
    }

    /// Default (non-verbose) output must NOT list individual rules — only `--verbose` does.
    #[test]
    fn render_ledger_summary_default_omits_per_rule_detail() {
        let mut ledger = ScanLedger::new();
        ledger.record_rule(
            "",
            "SEC-NO-HARDCODED-SECRETS-1",
            RuleTier::Deterministic,
            true,
            None,
            10,
            0,
        );

        let concise = render_ledger_summary(&ledger, &[], false);
        assert!(!concise.contains("PER-RULE DETAIL"), "{concise}");

        let verbose = render_ledger_summary(&ledger, &[], true);
        assert!(verbose.contains("PER-RULE DETAIL"), "{verbose}");
        assert!(verbose.contains("SEC-NO-HARDCODED-SECRETS-1"), "{verbose}");
        assert!(verbose.contains("files_evaluated=10"), "{verbose}");
    }
    #[test]
    fn the_cli_version_check_runs_only_for_a_real_cli_run() {
        let missing = std::ffi::OsString::from("/nonexistent/claude");
        let check =
            |m: &[(String, String)]| camerata_server::claude_version::check_models(&missing, m);
        let models = vec![(
            "the group reviewer".to_string(),
            "claude-fable-5-2".to_string(),
        )];
        // A real cli run with an unreadable Claude Code is refused (fail closed).
        let why = cli_version_refusal(true, false, &models, check).expect("refused");
        assert!(why.contains("could not be read"), "{why}");
        // The api backend and a scripted model launch no program: nothing to check.
        assert!(cli_version_refusal(false, false, &models, check).is_none());
        assert!(cli_version_refusal(true, true, &models, check).is_none());
        // A run with no model that needs a minimum is not refused.
        let other = vec![("the scan".to_string(), "claude-opus-5-5".to_string())];
        assert!(cli_version_refusal(true, false, &other, check).is_none());
    }
}
