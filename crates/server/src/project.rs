//! The ProjectStore: the persistence adapter for the Project aggregate (ADR
//! project_container_and_rules_management). The pure DOMAIN TYPES and pure `&self`/`&mut self`
//! transitions now live in the framework-agnostic core (`camerata_app_core::project`,
//! `RUST-HEADLESS-CORE-1` + `RUST-PURE-STATE-TRANSITIONS-1`); they are re-exported below so every
//! `crate::project::X` call site is unchanged. This adapter owns the STORE — the `Arc<Mutex>` +
//! filesystem persistence — and drives the core transitions to compute the next state, then persists.
//!
//! The store is the persistence home for the NON-REPO rules (cross-repo / process): they span repos
//! or are account-level, so they cannot live in any single repo's `.camerata/` file — they live here,
//! and the engine's gates read them from here. Repo-local rules are additionally emitted into each
//! repo (see `arm`).

use std::sync::Mutex;

use serde::{Deserialize, Serialize};

// The Project aggregate + its pure domain types / transitions now live in the framework-agnostic
// core (RUST-HEADLESS-CORE-1); re-exported so `crate::project::{...}` call sites are unchanged. The
// `DEFAULT_MODEL` const was relocated to core alongside them (D2: the honest minimal seam — project
// only READS the const, never calls the LLM, so a trait would be vacuous); `crate::llm` re-exports
// it. The ProjectStore below (Arc<Mutex> + JSON persistence) stays in this adapter.
pub use camerata_app_core::project::{
    default_hierarchy_schema, default_max_iterations, default_model, default_operating_principles,
    default_routine_secs, default_watched_secs, export_ruleset, parse_ruleset, CustomRule,
    HierarchySchema, ImportOutcome, L3ReviewConfig, LimitsBefore, MemoryEntry, MemoryKind,
    MemoryStatus, ModelProfile, OperatingPrinciple, Project, ProjectBackend, ProjectImport,
    ProjectRuleset, ReviewOnError, ReviewSettings, ReviewTier, RuleSelection, StallThresholds,
    StepKind, StepModels, TypeRelation, WorkType, DEFAULT_MODEL,
};

use crate::model_tier::TierMap;
use camerata_checks::vcs_action::ProcessRuleConfig;

/// Project store + the active selection, persisted to a JSON file so projects
/// (their configs + pointers, NOT repo contents) survive across launches.
/// Clone-shareable.
#[derive(Clone, Default)]
pub struct ProjectStore {
    inner: std::sync::Arc<Mutex<State>>,
    /// Where the store persists. `None` = in-memory only (tests).
    path: Option<std::sync::Arc<std::path::PathBuf>>,
    /// The built-in model defaults a new project is seeded with and a first inspection locks
    /// (#1612). The built-in ones, unless a test changes them.
    defaults: std::sync::Arc<Mutex<crate::model_lock::InspectionDefaults>>,
}

/// The group review model a project seeded before Fable 5.2 became the default.
const PREVIOUS_STAGE2_DEFAULT_MODEL: &str = "claude-fable-5-1";

/// The model a saved Fable 5.1 group review pick moves to. It stays Fable 5.2 after the built-in
/// default became Opus 5.5: a saved project keeps its saved model family.
const MOVED_STAGE2_MODEL: &str = "claude-fable-5-2";

/// Which kinds of project list a repository (see [`ProjectStore::repo_listing`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RepoListing {
    /// A client engagement lists it.
    pub client: bool,
    /// A project that is not a client engagement lists it.
    pub internal: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    projects: Vec<Project>,
    active: Option<String>,
    counter: usize,
}

/// #565: a project saved before the backend setting existed has no `backend` key, which reads as
/// the CLI. A client engagement (what such a project is, unless it says otherwise) runs only on
/// the API, so on the CLI every run of it would be refused. Each such project gets
/// `"backend": "api"` before the file is read into projects; one that is not a client engagement
/// keeps the CLI, and a saved backend is never changed. Returns the names of the projects moved.
fn open_old_client_engagements_on_the_api(raw: &mut serde_json::Value) -> Vec<String> {
    let Some(projects) = raw.get_mut("projects").and_then(|p| p.as_array_mut()) else {
        return Vec::new();
    };
    let mut moved = Vec::new();
    for project in projects.iter_mut().filter_map(|p| p.as_object_mut()) {
        if project.contains_key("backend") {
            continue;
        }
        let client_engagement = project
            .get("client_engagement")
            .and_then(|v| v.as_bool())
            .unwrap_or_else(camerata_app_core::project::default_client_engagement);
        if client_engagement {
            project.insert("backend".to_string(), serde_json::json!("api"));
            moved.push(
                project
                    .get("name")
                    .and_then(|n| n.as_str())
                    .unwrap_or_default()
                    .to_string(),
            );
        }
    }
    moved
}

impl ProjectStore {
    /// An empty, NON-persisted store (tests / clean in-memory use).
    pub fn new() -> Self {
        Self::default()
    }

    /// Load the store from `path` (or start empty if it doesn't exist yet), and
    /// persist every change back to it. This is what the running app uses, so
    /// projects survive restarts.
    pub fn load_or_new(path: std::path::PathBuf) -> Self {
        let mut backend_moved = Vec::new();
        let mut state = std::fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|mut raw| {
                backend_moved = open_old_client_engagements_on_the_api(&mut raw);
                serde_json::from_value::<State>(raw).ok()
            })
            .unwrap_or_default();
        for name in &backend_moved {
            tracing::info!(
                "project {name}: saved before the backend setting existed; a client engagement \
                 runs only on the API, so it now opens on the API backend"
            );
        }
        for project in state
            .projects
            .iter()
            .filter(|p| p.review.finder_moved_to_agent)
        {
            tracing::info!(
                "project {}: saved before the finder setting existed, so it opens on the agent \
                 finder until a finder is picked",
                project.name
            );
        }
        let moved_backend = !backend_moved.is_empty();
        // A project that saved the previous default over-budget set (five reasons) loads the new
        // default (seven): say so once, and the run's ledger records the set in force.
        if camerata_api_types::project::take_over_budget_set_upgrade_notice() {
            tracing::warn!(
                "a project's saved over-budget reasons were the previous default and were \
                 upgraded to the current default (authorization bypass and injection added); \
                 each run's ledger records the set it used"
            );
        }
        // The group review model moved to Fable 5.2 everywhere: a project that stored Fable 5.1
        // (the previous seeded default) loads on 5.2, and the file is written back. A run that
        // already started keeps the model it recorded (see `run_store::ModelsRecord`).
        // #1612: only a project never inspected moves. No load step may rewrite the model of an
        // inspected project; its inspections' file beside this one is what says it was.
        let inspections = path.parent().map(|dir| dir.join("inspections"));
        let mut moved = false;
        for project in &mut state.projects {
            // A file set aside as damaged still means the project was inspected.
            let inspected = project.inspection_models.is_some()
                || inspections.as_ref().is_some_and(|dir| {
                    let stem = crate::inspections::file_stem(&project.id);
                    ["json", "json.corrupt"]
                        .iter()
                        .any(|ext| dir.join(format!("{stem}.{ext}")).exists())
                });
            if !inspected
                && project.review.group_review_model.trim() == PREVIOUS_STAGE2_DEFAULT_MODEL
            {
                project.review.group_review_model = MOVED_STAGE2_MODEL.to_string();
                tracing::info!(
                    "project {}: the group review model {PREVIOUS_STAGE2_DEFAULT_MODEL} moved to \
                     {MOVED_STAGE2_MODEL}; a run already started keeps the model it began on",
                    project.name,
                );
                moved = true;
            }
        }
        // ISOLATION (A7): validate the persisted active pointer. A dangling `active` id
        // (project deleted out-of-band, hand-edited file, partial write) would otherwise
        // make `active()` fall through to `projects.first()`, silently grounding the chat
        // on the wrong project. Reset to the first project (or None when empty).
        let active_is_valid = state
            .active
            .as_ref()
            .is_some_and(|id| state.projects.iter().any(|p| &p.id == id));
        if !active_is_valid {
            state.active = state.projects.first().map(|p| p.id.clone());
        }
        let store = Self {
            inner: std::sync::Arc::new(Mutex::new(state)),
            path: Some(std::sync::Arc::new(path)),
            defaults: Default::default(),
        };
        if moved || moved_backend {
            store.save();
        }
        store
    }

    /// Write the current state to disk (best-effort; a write failure does not break
    /// the running store).
    fn save(&self) {
        let Some(path) = &self.path else {
            return;
        };
        let Ok(state) = self.inner.lock() else {
            return;
        };
        if let Ok(json) = serde_json::to_string_pretty(&*state) {
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(path.as_path(), json);
        }
    }

    /// All projects.
    pub fn list(&self) -> Vec<Project> {
        self.inner
            .lock()
            .map(|s| s.projects.clone())
            .unwrap_or_default()
    }

    /// Which kinds of project list `repo` (already normalized, see
    /// `client_delivery::normalize_repo`)? `None` when the answer is unknown, and the caller
    /// fails closed: the store cannot be read, or a client engagement lists an entry that is not
    /// a plain `owner/repo` after normalizing (the entry might name `repo` in a form this check
    /// cannot read).
    pub fn repo_listing(&self, repo: &str) -> Option<RepoListing> {
        let s = self.inner.lock().ok()?;
        let mut listing = RepoListing::default();
        for p in &s.projects {
            for entry in &p.repos {
                let entry = crate::client_delivery::normalize_repo(entry);
                if camerata_api_types::uow::validate_repo_name(&entry).is_err() {
                    if p.client_engagement {
                        return None;
                    }
                    continue;
                }
                if entry == repo {
                    if p.client_engagement {
                        listing.client = true;
                    } else {
                        listing.internal = true;
                    }
                }
            }
        }
        Some(listing)
    }

    /// A store holding one internal project that lists `repos` (and nothing else): the shape a
    /// test needs for a write to an internal repository to pass the delivery guard (#785).
    #[cfg(test)]
    pub(crate) fn with_internal_repos_for_test(repos: &[&str]) -> Self {
        let store = Self::new();
        let p = store.create("Own project", Vec::new()).expect("create");
        store.update(&p.id, |p| {
            p.client_engagement = false;
            p.repos = repos.iter().map(|r| r.to_string()).collect();
        });
        store
    }

    /// Make every later read of this store fail: poison its lock, the way a panic inside a
    /// writer would. For the fail-closed tests (#785): the engagement lookup errors.
    #[cfg(test)]
    pub(crate) fn poison_for_test(&self) {
        let inner = self.inner.clone();
        let _ = std::thread::spawn(move || {
            let _guard = inner.lock().unwrap();
            panic!("poisoned on purpose by a test");
        })
        .join();
    }

    /// Whether the store can be read at all (its lock is not poisoned). A caller that found no
    /// active project uses it to tell "none" from "cannot tell" (#913).
    pub fn readable(&self) -> bool {
        self.inner.lock().is_ok()
    }

    /// Look up a project by id.
    pub fn get(&self, id: &str) -> Option<Project> {
        let s = self.inner.lock().ok()?;
        s.projects.iter().find(|p| p.id == id).cloned()
    }

    /// The active project (the first one if none is explicitly active).
    pub fn active(&self) -> Option<Project> {
        let s = self.inner.lock().ok()?;
        match &s.active {
            Some(id) => s.projects.iter().find(|p| &p.id == id).cloned(),
            None => s.projects.first().cloned(),
        }
    }

    /// Create a project and make it active.
    pub fn create(&self, name: &str, repos: Vec<String>) -> Option<Project> {
        let project = {
            let mut s = self.inner.lock().ok()?;
            s.counter += 1;
            let id = format!("proj-{}", s.counter);
            let built_in = self.inspection_defaults();
            let project = Project {
                id: id.clone(),
                name: name.to_string(),
                repos,
                ruleset: ProjectRuleset::default(),
                onboarded: Vec::new(),
                max_iterations: default_max_iterations(),
                tier_map: TierMap::default(),
                process_rule_config: ProcessRuleConfig::default(),
                step_models: StepModels {
                    audit: built_in.audit.clone(),
                    calibration: built_in.calibration.clone(),
                    ..StepModels::default()
                },
                stall_thresholds: StallThresholds::default(),
                limits: Default::default(),
                l3_review: L3ReviewConfig::default(),
                model_profile: ModelProfile::default(),
                vision_enabled: false,
                product_brief: String::new(),
                operating_principles: default_operating_principles(),
                memory: Vec::new(),
                hierarchy_schema: default_hierarchy_schema(),
                // A brand-new project runs on the metered Anthropic API; the operator opts
                // into the Claude Code subscription explicitly. Persisted projects keep
                // whatever backend they stored (a legacy file without the field stays `Cli`).
                backend: ProjectBackend::for_new_project(),
                // Set in the inspection setup; a new project has no client yet.
                client_name: String::new(),
                // Every new or imported project starts as a client engagement (see
                // `Project::client_engagement`); the operator turns it off for their own development.
                client_engagement: true,
                client_tooling_opt_in: false,
                dev_run_spend_limit_cents: None,
                scan_exclusions: Vec::new(),
                // Stage 2 has a default of its own too; a new project seeds it (A15).
                review: ReviewSettings {
                    group_review_model: built_in.group_review.clone(),
                    ..ReviewSettings::for_new_project()
                },
                inspection_models: None,
            };
            s.projects.push(project.clone());
            s.active = Some(id);
            project
        };
        self.save();
        Some(project)
    }

    /// Import a project from an external JSON export: give it a FRESH id (so it never
    /// collides with an existing one), make it active. Name / repos / ruleset come from
    /// the imported document.
    pub fn import(
        &self,
        name: &str,
        repos: Vec<String>,
        ruleset: ProjectRuleset,
    ) -> Option<Project> {
        Some(
            self.import_or_overwrite(
                name,
                ProjectImport {
                    repos,
                    ruleset,
                    max_iterations: default_max_iterations(),
                    ..Default::default()
                },
                false,
            )?
            .into_project(),
        )
    }

    /// Import (or overwrite) a project from an exported JSON document.
    ///
    /// The full TRANSFERABLE config travels in `import` (issue #111) — repos, ruleset,
    /// onboarded, plus tier_map / process_rule_config / step_models / stall_thresholds /
    /// l3_review / model_profile / vision_enabled / max_iterations. Per the config-vs-data
    /// ADR every `Project` field is config and must round-trip; only DATA (UoW, settings,
    /// drafts — separate stores) stays local.
    ///
    /// - No existing project with the same `name` → create a fresh id from `import`, make active.
    /// - Same `name` exists and `overwrite=false` → return `Conflict` (no mutation).
    /// - Same `name` exists and `overwrite=true` → replace the full config IN PLACE
    ///   (same id), make active.
    pub fn import_or_overwrite(
        &self,
        name: &str,
        import: ProjectImport,
        overwrite: bool,
    ) -> Option<ImportOutcome> {
        let outcome = {
            let mut s = self.inner.lock().ok()?;
            if let Some(existing) = s.projects.iter_mut().find(|p| p.name == name) {
                if !overwrite {
                    return Some(ImportOutcome::Conflict);
                }
                // What the project held before, read under this same lock (#877).
                let before = LimitsBefore {
                    max_iterations: existing.max_iterations,
                    limits: existing.limits.clone(),
                };
                // Overwrite in place — keep the same id, replace the full transferable config.
                existing.repos = import.repos;
                existing.ruleset = import.ruleset;
                existing.onboarded = import.onboarded;
                existing.max_iterations = import.max_iterations;
                // The travelling Run limits come from the file; this machine keeps its own
                // budgets and effort settings (#877).
                existing.limits = existing.limits.with_imported_run(&import.run_limits);
                existing.tier_map = import.tier_map;
                existing.process_rule_config = import.process_rule_config;
                // #1612: an inspected project keeps the models it is locked to; an import is
                // not a confirmed change of them.
                let locked = existing.inspection_models.is_some().then(|| {
                    let step = &existing.step_models;
                    (
                        step.audit.clone(),
                        step.calibration.clone(),
                        step.fix.clone(),
                    )
                });
                existing.step_models = import.step_models;
                if let Some((audit, calibration, fix)) = locked {
                    existing.step_models.audit = audit;
                    existing.step_models.calibration = calibration;
                    existing.step_models.fix = fix;
                }
                existing.stall_thresholds = import.stall_thresholds;
                existing.l3_review = import.l3_review;
                existing.model_profile = import.model_profile;
                existing.vision_enabled = import.vision_enabled;
                existing.product_brief = import.product_brief;
                existing.operating_principles = import.operating_principles;
                existing.memory = import.memory;
                // Seed the default ladder when the import omitted a schema (empty), but keep an
                // intentionally-provided non-empty imported schema untouched — resolve_effective
                // only substitutes when the schema is unusable.
                existing.hierarchy_schema = import.hierarchy_schema.resolve_effective();
                let updated = existing.clone();
                s.active = Some(updated.id.clone());
                ImportOutcome::Overwritten(updated, before)
            } else {
                s.counter += 1;
                let id = format!("proj-{}", s.counter);
                let project = Project {
                    id: id.clone(),
                    name: name.to_string(),
                    repos: import.repos,
                    ruleset: import.ruleset,
                    onboarded: import.onboarded,
                    max_iterations: import.max_iterations,
                    tier_map: import.tier_map,
                    process_rule_config: import.process_rule_config,
                    step_models: import.step_models,
                    stall_thresholds: import.stall_thresholds,
                    // The travelling Run limits come from the file (#877; the Loop guard as
                    // `max_iterations`). The budgets and the effort settings start at their
                    // defaults, like the development run spend limit.
                    limits: camerata_api_types::limits::SavedLimits::default()
                        .with_imported_run(&import.run_limits),
                    l3_review: import.l3_review,
                    model_profile: import.model_profile,
                    vision_enabled: import.vision_enabled,
                    product_brief: import.product_brief,
                    operating_principles: import.operating_principles,
                    memory: import.memory,
                    // Seed the default ladder when the import omitted a schema (empty), but keep
                    // an intentionally-provided non-empty imported schema untouched.
                    hierarchy_schema: import.hierarchy_schema.resolve_effective(),
                    // `backend` is deliberately NOT part of `ProjectImport` (not transferable):
                    // importing another project's export must never carry over a CLIENT
                    // project's `Api` backend choice by inheritance onto this machine. A
                    // freshly imported project always starts on the new-project default
                    // (`Api`), same as a brand-new project, until the operator explicitly sets it.
                    backend: ProjectBackend::for_new_project(),
                    // Not transferable either, for the same reason as `backend`: an imported
                    // export must never mark a new report as prepared for the source project's
                    // client. An overwrite (above) keeps the existing project's own name.
                    client_name: String::new(),
                    // Every new or imported project starts as a client engagement (see
                    // `Project::client_engagement`); the operator turns it off for their own development.
                    client_engagement: true,
                    client_tooling_opt_in: false,
                    dev_run_spend_limit_cents: None,
                    scan_exclusions: Vec::new(),
                    review: ReviewSettings::default(),
                    // The lock names this machine's inspections; an imported project has none.
                    inspection_models: None,
                };
                s.projects.push(project.clone());
                s.active = Some(id);
                ImportOutcome::Created(project)
            }
        };
        self.save();
        Some(outcome)
    }

    /// Delete a project by id. If it was the active one, the active pointer falls back
    /// to the first remaining project (or none). Returns true if one was removed.
    pub fn delete(&self, id: &str) -> bool {
        let ok = {
            let mut s = match self.inner.lock() {
                Ok(s) => s,
                Err(_) => return false,
            };
            let before = s.projects.len();
            s.projects.retain(|p| p.id != id);
            let removed = s.projects.len() != before;
            if removed && s.active.as_deref() == Some(id) {
                s.active = s.projects.first().map(|p| p.id.clone());
            }
            removed
        };
        if ok {
            self.save();
        }
        ok
    }

    /// Delete a project like [`Self::delete`] but write the file first: when the write fails
    /// nothing is removed and the error is returned. `Ok(false)` when there is no such project.
    pub fn delete_checked(&self, id: &str) -> std::io::Result<bool> {
        let mut s = self
            .inner
            .lock()
            .map_err(|_| std::io::Error::other("project store mutex poisoned"))?;
        if !s.projects.iter().any(|p| p.id == id) {
            return Ok(false);
        }
        let projects: Vec<Project> = s.projects.iter().filter(|p| p.id != id).cloned().collect();
        let active = if s.active.as_deref() == Some(id) {
            projects.first().map(|p| p.id.clone())
        } else {
            s.active.clone()
        };
        let next = State {
            projects,
            active,
            counter: s.counter,
        };
        if let Some(path) = &self.path {
            let json = serde_json::to_string_pretty(&next).map_err(std::io::Error::other)?;
            std::fs::write(path.as_path(), json)?;
        }
        *s = next;
        Ok(true)
    }

    /// Set the active project.
    pub fn set_active(&self, id: &str) -> bool {
        let ok = {
            let mut s = match self.inner.lock() {
                Ok(s) => s,
                Err(_) => return false,
            };
            if s.projects.iter().any(|p| p.id == id) {
                s.active = Some(id.to_string());
                true
            } else {
                false
            }
        };
        if ok {
            self.save();
        }
        ok
    }

    /// Set the model for a single [`StepKind`] on ONE project (by id), persisting the
    /// change. Mirrors the tier-map write path: it mutates ONLY the named project and
    /// saves. Per-project isolation is structural — the closure borrows just that one
    /// project's `&mut`, so a change to project A can never touch project B. Returns the
    /// updated project, or `None` when no project has that id.
    pub fn set_step_model(&self, id: &str, step: StepKind, model: String) -> Option<Project> {
        self.update(id, |p| p.set_model_for_step(step, model))
    }

    /// Set the review tree's settings (the escalation rate and floor, the over-budget reasons and
    /// the group reviewer's model) for ONE project by id. A rate that is not a finite number of
    /// zero or more is refused (`Err`), so a stored project never holds one the budget cannot
    /// use. Returns the updated project, or `None` when no project has that id.
    pub fn set_review_settings(
        &self,
        id: &str,
        settings: ReviewSettings,
    ) -> Option<Result<Project, String>> {
        if !settings.escalation_rate_per_kloc.is_finite() || settings.escalation_rate_per_kloc < 0.0
        {
            // The project must exist for the refusal to be about the rate.
            self.get(id)?;
            return Some(Err(format!(
                "the escalation rate must be zero or a positive number of escalations per \
                 1,000 lines (got {})",
                settings.escalation_rate_per_kloc
            )));
        }
        self.update(id, |p| p.review = settings).map(Ok)
    }

    /// Set the stall thresholds for a single project by id. Returns the updated project,
    /// or `None` when no project has that id.
    pub fn set_stall_thresholds(&self, id: &str, thresholds: StallThresholds) -> Option<Project> {
        self.update(id, |p| p.set_stall_thresholds(thresholds))
    }

    /// Set the L3 review configuration for a single project by id. Returns the updated
    /// project, or `None` when no project has that id.
    pub fn set_l3_review(&self, id: &str, config: L3ReviewConfig) -> Option<Project> {
        self.update(id, |p| p.set_l3_review(config))
    }

    /// Replace a project's work hierarchy schema (the design-page work-type graph). Returns the
    /// updated project, or `None` if no project has that id.
    pub fn set_hierarchy_schema(&self, id: &str, schema: HierarchySchema) -> Option<Project> {
        self.update(id, |p| p.hierarchy_schema = schema)
    }

    /// Set the per-project AI backend (`docs/design/2026-09-22_per-project-backend.md`) — the
    /// source of truth for every project-scoped model call (scan, alternative recommendation,
    /// rescan, governed dev loop). `Cli` runs on the Claude Code subscription (no key needed);
    /// `Api` runs on the Anthropic API and hard-blocks (never silently falls back to the CLI)
    /// when no key is configured. Returns the updated project, or `None` when no project has
    /// that id. Persisted to disk like every other per-project mutator.
    pub fn set_backend(&self, project_id: &str, backend: ProjectBackend) -> Option<Project> {
        self.update(project_id, |p| p.backend = backend)
    }

    /// Set whether a project is a client engagement and whether the operator opts in to running
    /// the client's own tooling for it (see `Project::client_engagement`). `None` when no project
    /// has that id.
    pub fn set_client_engagement(
        &self,
        project_id: &str,
        client_engagement: bool,
        client_tooling_opt_in: bool,
    ) -> Option<Project> {
        self.update(project_id, |p| {
            p.client_engagement = client_engagement;
            p.client_tooling_opt_in = client_tooling_opt_in;
        })
    }

    /// Set the most one governed dev run of the project may spend, in whole cents (`None`
    /// clears it). `None` when no project has that id; `Err` text when the amount is zero.
    /// Test-only: the console sets it as the Per-unit budget through the limits route (#673).
    #[cfg(test)]
    pub fn set_dev_run_spend_limit(
        &self,
        project_id: &str,
        limit_cents: Option<u64>,
    ) -> Result<Option<Project>, String> {
        if limit_cents == Some(0) {
            return Err("the dev run spend limit must be more than zero".to_string());
        }
        Ok(self.update(project_id, |p| p.dev_run_spend_limit_cents = limit_cents))
    }

    /// Replace the project's exclusion list (files excluded by agreement, one glob pattern each,
    /// matched against `<repo name>/<path within the repo>`). Blank lines and repeats are
    /// dropped. `Err` names the first pattern that is not a valid glob and nothing is saved;
    /// `Ok(None)` when no project has that id.
    pub fn set_scan_exclusions(
        &self,
        project_id: &str,
        patterns: &[String],
    ) -> Result<Option<Project>, String> {
        let patterns = crate::onboard::scope::normalize_patterns(patterns);
        crate::onboard::scope::validate_patterns(&patterns)?;
        if let Some(p) = self.get(project_id) {
            crate::onboard::scope::ScanScope::from_patterns(&patterns)?.check_names(&p.repos)?;
        }
        Ok(self.update(project_id, |p| p.scan_exclusions = patterns))
    }

    /// [`Self::set_scan_exclusions`] that writes only when the stored list is still `based_on`
    /// (the list the caller loaded), the comparison and the write made together inside `update`
    /// so nothing can slip in between. `Ok(Some(Err(current)))` = the list changed since; nothing
    /// is written.
    pub fn set_scan_exclusions_checked(
        &self,
        project_id: &str,
        based_on: &[String],
        patterns: &[String],
    ) -> Result<Option<Result<Project, Vec<String>>>, String> {
        let patterns = crate::onboard::scope::normalize_patterns(patterns);
        crate::onboard::scope::validate_patterns(&patterns)?;
        let loaded = crate::onboard::scope::normalize_patterns(based_on);
        if let Some(p) = self.get(project_id) {
            crate::onboard::scope::ScanScope::from_patterns(&patterns)?.check_names(&p.repos)?;
        }
        let mut conflict: Option<Vec<String>> = None;
        let updated = self.update(project_id, |p| {
            if p.scan_exclusions == loaded {
                p.scan_exclusions = patterns;
            } else {
                conflict = Some(p.scan_exclusions.clone());
            }
        });
        Ok(match (updated, conflict) {
            (None, _) => None,
            (Some(_), Some(current)) => Some(Err(current)),
            (Some(p), None) => Some(Ok(p)),
        })
    }

    /// Add one file, exactly, to the project's exclusion list: the pre-start check's "Exclude by
    /// agreement" for a file over the read limit. A file already on the list is not added twice.
    /// `Ok(None)` when no project has that id.
    pub fn add_scan_exclusion(
        &self,
        project_id: &str,
        repo: &str,
        path: &str,
    ) -> Result<Option<Project>, String> {
        if path.trim().is_empty() {
            return Err("name the file to exclude by agreement".to_string());
        }
        let Some(current) = self.get(project_id) else {
            return Ok(None);
        };
        if !current.repos.iter().any(|r| r == repo) {
            return Err(format!("{repo} is not a repo of this project"));
        }
        // Inside `update`, so two quick additions both land: the list is read and written under
        // one lock, never read here and written back later.
        let mut refused: Option<String> = None;
        let updated = self.update(project_id, |p| {
            let pattern = crate::onboard::scope::exact_pattern_in(&p.repos, repo, path);
            let mut patterns = p.scan_exclusions.clone();
            patterns.push(pattern);
            let patterns = crate::onboard::scope::normalize_patterns(&patterns);
            match crate::onboard::scope::validate_patterns(&patterns) {
                Ok(()) => p.scan_exclusions = patterns,
                Err(why) => refused = Some(why),
            }
        });
        match refused {
            Some(why) => Err(why),
            None => Ok(updated),
        }
    }

    /// Remove one pattern from the project's Excluded by agreement list, inside `update`.
    pub fn remove_scan_exclusion(&self, project_id: &str, pattern: &str) -> Option<Project> {
        self.update(project_id, |p| {
            p.scan_exclusions.retain(|x| x != pattern.trim())
        })
    }

    /// Write `chosen_option` onto `rule_id`'s selection for a single project by id — the
    /// `accept-alternatives` persistence step (see `Project::set_rule_chosen_option`).
    /// Returns `None` when no project has that id; `Some(true)` when a matching selection was
    /// found and updated; `Some(false)` when the project exists but `rule_id` is not part of
    /// its ruleset (a no-op, not an error).
    pub fn set_rule_chosen_option(
        &self,
        project_id: &str,
        rule_id: &str,
        chosen_option: &str,
    ) -> Option<bool> {
        let mut matched = false;
        self.update(project_id, |p| {
            matched = p.set_rule_chosen_option(rule_id, chosen_option);
        })?;
        Some(matched)
    }

    /// The built-in model defaults this store seeds a new project with.
    pub fn inspection_defaults(&self) -> crate::model_lock::InspectionDefaults {
        self.defaults.lock().map(|d| d.clone()).unwrap_or_default()
    }

    /// Change the built-in defaults, as a later release of the app would. Tests only.
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_inspection_defaults(&self, defaults: crate::model_lock::InspectionDefaults) {
        if let Ok(mut slot) = self.defaults.lock() {
            *slot = defaults;
        }
    }

    /// [`Self::update`] that saves before it commits and says so when the save fails: the
    /// project is then left exactly as it was, in memory too. `Ok(None)` when no project has
    /// that id. What the model lock (#1612) is written with.
    pub fn update_checked<F: FnOnce(&mut Project)>(
        &self,
        id: &str,
        f: F,
    ) -> std::io::Result<Option<Project>> {
        let mut s = self
            .inner
            .lock()
            .map_err(|_| std::io::Error::other("project store mutex poisoned"))?;
        let Some(at) = s.projects.iter().position(|p| p.id == id) else {
            return Ok(None);
        };
        let mut next = State {
            projects: s.projects.clone(),
            active: s.active.clone(),
            counter: s.counter,
        };
        let Some(project) = next.projects.get_mut(at) else {
            return Ok(None);
        };
        f(project);
        let updated = project.clone();
        if let Some(path) = &self.path {
            let json = serde_json::to_string_pretty(&next).map_err(std::io::Error::other)?;
            // Written beside the file and renamed over it, so a failed write never leaves a
            // partial project list.
            let beside = path.with_extension("json.tmp");
            std::fs::write(&beside, json)?;
            std::fs::rename(&beside, path.as_path())?;
        }
        *s = next;
        Ok(Some(updated))
    }

    /// Mutate a project in place by id, returning the updated copy.
    pub fn update<F: FnOnce(&mut Project)>(&self, id: &str, f: F) -> Option<Project> {
        let updated = {
            let mut s = self.inner.lock().ok()?;
            let p = s.projects.iter_mut().find(|p| p.id == id)?;
            f(p);
            p.clone()
        };
        self.save();
        Some(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(id: &str) -> RuleSelection {
        RuleSelection {
            rule_id: id.to_string(),
            chosen_option: None,
            repos: vec!["me/api".to_string()],
            ..Default::default()
        }
    }

    #[test]
    fn new_projects_default_to_one_iteration() {
        let store = ProjectStore::new();
        let p = store.create("A", vec![]).unwrap();
        assert_eq!(
            p.max_iterations, 1,
            "the shipped default is a single bounce"
        );
    }

    #[test]
    fn store_create_active_and_switch() {
        let store = ProjectStore::new();
        let a = store.create("A", vec!["me/api".into()]).unwrap();
        let b = store.create("B", vec!["me/web".into()]).unwrap();
        assert_eq!(store.list().len(), 2);
        // Newest created is active.
        assert_eq!(store.active().unwrap().id, b.id);
        assert!(store.set_active(&a.id));
        assert_eq!(store.active().unwrap().id, a.id);
        assert!(!store.set_active("nope"));
    }

    // ── import_or_overwrite ────────────────────────────────────────────────────

    fn ruleset_with(rule: &str) -> ProjectRuleset {
        ProjectRuleset {
            selections: vec![sel(rule)],
            ..Default::default()
        }
    }

    #[test]
    fn create_seeds_default_operating_principles_and_empty_brief() {
        let store = ProjectStore::new();
        let p = store.create("Acme", vec![]).unwrap();
        assert!(p.product_brief.is_empty(), "brief starts empty");
        assert!(
            !p.operating_principles.is_empty(),
            "a new project is seeded with the default operating principles"
        );
        assert!(
            p.operating_principles.iter().all(|x| x.enabled),
            "the shipped defaults are all enabled"
        );
        assert!(
            p.operating_principles
                .iter()
                .any(|x| x.id == "escalate-when-blocked"),
            "the escalate-when-blocked default is present"
        );
    }

    #[test]
    fn create_seeds_default_hierarchy_schema() {
        let store = ProjectStore::new();
        let p = store.create("Acme", vec![]).unwrap();
        let h = &p.hierarchy_schema;
        assert!(
            h.types.iter().any(|t| t.name == "Epic" && t.is_design_root),
            "a new project is seeded with the default ladder incl. Epic as a design root"
        );
        assert!(
            h.types.iter().any(|t| t.name == "Story"),
            "the default palette includes Story"
        );
        assert!(
            h.relations
                .iter()
                .any(|r| r.parent == "Feature" && r.child == "Defect"),
            "the default relations allow a Defect under a Feature (multiple child types per parent)"
        );
    }

    #[test]
    fn set_hierarchy_schema_replaces_and_persists() {
        let store = ProjectStore::new();
        let p = store.create("Acme", vec![]).unwrap();
        let custom = HierarchySchema {
            types: vec![WorkType {
                name: "Spike".to_string(),
                builtin: false,
                is_design_root: true,
            }],
            relations: vec![],
        };
        let updated = store.set_hierarchy_schema(&p.id, custom.clone()).unwrap();
        assert_eq!(
            updated.hierarchy_schema, custom,
            "the setter replaces the whole schema"
        );
        assert_eq!(
            store.get(&p.id).unwrap().hierarchy_schema,
            custom,
            "and the replacement is readable back off the store"
        );
    }

    #[test]
    fn import_round_trips_hierarchy_schema() {
        let store = ProjectStore::new();
        let custom = HierarchySchema {
            types: vec![WorkType {
                name: "Objective".to_string(),
                builtin: false,
                is_design_root: true,
            }],
            relations: vec![TypeRelation {
                parent: "Objective".to_string(),
                child: "KeyResult".to_string(),
            }],
        };
        let import = ProjectImport {
            hierarchy_schema: custom.clone(),
            ..Default::default()
        };
        let project = store
            .import_or_overwrite("Imported", import, false)
            .unwrap()
            .into_project();
        assert_eq!(
            project.hierarchy_schema, custom,
            "the schema travels through import (portable project-level field)"
        );
    }

    #[test]
    fn import_without_schema_seeds_the_default_ladder() {
        // The design-canvas "planner proposes zero children" bug: a project imported without a
        // schema used to get the EMPTY `HierarchySchema::default()`, which makes design-author
        // emit `ALLOWED_CHILD_TYPES: []`. It must now seed the default ladder instead.
        let store = ProjectStore::new();

        // (a) The `import()` convenience path (`..Default::default()` → empty schema).
        let project = store
            .import("Imported", vec![], ProjectRuleset::default())
            .expect("imported");
        assert!(
            project.hierarchy_schema.is_usable(),
            "imported project seeds a usable (non-empty) hierarchy schema",
        );
        assert_eq!(
            project.hierarchy_schema,
            default_hierarchy_schema(),
            "the seeded schema is the default ladder",
        );

        // (b) An explicit EMPTY schema on `import_or_overwrite` is also seeded (not clobbered
        //     when non-empty, but seeded when empty).
        let empty = store
            .import_or_overwrite(
                "Imported2",
                ProjectImport {
                    hierarchy_schema: HierarchySchema::default(),
                    ..Default::default()
                },
                false,
            )
            .unwrap()
            .into_project();
        assert_eq!(
            empty.hierarchy_schema,
            default_hierarchy_schema(),
            "an empty imported schema is seeded to the default ladder",
        );
    }

    #[test]
    fn import_round_trips_brief_and_principles() {
        let store = ProjectStore::new();
        let import = ProjectImport {
            product_brief: "An app for X; users care about Y; never compromise Z.".to_string(),
            operating_principles: vec![OperatingPrinciple {
                id: "custom-1".to_string(),
                text: "Ship the smallest correct thing.".to_string(),
                enabled: true,
            }],
            ..Default::default()
        };
        let p = match store.import_or_overwrite("Imported", import, false) {
            Some(ImportOutcome::Created(p)) => p,
            _ => panic!("expected a Created outcome"),
        };
        assert_eq!(
            p.product_brief,
            "An app for X; users care about Y; never compromise Z."
        );
        assert_eq!(
            p.operating_principles.len(),
            1,
            "imported custom principles replace the defaults, not append"
        );
        assert_eq!(p.operating_principles[0].id, "custom-1");
    }

    #[test]
    fn import_or_overwrite_creates_new_when_no_collision() {
        let store = ProjectStore::new();
        let outcome = store
            .import_or_overwrite(
                "Alpha",
                ProjectImport {
                    repos: vec!["me/api".into()],
                    ruleset: ruleset_with("R-1"),
                    max_iterations: default_max_iterations(),
                    ..Default::default()
                },
                false,
            )
            .unwrap();
        let project = match outcome {
            ImportOutcome::Created(p) => p,
            other => panic!("expected Created, got {other:?}"),
        };
        // Fresh id minted.
        assert!(project.id.starts_with("proj-"), "id was minted");
        // Made active.
        assert_eq!(store.active().unwrap().id, project.id);
        // Fields round-trip.
        assert_eq!(project.name, "Alpha");
        assert_eq!(project.repos, vec!["me/api".to_string()]);
        assert_eq!(project.ruleset.selections[0].rule_id, "R-1");
    }

    #[test]
    fn import_or_overwrite_returns_conflict_without_mutation() {
        let store = ProjectStore::new();
        // Seed a project named "Beta".
        let original = store.create("Beta", vec!["me/api".into()]).unwrap();
        // Attempt import with same name, overwrite=false.
        let outcome = store
            .import_or_overwrite(
                "Beta",
                ProjectImport {
                    repos: vec!["me/web".into()],
                    ruleset: ruleset_with("R-NEW"),
                    max_iterations: default_max_iterations(),
                    ..Default::default()
                },
                false,
            )
            .unwrap();
        assert!(
            matches!(outcome, ImportOutcome::Conflict),
            "expected Conflict"
        );
        // Store is unchanged — original project untouched.
        assert_eq!(store.list().len(), 1);
        let still_original = store.get(&original.id).unwrap();
        assert_eq!(still_original.repos, vec!["me/api".to_string()]);
        assert!(still_original.ruleset.selections.is_empty());
    }

    #[test]
    fn import_or_overwrite_overwrites_in_place_keeping_same_id() {
        let store = ProjectStore::new();
        let original = store.create("Gamma", vec!["me/old".into()]).unwrap();
        let original_id = original.id.clone();
        // Overwrite with new data.
        let outcome = store
            .import_or_overwrite(
                "Gamma",
                ProjectImport {
                    repos: vec!["me/new1".into(), "me/new2".into()],
                    ruleset: ruleset_with("R-REPLACED"),
                    onboarded: vec!["me/new1".into()],
                    max_iterations: default_max_iterations(),
                    ..Default::default()
                },
                true,
            )
            .unwrap();
        let overwritten = match outcome {
            ImportOutcome::Overwritten(p, _) => p,
            other => panic!("expected Overwritten, got {other:?}"),
        };
        // Same id preserved.
        assert_eq!(
            overwritten.id, original_id,
            "id must not change on overwrite"
        );
        // Repos/ruleset/onboarded replaced.
        assert_eq!(
            overwritten.repos,
            vec!["me/new1".to_string(), "me/new2".to_string()]
        );
        assert_eq!(overwritten.ruleset.selections[0].rule_id, "R-REPLACED");
        assert_eq!(overwritten.onboarded, vec!["me/new1".to_string()]);
        // Still active.
        assert_eq!(store.active().unwrap().id, original_id);
        // Store still has exactly one project.
        assert_eq!(store.list().len(), 1);
    }

    #[test]
    fn import_or_overwrite_onboarded_round_trips() {
        let store = ProjectStore::new();
        let onboarded = vec!["me/api".to_string(), "me/web".to_string()];
        let outcome = store
            .import_or_overwrite(
                "Delta",
                ProjectImport {
                    repos: vec!["me/api".into(), "me/web".into()],
                    onboarded: onboarded.clone(),
                    max_iterations: default_max_iterations(),
                    ..Default::default()
                },
                false,
            )
            .unwrap();
        let p = outcome.project().unwrap().clone();
        assert_eq!(
            p.onboarded, onboarded,
            "onboarded field round-trips through import"
        );
        // Verify it persists in the store too.
        assert_eq!(store.get(&p.id).unwrap().onboarded, onboarded);
    }

    // ── process-bucket round-trip (adopting a process option in the UI) ────────

    /// Regression guard for "adopting an option in the All rules table reflects in the
    /// Project Rules (Applied) table". The UI persists a picked option by POSTing a full
    /// ruleset (build_ruleset_json → import_project_ruleset → upsert_base_rules). This is
    /// the SERVER-ROUND-TRIP layer of that chain: a ruleset carrying a PROCESS selection
    /// with a chosen_option must persist and read back with the process bucket intact.
    ///
    /// Before the fix the UI dropped a not-yet-selected process rule on the way in, so
    /// nothing ever reached this bucket; this test locks the server end so the only place
    /// a regression can live is the UI transform (covered by the ui-crate test).
    #[test]
    fn adopting_process_option_persists_to_ruleset() {
        let store = ProjectStore::new();
        let p = store.create("Acme", vec!["me/api".into()]).unwrap();

        // Mirror what import_project_ruleset does with the body build_ruleset_json produces
        // when the user adopts PROCESS-BRANCH-NAMING-1 with option "b".
        let process_sel = RuleSelection {
            rule_id: "PROCESS-BRANCH-NAMING-1".to_string(),
            chosen_option: Some("b".to_string()),
            repos: vec!["me/api".to_string()],
            ..Default::default()
        };
        let updated = store
            .update(&p.id, |proj| {
                proj.upsert_base_rules(vec![], vec![], vec![process_sel.clone()]);
            })
            .expect("project exists");

        // The update return carries the new process bucket.
        assert_eq!(
            updated.ruleset.process.len(),
            1,
            "the process bucket has the adopted rule"
        );
        let got = &updated.ruleset.process[0];
        assert_eq!(got.rule_id, "PROCESS-BRANCH-NAMING-1");
        assert_eq!(
            got.chosen_option.as_deref(),
            Some("b"),
            "the chosen option persists on the process selection"
        );

        // And it reads back off the store (the GET path returns p.ruleset verbatim).
        let reread = store.get(&p.id).expect("project exists");
        assert_eq!(
            reread.ruleset.process.len(),
            1,
            "the adopted process rule survives a store read-back (GET path)"
        );
        assert_eq!(reread.ruleset.process[0].rule_id, "PROCESS-BRANCH-NAMING-1");
        assert_eq!(
            reread.ruleset.process[0].chosen_option.as_deref(),
            Some("b")
        );
    }

    // ── StepModels (per-project, per-step model config) ────────────────────────

    #[test]
    fn new_project_seeds_every_step_to_its_own_default() {
        // (a) A freshly created project carries each step's own default: DEFAULT_MODEL in every
        // step slot but calibration, which is stage 1 and has its own default (A13/A15).
        let store = ProjectStore::new();
        let p = store.create("SM", vec![]).unwrap();
        assert_eq!(p.step_models.audit, DEFAULT_MODEL);
        assert_eq!(
            p.step_models.calibration,
            camerata_api_types::project::STAGE1_DEFAULT_MODEL
        );
        assert_eq!(p.step_models.research_chat, DEFAULT_MODEL);
        assert_eq!(p.step_models.story_authoring, DEFAULT_MODEL);
        assert_eq!(p.step_models.decomposition, DEFAULT_MODEL);
        assert_eq!(p.step_models.escalation, DEFAULT_MODEL);
        assert_eq!(p.step_models.clarification, DEFAULT_MODEL);
        // The one exception: the fix step starts unset, so the `fix_on_haiku` switch decides.
        assert_eq!(p.model_for_step(StepKind::Fix), "");
        // model_for_step agrees with the field for every kind.
        assert_eq!(
            p.model_for_step(StepKind::Calibration),
            camerata_api_types::project::STAGE1_DEFAULT_MODEL
        );
        for step in [
            StepKind::Audit,
            StepKind::ResearchChat,
            StepKind::StoryAuthoring,
            StepKind::Decomposition,
            StepKind::Escalation,
            StepKind::Clarification,
        ] {
            assert_eq!(
                p.model_for_step(step),
                DEFAULT_MODEL,
                "new project defaults step {step:?} to DEFAULT_MODEL"
            );
        }
    }

    #[test]
    fn a_new_project_seeds_each_calibration_stage_with_its_own_default() {
        let store = ProjectStore::new();
        let p = store.create("Stages", vec![]).unwrap();
        // Stage 1 is the calibration step; stage 2 is the review settings' group review model.
        assert_eq!(p.step_models.calibration, "claude-opus-5-5");
        assert_eq!(p.review.group_review_model, "claude-opus-5-5");
        // The scan keeps its own default.
        assert_eq!(p.step_models.audit, DEFAULT_MODEL);
        // The rest of the review settings are the design values.
        assert_eq!(p.review.escalation_floor, 20);
        // A project that already stored explicit picks keeps them.
        let json = serde_json::json!({
            "id": "old", "name": "Old",
            "step_models": { "calibration": "claude-sonnet-5-5" },
        });
        let old: Project = serde_json::from_value(json).unwrap();
        assert_eq!(old.step_models.calibration, "claude-sonnet-5-5");
        assert_eq!(
            old.review.group_review_model, "",
            "unset: the run default applies"
        );
    }

    #[test]
    fn set_step_model_is_per_project_isolated() {
        // (c) THE CRITICAL ISOLATION TEST: setting a step model on project A must NOT leak
        // to project B. Each project owns its own StepModels.
        let store = ProjectStore::new();
        let a = store.create("A", vec![]).unwrap();
        let b = store.create("B", vec![]).unwrap();

        // Set A's audit model to a non-default id.
        let updated_a = store
            .set_step_model(&a.id, StepKind::Audit, "claude-opus-5".to_string())
            .unwrap();
        assert_eq!(updated_a.model_for_step(StepKind::Audit), "claude-opus-5");

        // A's audit model changed...
        assert_eq!(
            store.get(&a.id).unwrap().model_for_step(StepKind::Audit),
            "claude-opus-5",
            "project A's audit model was set"
        );
        // ...but B's audit model is STILL the default — the change did not leak.
        assert_eq!(
            store.get(&b.id).unwrap().model_for_step(StepKind::Audit),
            DEFAULT_MODEL,
            "project B's audit model must be untouched by A's change"
        );
        // And A's OTHER steps are untouched too (patch semantics, one step per call).
        assert_eq!(
            store
                .get(&a.id)
                .unwrap()
                .model_for_step(StepKind::Calibration),
            camerata_api_types::project::STAGE1_DEFAULT_MODEL,
            "setting A's audit model must not touch A's calibration model"
        );
    }

    #[test]
    fn set_step_model_persists_to_disk_and_survives_reload() {
        // (d) PERSISTENCE: set a step model, then reload the store from disk — the value
        // survives the serde round-trip through the on-disk JSON file.
        let dir = std::env::temp_dir().join(format!(
            "camerata-stepmodels-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("projects.json");

        let id = {
            let store = ProjectStore::load_or_new(path.clone());
            let p = store.create("Persisted", vec![]).unwrap();
            store
                .set_step_model(
                    &p.id,
                    StepKind::Escalation,
                    "claude-haiku-4-5-20251001".to_string(),
                )
                .unwrap();
            p.id
        };

        // Fresh store from the SAME file: the change must have been written through.
        let reloaded = ProjectStore::load_or_new(path.clone());
        let p = reloaded.get(&id).expect("project survived reload");
        assert_eq!(
            p.model_for_step(StepKind::Escalation),
            "claude-haiku-4-5-20251001",
            "the step model survived persistence + reload"
        );
        // Untouched steps reloaded at the default.
        assert_eq!(p.model_for_step(StepKind::Audit), DEFAULT_MODEL);

        // Cleanup (best-effort).
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn review_settings_are_per_project_persist_and_refuse_a_bad_rate() {
        let dir = std::env::temp_dir().join(format!(
            "camerata-review-settings-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("projects.json");
        let (a_id, b_id) = {
            let store = ProjectStore::load_or_new(path.clone());
            let a = store.create("A", vec![]).unwrap();
            let b = store.create("B", vec![]).unwrap();
            // A new project carries the design values, and stage 2's own default model.
            let seeded = ReviewSettings {
                group_review_model: "claude-opus-5-5".to_string(),
                ..ReviewSettings::default()
            };
            assert_eq!(a.review, seeded);
            let set = ReviewSettings {
                escalation_rate_per_kloc: 0.5,
                escalation_floor: 7,
                group_review_model: "claude-fable-5-2".to_string(),
                ..ReviewSettings::default()
            };
            let updated = store
                .set_review_settings(&a.id, set.clone())
                .expect("the project exists")
                .expect("valid settings");
            assert_eq!(updated.review, set);
            // B is untouched.
            assert_eq!(store.get(&b.id).unwrap().review, seeded);
            // A bad rate is refused and changes nothing.
            for bad in [-1.0_f32, f32::NAN, f32::INFINITY] {
                let refused = store
                    .set_review_settings(
                        &a.id,
                        ReviewSettings {
                            escalation_rate_per_kloc: bad,
                            ..set.clone()
                        },
                    )
                    .expect("the project exists");
                assert!(refused.is_err(), "{bad} is refused");
            }
            assert_eq!(store.get(&a.id).unwrap().review, set);
            assert!(store.set_review_settings("no-such-id", set).is_none());
            (a.id, b.id)
        };
        // It survives a reload from the file.
        let reloaded = ProjectStore::load_or_new(path);
        let a = reloaded.get(&a_id).unwrap();
        assert_eq!(a.review.escalation_floor, 7);
        assert_eq!(a.review.group_review_model, "claude-fable-5-2");
        assert_eq!(
            reloaded.get(&b_id).unwrap().review.group_review_model,
            "claude-opus-5-5"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A project that stored Fable 5.1 as its group review model loads on Fable 5.2 (the
    /// built-in default moved, and 5.1 is not a pick anyone made on purpose now), and the file is
    /// written back so it says so. Any other stored model is the architect's own choice.
    #[test]
    fn a_stored_fable_5_1_group_review_model_loads_as_fable_5_2() {
        let dir = std::env::temp_dir().join(format!(
            "camerata-project-fable-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("projects.json");
        let (old_id, other_id) = {
            let store = ProjectStore::load_or_new(path.clone());
            let old = store.create("Old", vec![]).unwrap();
            let other = store.create("Other", vec![]).unwrap();
            for (id, model) in [
                (&old.id, "claude-fable-5-1"),
                (&other.id, "claude-opus-5-5"),
            ] {
                store
                    .set_review_settings(
                        id,
                        ReviewSettings {
                            group_review_model: model.to_string(),
                            ..ReviewSettings::default()
                        },
                    )
                    .expect("the project exists")
                    .expect("valid settings");
            }
            (old.id, other.id)
        };
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(
            on_disk.contains("claude-fable-5-1"),
            "the file starts on 5.1"
        );

        let reloaded = ProjectStore::load_or_new(path.clone());
        assert_eq!(
            reloaded.get(&old_id).unwrap().review.group_review_model,
            "claude-fable-5-2"
        );
        assert_eq!(
            reloaded.get(&other_id).unwrap().review.group_review_model,
            "claude-opus-5-5",
            "another pick is kept"
        );
        let on_disk = std::fs::read_to_string(&path).unwrap();
        assert!(
            !on_disk.contains("claude-fable-5-1"),
            "the move is saved back: {on_disk}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_project_defaults_backend_to_api() {
        // A freshly-created project runs on the metered Anthropic API (the compliant,
        // client-safe chain); the operator opts into the Claude Code subscription explicitly.
        let store = ProjectStore::new();
        let p = store.create("Fresh", vec![]).unwrap();
        assert_eq!(p.backend, ProjectBackend::Api);
    }

    #[test]
    fn set_backend_is_per_project_isolated() {
        // Mirrors set_step_model_is_per_project_isolated: flipping A's backend must not leak
        // to B.
        let store = ProjectStore::new();
        let a = store.create("A", vec![]).unwrap();
        let b = store.create("B", vec![]).unwrap();

        let updated_a = store.set_backend(&a.id, ProjectBackend::Cli).unwrap();
        assert_eq!(updated_a.backend, ProjectBackend::Cli);

        assert_eq!(
            store.get(&a.id).unwrap().backend,
            ProjectBackend::Cli,
            "project A was switched to Cli"
        );
        assert_eq!(
            store.get(&b.id).unwrap().backend,
            ProjectBackend::Api,
            "project B must be untouched by A's change"
        );

        // Switching it back to Api works too.
        let updated_a = store.set_backend(&a.id, ProjectBackend::Api).unwrap();
        assert_eq!(updated_a.backend, ProjectBackend::Api);
    }

    #[test]
    fn set_backend_returns_none_for_unknown_project() {
        let store = ProjectStore::new();
        assert!(store
            .set_backend("does-not-exist", ProjectBackend::Api)
            .is_none());
    }

    #[test]
    fn set_backend_persists_to_disk_and_survives_reload() {
        // Mirrors set_step_model_persists_to_disk_and_survives_reload.
        let dir = std::env::temp_dir().join(format!(
            "camerata-backend-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("projects.json");

        let id = {
            let store = ProjectStore::load_or_new(path.clone());
            let p = store.create("Persisted", vec![]).unwrap();
            // Cli is NOT the new-project default, so surviving a reload proves the stored
            // value is kept rather than re-defaulted.
            store.set_backend(&p.id, ProjectBackend::Cli).unwrap();
            p.id
        };

        // Fresh store from the SAME file: the change must have been written through.
        let reloaded = ProjectStore::load_or_new(path.clone());
        let p = reloaded.get(&id).expect("project survived reload");
        assert_eq!(
            p.backend,
            ProjectBackend::Cli,
            "backend survived persistence + reload"
        );

        // Cleanup (best-effort).
        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── set_rule_chosen_option (audit-integrated alternative recommendation) ──────────

    #[test]
    fn set_rule_chosen_option_persists_and_is_per_project_isolated() {
        let store = ProjectStore::new();
        let a = store.create("A", vec![]).unwrap();
        let b = store.create("B", vec![]).unwrap();
        store.update(&a.id, |p| {
            p.ruleset.selections.push(RuleSelection {
                rule_id: "RUST-DOMAIN-7".to_string(),
                ..Default::default()
            });
        });
        store.update(&b.id, |p| {
            p.ruleset.selections.push(RuleSelection {
                rule_id: "RUST-DOMAIN-7".to_string(),
                ..Default::default()
            });
        });

        let matched = store
            .set_rule_chosen_option(
                &a.id,
                "RUST-DOMAIN-7",
                "explicit-unitofwork-parameter-on-transactional-repository-methods",
            )
            .expect("project A exists");
        assert!(
            matched,
            "A's selection for this rule must be found and updated"
        );
        assert_eq!(
            store.get(&a.id).unwrap().ruleset.selections[0]
                .chosen_option
                .as_deref(),
            Some("explicit-unitofwork-parameter-on-transactional-repository-methods")
        );
        // B must be untouched.
        assert!(store.get(&b.id).unwrap().ruleset.selections[0]
            .chosen_option
            .is_none());
    }

    #[test]
    fn set_rule_chosen_option_returns_none_for_unknown_project() {
        let store = ProjectStore::new();
        assert!(store
            .set_rule_chosen_option("does-not-exist", "RUST-DOMAIN-7", "opt-x")
            .is_none());
    }

    #[test]
    fn set_rule_chosen_option_returns_some_false_for_a_rule_not_in_the_ruleset() {
        let store = ProjectStore::new();
        let p = store.create("A", vec![]).unwrap();
        assert_eq!(
            store.set_rule_chosen_option(&p.id, "NO-SUCH-RULE-1", "opt-x"),
            Some(false),
            "the project exists but the rule id is not part of its ruleset — a no-op, not an error"
        );
    }

    #[test]
    fn new_project_seeds_stall_thresholds_to_defaults() {
        let store = ProjectStore::new();
        let p = store.create("T", vec![]).unwrap();
        // Assert against the default fns so this is env-override tolerant. LIFECYCLE-6: the
        // routine (autonomous) default is the generous 30-min floor.
        assert_eq!(p.stall_thresholds.watched_secs, default_watched_secs());
        assert_eq!(p.stall_thresholds.routine_secs, default_routine_secs());
    }

    #[test]
    fn stall_threshold_ms_returns_correct_value_by_kind() {
        let store = ProjectStore::new();
        let p = store.create("T2", vec![]).unwrap();
        assert_eq!(
            p.stall_threshold_ms(false),
            u128::from(default_watched_secs()) * 1_000
        );
        assert_eq!(
            p.stall_threshold_ms(true),
            u128::from(default_routine_secs()) * 1_000
        );
    }

    #[test]
    fn set_stall_thresholds_is_per_project_isolated() {
        let store = ProjectStore::new();
        let a = store.create("A", vec![]).unwrap();
        let b = store.create("B", vec![]).unwrap();
        store
            .set_stall_thresholds(
                &a.id,
                StallThresholds {
                    watched_secs: 300,
                    routine_secs: 1800,
                },
            )
            .unwrap();
        let updated_a = store.get(&a.id).unwrap();
        let unchanged_b = store.get(&b.id).unwrap();
        assert_eq!(updated_a.stall_thresholds.watched_secs, 300);
        assert_eq!(
            unchanged_b.stall_thresholds.watched_secs, 120,
            "B must be untouched"
        );
    }
}

#[cfg(test)]
mod finder_setting_tests {
    use super::*;
    use camerata_api_types::project::ProjectFinder;

    /// Outside review Part 1 item 3: a new project runs the agent finder on Opus 5.5 for both the
    /// finder and the group review; one that saved Engine stays Engine. A project saved before the
    /// setting existed opens on the agent finder (#565).
    #[test]
    fn a_new_project_defaults_to_the_agent_finder_on_opus_5_5() {
        let store = ProjectStore::new();
        let p = store.create("Defaults", vec![]).unwrap();
        assert_eq!(p.review.finder, ProjectFinder::Agent);
        let controls = crate::cost_cap::RunControls {
            scope: Default::default(),
            review: p.review.clone(),
            finder: p.review.finder.into(),
            ..crate::cost_cap::RunControls::default()
        };
        assert_eq!(
            controls.finder,
            crate::ai_audit::agent_finder::FinderChoice::Agent
        );
        assert_eq!(controls.finder_model_for(), "claude-opus-5-5");
        assert_eq!(controls.group_review_model_for(), "claude-opus-5-5");
        assert_eq!(p.review.group_review_model, "claude-opus-5-5");
    }

    #[test]
    fn a_saved_project_keeps_its_saved_finder() {
        // Saved before the finder setting existed: the agent finder, with the note (#565).
        let legacy: Project =
            serde_json::from_value(serde_json::json!({ "id": "old", "name": "Old" })).unwrap();
        assert_eq!(legacy.review.finder, ProjectFinder::Agent);
        assert!(legacy.review.finder_moved_to_agent);
        // Saved with Engine chosen: stays Engine.
        let saved: Project = serde_json::from_value(serde_json::json!({
            "id": "e", "name": "E", "review": { "finder": "engine" },
        }))
        .unwrap();
        assert_eq!(saved.review.finder, ProjectFinder::Engine);
        // Saved with a review block that has no finder key: the agent finder too (#565).
        let partial: Project = serde_json::from_value(serde_json::json!({
            "id": "p", "name": "P", "review": { "escalation_floor": 7 },
        }))
        .unwrap();
        assert_eq!(partial.review.finder, ProjectFinder::Agent);
        assert!(partial.review.finder_moved_to_agent);
        assert_eq!(partial.review.escalation_floor, 7);
    }

    #[test]
    fn the_finder_setting_defaults_to_agent_and_survives_a_reload() {
        let dir = std::env::temp_dir().join(format!(
            "camerata-finder-setting-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("projects.json");
        let id = {
            let store = ProjectStore::load_or_new(path.clone());
            let p = store.create("A", vec![]).unwrap();
            assert_eq!(p.review.finder, ProjectFinder::Agent);
            let settings = ReviewSettings {
                finder: ProjectFinder::Engine,
                ..p.review
            };
            store.set_review_settings(&p.id, settings).unwrap().unwrap();
            p.id
        };
        let reloaded = ProjectStore::load_or_new(path);
        assert_eq!(
            reloaded.get(&id).unwrap().review.finder,
            ProjectFinder::Engine
        );
    }
}
