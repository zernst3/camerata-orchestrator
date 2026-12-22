//! The Project aggregate: the foundational data scope (ADR
//! project_container_and_rules_management). A project groups the repos in scope and
//! the full ruleset — per-repo base-rule selections, the cross-repo rules, the
//! process rules, and the architect's custom rules.
//!
//! This module owns the pure DOMAIN TYPES and the pure `&self`/`&mut self` transitions
//! (`RUST-HEADLESS-CORE-1` + `RUST-PURE-STATE-TRANSITIONS-1`). The STORE (`Arc<Mutex>` +
//! filesystem persistence) stays in the Axum adapter (`camerata-server`), which drives
//! these transitions to compute the next state and persists it.
//!
//! LLM seam (D2, const-relocation): `project` never CALLS the LLM — it only reads the
//! `DEFAULT_MODEL` string constant when seeding a project's per-step model slots. A trait
//! seam would be vacuous, so the honest minimal seam is to OWN the const here. The adapter's
//! `llm` module re-exports it (`pub use camerata_app_core::project::DEFAULT_MODEL`) so every
//! `crate::llm::DEFAULT_MODEL` call site keeps resolving.

use serde::{Deserialize, Serialize};

use camerata_checks::vcs_action::ProcessRuleConfig;
use camerata_fleet::tier::TierMap;

/// [`L3ReviewConfig`], [`StallThresholds`], and [`StepModels`] (plus the constants/serde-
/// default functions their `Default`/serde impls require: [`DEFAULT_MODEL`],
/// [`DEFAULT_ROUTINE_STALL_SECS`], [`default_model`], [`default_watched_secs`],
/// [`default_routine_secs`]) were relocated to `camerata_api_types::project` (Phase A of
/// the DTO extraction) — they are fully self-contained and carry no dependency on
/// `TierMap` / `ProcessRuleConfig`, unlike `Project` itself which stays here. Re-exported
/// so every existing `crate::project::X` / `camerata_app_core::project::X` call site
/// (including `llm`'s `pub use camerata_app_core::project::DEFAULT_MODEL`) keeps
/// resolving unchanged.
pub use camerata_api_types::project::{
    default_model, default_routine_secs, default_watched_secs, L3ReviewConfig, ProjectBackend,
    ReviewOnError, ReviewSettings, ReviewTier, StallThresholds, StepModels, DEFAULT_MODEL,
    DEFAULT_ROUTINE_STALL_SECS,
};

/// The NON-FLEET AI steps whose model is configured per-project on [`StepModels`].
///
/// Each variant maps 1:1 to a field on [`StepModels`] (see [`Project::model_for_step`])
/// and to exactly one (or one family of) `LlmRequest` call site(s). These are the steps
/// the governed development FLEET does NOT own — the fleet's per-stage models come from
/// the project's [`TierMap`] (`ORCH-MODEL-TIERING-1`), a separate axis. `StepKind` covers
/// everything else: the brownfield audit, the calibration pass, the research chat, story
/// authoring, decomposition, escalation translation, and clarification authoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepKind {
    /// The brownfield AI audit pass (the LLM scan of architectural / structured / prose
    /// rules, plus the deep-lens tier). UI-picked: an explicit request model overrides.
    Audit,
    /// The calibration pass (severity recalibration + confidence tagging) that runs after
    /// the audit. UI-picked: an explicit request model overrides.
    Calibration,
    /// The fix stage (one codebase-specific fix per finding, after calibration). UNSET by
    /// default (an empty model id): unset, the `fix_on_haiku` efficiency measure picks the model.
    Fix,
    /// The research / side-by-side chat completion. UI-picked: an explicit request model
    /// overrides.
    ResearchChat,
    /// Story authoring (the draft-UoW clarification chat → story redraft).
    StoryAuthoring,
    /// AI decomposition of a parent story into grounded child stories.
    Decomposition,
    /// Escalation answer translation (restating a human decision as a resume directive).
    Escalation,
    /// AI-suggested clarifying questions for a story.
    Clarification,
}

/// The project's model efficiency profile. Controls which models are assigned to each
/// entry point when "Apply profile" is invoked. `Balanced` is the serde default so
/// new and legacy projects both get sensible paid-subscription tiering out of the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModelProfile {
    /// Opus orchestrates; free OpenRouter models fill balanced/fast/steps; L3 free.
    /// Graceful fallback: if no free tool-use models exist in the registry, uses Balanced paid values.
    MaxEfficiency,
    /// Subscription-leaning: Opus/Sonnet/Haiku throughout; no free models; L3 off.
    #[default]
    Balanced,
    /// Opus/Sonnet throughout; L3 on with Sonnet; no free models.
    MaxQuality,
    /// No-op: user owns every entry; profile apply is a no-op.
    Custom,
}

/// An architect-authored rule (not from the corpus). Preserved across base-rule
/// upserts — camerata-ai's `CustomRule`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomRule {
    /// Short name (the emitted block is `### CUSTOM-{name}`).
    pub name: String,
    /// Free-text directive body.
    pub body: String,
    /// Legacy single-domain field (`*` = all). Superseded by `repos` below; kept for back-compat
    /// with projects saved before per-repo scoping and as the fallback in [`Self::applies_to_repo`].
    #[serde(default)]
    pub domain: String,
    /// The repos this custom rule applies to (the multiselect). Empty = all repos (the `*` case).
    #[serde(default)]
    pub repos: Vec<String>,
}

impl CustomRule {
    /// Whether this custom rule applies to `repo`. Prefers the explicit `repos` list; when it is
    /// empty, falls back to the legacy `domain` (`*`/empty = all, else an exact repo match).
    pub fn applies_to_repo(&self, repo: &str) -> bool {
        if !self.repos.is_empty() {
            return self.repos.iter().any(|r| r == repo);
        }
        let d = self.domain.trim();
        d.is_empty() || d == "*" || d == repo
    }
}

/// One selected BASE rule: which corpus/gate rule, the chosen alternative (if it
/// has options), and the repos it installs into.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuleSelection {
    /// The rule id.
    pub rule_id: String,
    /// The chosen alternative option id, when the rule has alternatives.
    #[serde(default)]
    pub chosen_option: Option<String>,
    /// The repos this rule installs into (its placement).
    #[serde(default)]
    pub repos: Vec<String>,
    /// The corpus content-hash baselined for this selection — the fingerprint of the
    /// corpus rule as it stood when the architect last ACCEPTED it: by applying the rule
    /// (every apply writes it against the then-current corpus), by saving it into a
    /// project, or by the rule-drift "Update this rule" action. Drift detection compares
    /// this against the current corpus hash: when it is `Some(h)` and `h` differs from the
    /// current hash, the rule has drifted upstream. `None` means "never baselined" (a
    /// selection that predates apply-time baselining, or a rule the corpus does not
    /// carry) and is treated as in-sync. Replacing the ruleset keeps an existing baseline
    /// (see `Project::upsert_base_rules`).
    /// Serde default keeps projects persisted before this field existed loading cleanly.
    #[serde(default)]
    pub applied_hash: Option<String>,
    /// The resolved directive text as it stood when this selection was last baselined.
    /// Carried alongside `applied_hash` so the rule-drift notice can render a real
    /// before/after diff (applied vs. current corpus directive) rather than just a hash.
    /// `None` when never baselined. Serde default for back-compat.
    #[serde(default)]
    pub applied_directive: Option<String>,
    /// The corpus rule's `version` as it stood when this selection was last baselined. Stored
    /// beside `applied_hash` so the drift notice can say "you adopted v2, the corpus is now
    /// v4" instead of only "something changed". `None` when never baselined, or baselined
    /// before rules carried a version. Serde default for back-compat.
    #[serde(default)]
    pub applied_version: Option<u32>,
}

impl RuleSelection {
    /// Whether this selection carries a rule-drift baseline.
    pub fn is_baselined(&self) -> bool {
        self.applied_hash.is_some()
    }

    /// Copy `prior`'s baseline onto this selection when this one has none and `prior` is the
    /// same decision: same rule and same chosen option. A different chosen option is a new
    /// decision the architect has not accepted yet, and the old directive/hash describe a
    /// different option, so it must not inherit. Returns whether a baseline was inherited.
    pub fn inherit_baseline_from(&mut self, prior: &RuleSelection) -> bool {
        if self.is_baselined()
            || !prior.is_baselined()
            || self.rule_id != prior.rule_id
            || self.chosen_option != prior.chosen_option
        {
            return false;
        }
        self.applied_hash = prior.applied_hash.clone();
        self.applied_directive = prior.applied_directive.clone();
        self.applied_version = prior.applied_version;
        true
    }
}

/// Carry the baselines of `existing` onto the unbaselined selections in `incoming`. When a
/// rule has several prior placements (repo-scoped selections), the one with the same repos
/// wins; otherwise the first same-decision prior does.
fn inherit_baselines(incoming: &mut [RuleSelection], existing: &[RuleSelection]) {
    for sel in incoming.iter_mut().filter(|s| !s.is_baselined()) {
        let same_placement = existing.iter().find(|e| e.repos == sel.repos);
        if let Some(prior) = same_placement {
            if sel.inherit_baseline_from(prior) {
                continue;
            }
        }
        for prior in existing {
            if sel.inherit_baseline_from(prior) {
                break;
            }
        }
    }
}

/// The prefix of the ids that switch on the gate between the parts of a system. Its checks kept
/// their own names when the rules about the same faults were merged into others.
pub const INTEGRATION_GATE_PREFIX: &str = "INTEGRATION-";

/// Turn each choice of a rule that was merged since into the rule that covers it now. The option
/// chosen and the text accepted belonged to the old rule, so they go; the rule runs wherever one of
/// the rules it replaces ran (no repo named means every repo).
fn selections_with_current_ids(saved: Vec<RuleSelection>) -> Vec<RuleSelection> {
    let mut out: Vec<RuleSelection> = Vec::new();
    let mut joined: Vec<String> = Vec::new();
    for mut sel in saved {
        let now = camerata_rules::merged_ids::current_id(&sel.rule_id).to_string();
        if now != sel.rule_id {
            sel = RuleSelection {
                rule_id: now.clone(),
                repos: sel.repos,
                ..Default::default()
            };
            joined.push(now.clone());
        }
        let same = out.iter_mut().find(|s| s.rule_id == now);
        match same {
            Some(first) if joined.contains(&now) => {
                // The choice made for the rule itself counts, wherever it stands in the list.
                if first.chosen_option.is_none() && first.applied_hash.is_none() {
                    first.chosen_option = sel.chosen_option;
                    first.applied_hash = sel.applied_hash;
                    first.applied_directive = sel.applied_directive;
                    first.applied_version = sel.applied_version;
                }
                add_repos(first, sel.repos);
            }
            _ => out.push(sel),
        }
    }
    out
}

/// Let `sel` apply to `more` repos as well. No repo named means every repo.
fn add_repos(sel: &mut RuleSelection, more: Vec<String>) {
    if sel.repos.is_empty() || more.is_empty() {
        sel.repos.clear();
    } else {
        let new: Vec<String> = more
            .into_iter()
            .filter(|r| !sel.repos.contains(r))
            .collect();
        sel.repos.extend(new);
    }
}

/// The base rules under their ids of today. The gate between the parts of a system is switched on
/// by ids that were merged; a choice of one of them also moves to `cross_repo`, which that gate
/// reads, because the rule that covers the fault now does not switch the gate on.
fn base_rules_with_current_ids(
    selections: Vec<RuleSelection>,
    mut cross_repo: Vec<RuleSelection>,
) -> (Vec<RuleSelection>, Vec<RuleSelection>) {
    for sel in selections
        .iter()
        .filter(|s| s.rule_id.starts_with(INTEGRATION_GATE_PREFIX))
    {
        match cross_repo.iter_mut().find(|s| s.rule_id == sel.rule_id) {
            Some(first) => add_repos(first, sel.repos.clone()),
            None => cross_repo.push(RuleSelection {
                rule_id: sel.rule_id.clone(),
                repos: sel.repos.clone(),
                ..Default::default()
            }),
        }
    }
    (selections_with_current_ids(selections), cross_repo)
}

/// A [`ProjectRuleset`] as it stands in a saved project, maybe with ids of rules merged since.
#[derive(Deserialize)]
struct SavedRuleset {
    #[serde(default)]
    selections: Vec<RuleSelection>,
    #[serde(default)]
    cross_repo: Vec<RuleSelection>,
    #[serde(default)]
    process: Vec<RuleSelection>,
    #[serde(default)]
    custom: Vec<CustomRule>,
}

impl From<SavedRuleset> for ProjectRuleset {
    fn from(saved: SavedRuleset) -> Self {
        let (selections, cross_repo) =
            base_rules_with_current_ids(saved.selections, saved.cross_repo);
        Self {
            selections,
            cross_repo,
            process: saved.process,
            custom: saved.custom,
        }
    }
}

/// The project's full ruleset — the single source of truth that emit upserts.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(from = "SavedRuleset")]
pub struct ProjectRuleset {
    /// Base (repo-local) rule selections with their bindings + chosen alternatives. A saved choice
    /// of a rule that was merged since is read as the rule that covers it now.
    pub selections: Vec<RuleSelection>,
    /// Cross-repo rule ids (API contracts) — project-level; the integration gate
    /// reads these.
    pub cross_repo: Vec<RuleSelection>,
    /// Process rule ids (commit/PR format) — project-level; the VCS-action gate
    /// reads these.
    pub process: Vec<RuleSelection>,
    /// Architect-authored custom rules — preserved across base upserts.
    pub custom: Vec<CustomRule>,
}

impl ProjectRuleset {
    /// The checks of the gate between the parts of a system that this project switched on, each
    /// once.
    pub fn integration_gate_rules(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for sel in self.selections.iter().chain(&self.cross_repo) {
            if sel.rule_id.starts_with(INTEGRATION_GATE_PREFIX) && !out.contains(&sel.rule_id) {
                out.push(sel.rule_id.clone());
            }
        }
        out
    }
}

/// One work-item TYPE in a project's hierarchy schema (e.g. `"Epic"`, `"Story"`, or a custom
/// `"Spike"`). GitHub has no native "Epic"; a type is just a freetext name that the GitHub adapter
/// maps to a `type:<name>` label. See the epic design page notes §3.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkType {
    /// The type name (e.g. `"Feature"`). Freetext; custom types use any non-empty string.
    pub name: String,
    /// Whether this came from the shipped default palette (vs. a user-added custom type).
    #[serde(default)]
    pub builtin: bool,
    /// Whether a design may be ROOTED at this type (be the top node of a design tree).
    #[serde(default)]
    pub is_design_root: bool,
}

/// One allowed parent→child nesting in a project's hierarchy schema: `child` may nest under
/// `parent`. The full set forms a DAG — a parent may allow several child types, and a child type
/// may be allowed under several parents.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TypeRelation {
    /// The parent type name.
    pub parent: String,
    /// The child type name allowed under `parent`.
    pub child: String,
}

/// A project's WORK HIERARCHY SCHEMA: the work-item types this project uses and the allowed
/// parent→child nesting rules between them. Saved on the [`Project`] and portable (travels with
/// export). It is effectively Camerata's own, per-project, relationship-aware alternative to GitHub
/// Issue Types (per-project not org-locked, freetext + custom types, and it encodes hierarchy
/// RELATIONS that Issue Types do not). See the epic design page notes §3.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub struct HierarchySchema {
    /// The work-item types available in this project (built-in palette + custom).
    #[serde(default)]
    pub types: Vec<WorkType>,
    /// The allowed parent→child nestings (a DAG over `types`).
    #[serde(default)]
    pub relations: Vec<TypeRelation>,
}

impl HierarchySchema {
    /// Whether this schema is usable for design-mode child proposal / validation: it needs at
    /// least one type AND one parent→child relation. An empty schema (no types or no relations)
    /// makes the design-author prompt emit `ALLOWED_CHILD_TYPES: []` and makes materialize
    /// validation reject every child — a bug source, not a valid configuration.
    pub fn is_usable(&self) -> bool {
        !self.types.is_empty() && !self.relations.is_empty()
    }

    /// Resolve the EFFECTIVE schema: this one if it is usable, otherwise the seeded default
    /// ladder ([`default_hierarchy_schema`]). Centralizes the "empty schema → default ladder"
    /// fallback so the design-author handler, the materialize handler, and any hierarchy read
    /// can't drift. Does NOT mutate/persist; it only chooses which schema to use in-flight.
    pub fn resolve_effective(self) -> HierarchySchema {
        if self.is_usable() {
            self
        } else {
            default_hierarchy_schema()
        }
    }
}

/// The seeded default hierarchy schema: the common Scrum/ADO ladder as a starting point the
/// architect can edit via the drag-and-drop builder. `Initiative` and `Epic` are design roots.
pub fn default_hierarchy_schema() -> HierarchySchema {
    fn ty(name: &str, is_design_root: bool) -> WorkType {
        WorkType {
            name: name.to_string(),
            builtin: true,
            is_design_root,
        }
    }
    fn rel(parent: &str, child: &str) -> TypeRelation {
        TypeRelation {
            parent: parent.to_string(),
            child: child.to_string(),
        }
    }
    HierarchySchema {
        types: vec![
            ty("Initiative", true),
            ty("Epic", true),
            ty("Feature", false),
            ty("Story", false),
            ty("Defect", false),
            ty("Task", false),
            ty("Bug", false),
        ],
        relations: vec![
            rel("Initiative", "Epic"),
            rel("Epic", "Feature"),
            rel("Feature", "Story"),
            rel("Feature", "Defect"),
            rel("Story", "Task"),
            rel("Story", "Bug"),
        ],
    }
}

/// One project.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Project {
    /// Stable project id.
    pub id: String,
    /// Human name.
    pub name: String,
    /// The repos in scope (`owner/repo`).
    #[serde(default)]
    pub repos: Vec<String>,
    /// The project's ruleset (the source of truth).
    #[serde(default)]
    pub ruleset: ProjectRuleset,
    /// Repos that have been ONBOARDED (`owner/repo`) — the governance ruleset has been applied
    /// to them. Per-repo so a multi-repo project can be partially onboarded; travels with the
    /// project's export. A repo NOT in this set is "not yet onboarded".
    #[serde(default)]
    pub onboarded: Vec<String>,
    /// Max developer→checker bounce-and-revise iterations a stage may take before the
    /// fleet stops the loop and raises the outstanding violations for human review
    /// (the loop guard, #29). Defaults to `1` (a dirty stage bounces exactly once),
    /// which keeps the historical behaviour. Adjustable from the Development Surface.
    #[serde(default = "default_max_iterations")]
    pub max_iterations: usize,
    /// Per-capability-band model mapping for the governed fleet (ORCH-MODEL-TIERING-1).
    ///
    /// Maps each `CapabilityBand` (`fast` / `balanced` / `strongest`) to a concrete
    /// model id. The fleet's task classifier maps each `PlanTask` to a band, and
    /// this map resolves the final model id per stage.
    ///
    /// Serde default fills in [`TierMap::default()`] for projects persisted before this
    /// field existed, so no migration is required. The default Claude tier map is:
    /// `fast=claude-haiku-5-5`, `balanced=claude-sonnet-5-5`,
    /// `strongest=claude-opus-5-5`.
    #[serde(default)]
    pub tier_map: TierMap,
    /// VCS-action gate configuration: per-rule enabled flags and tunables for the
    /// process rules that govern commit messages, PR titles, and branch names.
    ///
    /// Serde default fills in [`ProcessRuleConfig::default()`] for projects persisted
    /// before this field existed (back-compat, no migration required). The defaults
    /// match the previous hardcoded behaviour (conventional-commit + commit-doc
    /// enabled; ADO link + branch-naming opt-in).
    ///
    /// See `camerata_checks::vcs_action::{ProcessRuleConfig, build_rules}`.
    #[serde(default)]
    pub process_rule_config: ProcessRuleConfig,
    /// Per-step model configuration for every NON-FLEET AI step (audit, calibration,
    /// research chat, story authoring, decomposition, escalation, clarification).
    ///
    /// Serde default fills in [`StepModels::default()`] (every slot = [`DEFAULT_MODEL`])
    /// for projects persisted before this field existed — no migration required, and each
    /// individual field also `serde(default)`s so a partial blob still loads. Once a
    /// project exists this is the SOLE source for a step's model (no env/const fallback);
    /// the only remaining floor is the project-less edge. Mutated only via
    /// `ProjectStore::set_step_model`.
    #[serde(default)]
    pub step_models: StepModels,
    /// Per-project stall detection thresholds split by run context (watched = interactive,
    /// routine = autonomous/walk-away). Defaults to 120s watched / 1800s routine (the generous
    /// autonomous auto-cancel default, LIFECYCLE-6).
    #[serde(default)]
    pub stall_thresholds: StallThresholds,
    /// Every limit the console uses (#673), saved raw: read them through [`Project::limits`],
    /// which checks them. Absent from a project saved before limits existed (every limit at its
    /// default). The per-unit budget is not kept here: it is
    /// [`Self::dev_run_spend_limit_cents`].
    #[serde(default)]
    pub limits: camerata_api_types::limits::SavedLimits,
    /// Layer-3 agentic code-review gate (R7). Opt-in per project. When off, the human
    /// is the reviewer. Serde default fills in [`L3ReviewConfig::default()`] (disabled)
    /// for projects persisted before this field existed — no migration required.
    #[serde(default)]
    pub l3_review: L3ReviewConfig,
    /// The model efficiency profile for this project. When a profile other than `Custom`
    /// is applied, it cascades concrete model assignments to the tier-map, step-models,
    /// and L3 config. Serde default = `Balanced`.
    #[serde(default)]
    pub model_profile: ModelProfile,
    /// Whether the Designer (vision/multimodal) band is enabled for this project.
    ///
    /// When `false` (the default), the orchestrator ignores `tier_map.vision` even if it
    /// is populated — the toggle gates *availability*, not *configuration*. Design-flavored
    /// stories are still built; the orchestrator delegates that work to the logic tiers.
    ///
    /// When `true`, vision-capable stages are available and the orchestrator may invoke the
    /// Designer band for stories that require multimodal reasoning (e.g. UI mockup work).
    ///
    /// Serde default fills `false` for projects persisted before this field existed — no
    /// migration required.
    #[serde(default)]
    pub vision_enabled: bool,
    /// A free-text PRODUCT BRIEF: what this product is, who it's for, the quality bar, the
    /// non-negotiables. The SOFT context (distinct from the rules) that lets an agent make a
    /// judgment call the per-story spec didn't anticipate. Woven into agent grounding under a
    /// `## Product context` heading. Travels with the project export. Serde default = empty for
    /// projects persisted before this field existed (no migration).
    #[serde(default)]
    pub product_brief: String,
    /// How a good engineer works on THIS project: the agent OPERATING PRINCIPLES (conduct, not the
    /// artifact). Seeded with [`default_operating_principles`]; the architect can disable a default
    /// or add custom ones. Woven into the agent's role/system context under `## How to work here`.
    /// Travels with the project export. Serde default seeds the defaults for projects persisted
    /// before this field existed (so everyone gets them until they customize); an explicitly-saved
    /// empty list stays empty.
    #[serde(default = "default_operating_principles")]
    pub operating_principles: Vec<OperatingPrinciple>,
    /// PROJECT MEMORY (#112, Layer 3): the accumulating, human-curated learnings (decisions,
    /// patterns, gotchas, constraints). Agents propose entries at run end; the architect curates;
    /// `Approved` entries (capped) feed grounding under `## What we have learned`. Travels with the
    /// project export. Serde default = empty for projects persisted before this field existed.
    #[serde(default)]
    pub memory: Vec<MemoryEntry>,
    /// The project's WORK HIERARCHY SCHEMA (the design-page work-type graph): the work-item types
    /// this project uses and the allowed parent→child nesting rules. Saved project-level and
    /// portable (travels with the project export). Serde default seeds [`default_hierarchy_schema`]
    /// (the common Scrum ladder) for projects persisted before this field existed — no migration
    /// required; an explicitly-saved empty schema stays empty. See
    /// the epic design page notes.
    #[serde(default = "default_hierarchy_schema")]
    pub hierarchy_schema: HierarchySchema,
    /// The backend this project's AI calls use — the source of truth for EVERY project-scoped
    /// model call (the brownfield scan, the alternative recommendation pass, the disagreement
    /// rescan, and the governed dev loop). See
    /// `docs/design/2026-09-22_per-project-backend.md`. Replaces the old `cli_active: bool`
    /// compliance-safety flag AND the global `CAMERATA_LLM_BACKEND`-driven app preference that
    /// used to also apply to project work — there is no cross-setting override anymore.
    ///
    /// **`Cli`** — the Claude Code subscription; no key needed. The value of an absent
    /// `backend` field (legacy files); a NEW project starts on `Api` instead
    /// ([`ProjectBackend::for_new_project`]).
    ///
    /// **`Api`** — the Anthropic API; needs a key. A missing key means the AI does not run at
    /// all (`camerata_llm::BackendResolution::Blocked`) — never a silent fallback to the CLI.
    /// The deterministic floor still runs and the "AI review did not run" banner shows. This
    /// is the whole client-safety story now, expressed per project: set a CLIENT project's
    /// backend to `Api` (metered, single-party, no-train, nameable in a contract).
    ///
    /// MIGRATION: a project persisted before this field existed carried `cli_active: bool`
    /// instead (default `false`, i.e. API-only). `#[serde(default)]` here means an ABSENT
    /// `backend` key deserializes to `Cli` — the new default — regardless of whatever
    /// `cli_active` value sits alongside it in the same JSON blob: `cli_active` is simply an
    /// unknown, ignored key (`Project` carries no `#[serde(deny_unknown_fields)]`). See
    /// `legacy_cli_active_key_is_ignored_and_backend_defaults_to_cli` for the migration test.
    /// The project store goes one step further when it loads its file (#565): a CLIENT
    /// ENGAGEMENT with no `backend` key opens on `Api`, the only backend it may run on; see
    /// `camerata_server::project::open_old_client_engagements_on_the_api`.
    #[serde(default)]
    pub backend: ProjectBackend,
    /// Who the inspection is FOR: the client company named in every export's confidentiality
    /// line ("Confidential, prepared for <client> on <date>") on every PDF page and every
    /// workbook sheet (2026-10-24 decision). Part of the inspection setup saved with the
    /// project, so every export fills it in without retyping; a blank name blocks the export.
    /// Serde default = empty for projects persisted before this field existed (no migration).
    #[serde(default)]
    pub client_name: String,
    /// This project is a CLIENT ENGAGEMENT (`camerata_server::client_lock`): its AI work runs
    /// only on the Anthropic API with Anthropic models (the `Cli` backend and OpenRouter models
    /// are refused before any file is read or any model is called), and steps that execute the
    /// client's own code are skipped unless [`Self::client_tooling_opt_in`] is set.
    ///
    /// ON for every new and imported project, and for a project persisted before this field
    /// existed (the serde default): a refusal is loud and fixed in one click (Settings, Client
    /// engagement), while client code silently sent through the personal subscription is not
    /// recoverable at all. The operator turns it off for their own development.
    #[serde(default = "default_client_engagement")]
    pub client_engagement: bool,
    /// The operator's explicit opt-in to run the client's own tooling for this engagement (the
    /// `cargo clippy` scan preview, which builds the code; the governed dev loop's build and
    /// tests). Off by default; recorded in the scan ledger and stated in the report. Ignored
    /// when [`Self::client_engagement`] is off (nothing is withheld then).
    #[serde(default)]
    pub client_tooling_opt_in: bool,
    /// The most one governed dev run may spend on model calls, in whole US cents (kept as an
    /// integer so the project stays comparable). A client engagement's dev run is refused unless
    /// this is set and above zero (the dev loop calls the model directly, outside the
    /// inspection's spend meter), and the run stops when it is reached. `None` = not set.
    /// Absent from a project saved before the field existed.
    #[serde(default)]
    pub dev_run_spend_limit_cents: Option<u64>,
    /// Files the client and the operator agreed are NOT part of the inspection (seed data, a
    /// vendored export): glob patterns matched against `<repo name>/<path within the repo>`,
    /// one pattern each, e.g. `acme-field-data/seeds/**`. One list decides what a run
    /// reads and bills: an excluded file is not read, not counted, and named in the report as
    /// "excluded by agreement". Absent from a project saved before the field existed (empty).
    #[serde(default)]
    pub scan_exclusions: Vec<String>,
    /// The review tree's settings: the escalation rate and floor, the reasons that may exceed
    /// the budget, and the group reviewer's model (design D3, D5, A3). Defaults to the design
    /// values for a project written before the settings existed (on the engine finder, as it ran).
    #[serde(default = "ReviewSettings::legacy")]
    pub review: ReviewSettings,
}

/// The serde default for [`Project::client_engagement`]: on. See that field's doc comment.
pub fn default_client_engagement() -> bool {
    true
}

/// One agent operating principle: a single imperative line the governed agent is held to (about
/// HOW it works, e.g. "report failures honestly"), with a stable id (for the shipped defaults) and
/// an `enabled` toggle so the architect can switch a default off without deleting it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OperatingPrinciple {
    /// Stable id (kebab-case for the shipped defaults; a custom one may use any non-empty string).
    pub id: String,
    /// The imperative the agent sees, e.g. "Prefer explicit, robust code over terse cleverness."
    pub text: String,
    /// Whether this principle is active. Absent → `true` (back-compat for any partial blob).
    #[serde(default = "default_true_principle")]
    pub enabled: bool,
}

fn default_true_principle() -> bool {
    true
}

/// What a [`MemoryEntry`] records — the accumulating PROJECT MEMORY (#112, Layer 3): the durable
/// learnings that carry across runs so agent N+1 doesn't rediscover what agent N learned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// A decision that was made (and should hold).
    #[default]
    Decision,
    /// A pattern established in this codebase.
    Pattern,
    /// A gotcha / sharp edge learned the hard way.
    Gotcha,
    /// A constraint to respect.
    Constraint,
}

/// The curation state of a [`MemoryEntry`]. Agents PROPOSE; the human curates. Only `Approved`
/// entries reach agent grounding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum MemoryStatus {
    /// Proposed by an agent, awaiting human review (NOT yet grounded).
    #[default]
    Proposed,
    /// Approved by the human — durable, and woven into agent grounding.
    Approved,
    /// Retired: kept for the record but no longer grounded.
    Archived,
}

/// One PROJECT MEMORY entry (#112, Layer 3): a single curated learning. Agents propose them at run
/// end; the architect approves/edits/archives. Approved entries (capped) feed agent grounding under
/// `## What we have learned`. Travels with the project export, so the curated memory is transferable.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MemoryEntry {
    /// Stable id (`mem-N`).
    pub id: String,
    /// What kind of learning this is.
    #[serde(default)]
    pub kind: MemoryKind,
    /// The learning itself, one fact.
    pub text: String,
    /// Who proposed it: `"human"` or `"agent:<story-or-run>"`.
    #[serde(default)]
    pub source: String,
    /// Curation state. Absent → `Proposed`.
    #[serde(default)]
    pub status: MemoryStatus,
    /// RFC3339 creation timestamp.
    #[serde(default)]
    pub created: String,
}

/// The shipped DEFAULT operating principles — distilled from the standards this project's architect
/// and Claude have converged on. New projects get these; existing projects inherit them via the
/// serde default until they customize. All enabled by default; each can be toggled off in settings.
pub fn default_operating_principles() -> Vec<OperatingPrinciple> {
    let p = |id: &str, text: &str| OperatingPrinciple {
        id: id.to_string(),
        text: text.to_string(),
        enabled: true,
    };
    vec![
        p(
            "explicit-over-clever",
            "Prefer explicit, robust, readable code over terse cleverness; the cost of verbosity is \
             paid by AI, the benefit of context is paid back at debug time.",
        ),
        p(
            "confirm-irreversible",
            "Confirm or escalate before hard-to-reverse or structural changes; do not auto-apply \
             them.",
        ),
        p(
            "report-honestly",
            "Report outcomes faithfully. If tests fail, say so with the output. Never fake a \
             resolution or paper over a failure.",
        ),
        p(
            "match-surrounding-style",
            "Write code that reads like the code around it: match its naming, comment density, and \
             idioms.",
        ),
        p(
            "escalate-when-blocked",
            "Stop and escalate on a genuine blocking decision or a rule that calls for it. Do not \
             guess past it; do not escalate to dodge a judgment you can make.",
        ),
        p(
            "test-what-you-change",
            "Add tests for new behavior; keep existing tests passing; never weaken a test to make \
             it go green.",
        ),
        p(
            "performant-by-default",
            "Reach for the performant pattern by default: index the FK + WHERE columns, avoid N+1, \
             parallelize independent async.",
        ),
        p(
            "minimal-blast-radius",
            "Make the minimal correct change. Do not touch unrelated files or expand scope beyond \
             the story.",
        ),
    ]
}

/// The shipped default for [`Project::max_iterations`]: one bounce-and-revise pass,
/// matching the original single-bounce behaviour. Also the value `serde` fills in for
/// projects persisted before this field existed.
pub fn default_max_iterations() -> usize {
    1
}

impl Project {
    /// This project's limits, checked, as a run reads them at its start (#673). Refused with a
    /// sentence naming the setting when a saved value cannot be read or is out of range: the
    /// caller starts nothing then, and never falls back to a default.
    pub fn limits(
        &self,
    ) -> Result<camerata_api_types::limits::Limits, camerata_api_types::limits::LimitError> {
        self.limits
            .resolve_for_project(self.dev_run_spend_limit_cents, self.max_iterations)
    }

    /// The dev run spend limit in dollars, or `None` when it is not set or is zero.
    pub fn dev_run_spend_limit(&self) -> Option<f64> {
        self.dev_run_spend_limit_cents
            .filter(|c| *c > 0)
            .map(|c| c as f64 / 100.0)
    }

    /// Replace the BASE rules (selections / cross-repo / process) from an edit or
    /// import, while PRESERVING the architect's custom rules. This is the upsert
    /// the ADR calls out: changing/deleting/adding base rules never clobbers custom.
    ///
    /// The rule-drift BASELINE (`applied_hash` / `applied_directive` / `applied_version`) is
    /// not part of an edit's intent, so a replacement must not erase it: an incoming selection
    /// that carries no baseline INHERITS the baseline of the selection it replaces (same rule,
    /// same chosen option; see [`RuleSelection::inherit_baseline_from`]). An incoming
    /// selection that carries its own baseline keeps it, and a selection with no prior
    /// counterpart (or a changed chosen option, a new decision) stays unbaselined. Writing a
    /// fresh baseline is the apply path's job, not this method's.
    ///
    /// A draft saved before rules were merged names them by their old ids, so the ids are brought
    /// up to date here as they are when a saved project is read.
    pub fn upsert_base_rules(
        &mut self,
        selections: Vec<RuleSelection>,
        cross_repo: Vec<RuleSelection>,
        mut process: Vec<RuleSelection>,
    ) {
        let (mut selections, mut cross_repo) = base_rules_with_current_ids(selections, cross_repo);
        inherit_baselines(&mut selections, &self.ruleset.selections);
        inherit_baselines(&mut cross_repo, &self.ruleset.cross_repo);
        inherit_baselines(&mut process, &self.ruleset.process);
        self.ruleset.selections = selections;
        self.ruleset.cross_repo = cross_repo;
        self.ruleset.process = process;
        // self.ruleset.custom is intentionally untouched.
    }

    /// Merge incoming custom rules by name: an incoming rule with an existing name
    /// REPLACES it (an explicit edit); a new name is ADDED. Existing custom rules
    /// NOT named in `incoming` are KEPT — an import/upsert never drops a custom rule
    /// the user didn't touch. (Deletion is an explicit `remove_custom`, never a
    /// side effect of an upsert.)
    pub fn merge_custom(&mut self, incoming: &[CustomRule]) {
        for c in incoming {
            if let Some(existing) = self.ruleset.custom.iter_mut().find(|x| x.name == c.name) {
                *existing = c.clone();
            } else {
                self.ruleset.custom.push(c.clone());
            }
        }
    }

    /// Write `chosen_option` onto whichever ruleset list (`selections` / `cross_repo` /
    /// `process`) contains `rule_id` — the persistence step for the audit-integrated
    /// alternative-recommendation feature (`accept-alternatives`): the operator (or the AI's
    /// own recommendation, when accepted as-is) becomes the project's durable choice for that
    /// rule, exactly the same field `Rule::resolved_option` reads everywhere else. Matching is
    /// case-insensitive (rule ids are conventionally uppercase, but this is defensive).
    /// Returns `true` if a matching selection was found and updated, `false` if `rule_id` is
    /// not part of this project's ruleset at all — a no-op, never an error (the caller decides
    /// whether that's worth reporting).
    pub fn set_rule_chosen_option(&mut self, rule_id: &str, chosen_option: &str) -> bool {
        let id_upper = rule_id.trim().to_ascii_uppercase();
        for list in [
            &mut self.ruleset.selections,
            &mut self.ruleset.cross_repo,
            &mut self.ruleset.process,
        ] {
            if let Some(sel) = list
                .iter_mut()
                .find(|s| s.rule_id.trim().to_ascii_uppercase() == id_upper)
            {
                sel.chosen_option = Some(chosen_option.to_string());
                return true;
            }
        }
        false
    }

    /// Mark `repos` as onboarded (union, deduped). Repos not already in the project's `repos`
    /// list are added there too, so onboarding a repo also brings it into scope.
    pub fn mark_onboarded(&mut self, repos: &[String]) {
        for r in repos {
            if !self.onboarded.iter().any(|x| x == r) {
                self.onboarded.push(r.clone());
            }
            if !self.repos.iter().any(|x| x == r) {
                self.repos.push(r.clone());
            }
        }
    }

    /// Clear the onboarded marker for a single `repo` so it can be re-scanned, WITHOUT
    /// touching `self.repos` or `self.ruleset` — onboarding is a one-time-per-repo gate, not
    /// project membership, so "reset onboarding" must leave the project's repo list and its
    /// (possibly hand-tuned) ruleset exactly as they were.
    pub fn clear_onboarded(&mut self, repo: &str) {
        self.onboarded.retain(|x| x != repo);
    }

    /// Set the loop-guard ceiling (#29), clamped to at least `1` — a project can
    /// never disable the bounce, only cap how many revise passes a stage may take.
    pub fn set_max_iterations(&mut self, n: usize) {
        self.max_iterations = n.max(1);
    }

    /// The next free `mem-N` id for a new project-memory entry (max existing suffix + 1).
    pub fn next_memory_id(&self) -> String {
        let max = self
            .memory
            .iter()
            .filter_map(|m| m.id.strip_prefix("mem-"))
            .filter_map(|n| n.parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        format!("mem-{}", max + 1)
    }

    /// Replace the VCS-gate process-rule configuration for this project.
    ///
    /// The new config takes effect on the next VCS action performed under this
    /// project (i.e., the live `ProcessRule` set is rebuilt via
    /// `camerata_checks::vcs_action::build_rules` on each gate call).
    pub fn set_process_rule_config(&mut self, config: ProcessRuleConfig) {
        self.process_rule_config = config;
    }

    /// The configured model id for a given NON-FLEET AI [`StepKind`] on THIS project.
    ///
    /// This is the project's per-step source of truth: once a project exists there is no
    /// env/const fallback for these steps — the value here is authoritative (it is seeded
    /// to [`DEFAULT_MODEL`] at creation and changed only via
    /// `ProjectStore::set_step_model`). UI-picked steps still let an explicit request
    /// model override this default at the call site; fallback steps use it directly.
    pub fn model_for_step(&self, step: StepKind) -> &str {
        match step {
            StepKind::Audit => &self.step_models.audit,
            StepKind::Calibration => &self.step_models.calibration,
            StepKind::Fix => &self.step_models.fix,
            StepKind::ResearchChat => &self.step_models.research_chat,
            StepKind::StoryAuthoring => &self.step_models.story_authoring,
            StepKind::Decomposition => &self.step_models.decomposition,
            StepKind::Escalation => &self.step_models.escalation,
            StepKind::Clarification => &self.step_models.clarification,
        }
    }

    /// Set the model id for a single [`StepKind`] on this project IN PLACE, leaving every
    /// other step untouched. The per-project mutation primitive behind
    /// `ProjectStore::set_step_model`; isolation (a change to one project never leaks to
    /// another) is guaranteed because this only ever borrows `&mut self`.
    pub fn set_model_for_step(&mut self, step: StepKind, model: String) {
        match step {
            StepKind::Audit => self.step_models.audit = model,
            StepKind::Calibration => self.step_models.calibration = model,
            StepKind::Fix => self.step_models.fix = model,
            StepKind::ResearchChat => self.step_models.research_chat = model,
            StepKind::StoryAuthoring => self.step_models.story_authoring = model,
            StepKind::Decomposition => self.step_models.decomposition = model,
            StepKind::Escalation => self.step_models.escalation = model,
            StepKind::Clarification => self.step_models.clarification = model,
        }
        self.mark_profile_custom();
    }

    /// Mark the project's model profile as `Custom`. Any single-entry model override
    /// (a tier band, a helper-step model, or the L3 model) means the active set no
    /// longer matches a named preset, so it is recorded as Custom. Only
    /// `apply_model_profile` re-establishes a non-Custom profile (it writes the
    /// cascade fields directly, bypassing these setters).
    ///
    /// `pub` (was `pub(crate)` when this type lived in the server crate): the Axum
    /// adapter's `set_tier_map` handler edits the tier bands directly on a `&mut Project`
    /// and then calls this to flip the profile, so it must be reachable across the
    /// crate boundary (#117 backend headless-core split).
    pub fn mark_profile_custom(&mut self) {
        self.model_profile = ModelProfile::Custom;
    }

    /// Explicitly remove a custom rule by name (the ONLY way a custom rule leaves
    /// the project). Returns true if one was removed.
    pub fn remove_custom(&mut self, name: &str) -> bool {
        let before = self.ruleset.custom.len();
        self.ruleset.custom.retain(|c| c.name != name);
        self.ruleset.custom.len() != before
    }

    /// Return the stall threshold in milliseconds for this project, keyed by whether
    /// the run is autonomous (walk-away/routine) or watched (interactive).
    pub fn stall_threshold_ms(&self, autonomous: bool) -> u128 {
        let secs = if autonomous {
            self.stall_thresholds.routine_secs
        } else {
            self.stall_thresholds.watched_secs
        };
        secs as u128 * 1_000
    }

    /// Replace this project's stall thresholds in place.
    pub fn set_stall_thresholds(&mut self, thresholds: StallThresholds) {
        self.stall_thresholds = thresholds;
    }

    /// The effective model id for the L3 reviewer on this project.
    ///
    /// Returns `self.l3_review.model` when it is non-empty (an explicit pin always wins);
    /// otherwise the tier the project chose for the reviewer: `Strongest` gives the
    /// strongest tier model, `Balanced` (the default) gives `self.tier_map.balanced`.
    pub fn l3_model(&self) -> &str {
        if !self.l3_review.model.trim().is_empty() {
            &self.l3_review.model
        } else {
            match self.l3_review.tier {
                ReviewTier::Strongest => &self.tier_map.strongest,
                ReviewTier::Balanced => self.tier_map.balanced_primary(),
            }
        }
    }

    /// Replace the L3 review configuration for this project in place.
    ///
    /// Only a change to the model assignment (`enabled` or `model`) deviates the project off its
    /// model-profile preset. The reviewer policy (`on_error`, `fix_rounds`, `tier`) is not part of
    /// any preset, so changing only it leaves the profile alone.
    pub fn set_l3_review(&mut self, config: L3ReviewConfig) {
        let assignment_changed =
            self.l3_review.enabled != config.enabled || self.l3_review.model != config.model;
        self.l3_review = config;
        if assignment_changed {
            self.mark_profile_custom();
        }
    }
}

/// The full set of TRANSFERABLE project CONFIG fields that travel through an export →
/// import round-trip (issue #111). Per the config-vs-data ADR
/// (`2026-06-21_project_config_vs_data_separation`), every field on `Project` is config
/// and must round-trip; only DATA (UoW, settings/workspace_root/repo_paths, drafts) — which
/// lives in separate stores, not on `Project` — stays local.
///
/// `name`/`overwrite` are handled separately by `ProjectStore::import_or_overwrite`; this
/// struct carries the remaining transferable fields so they can be applied uniformly in BOTH
/// the overwrite-in-place and new-project branches.
#[derive(Debug, Clone, Default)]
pub struct ProjectImport {
    /// The repos in scope (`owner/repo`).
    pub repos: Vec<String>,
    /// The project's ruleset (the source of truth, including custom rules).
    pub ruleset: ProjectRuleset,
    /// Repos already onboarded in the source project.
    pub onboarded: Vec<String>,
    /// Loop-guard iteration cap.
    pub max_iterations: usize,
    /// The Run limits rows that travel (#877), checked, by limit id
    /// (`camerata_api_types::limits::check_import`). The Loop guard is `max_iterations`.
    pub run_limits: std::collections::BTreeMap<String, serde_json::Value>,
    /// Per-capability-band model mapping (ORCH-MODEL-TIERING-1).
    pub tier_map: TierMap,
    /// VCS-action gate configuration.
    pub process_rule_config: ProcessRuleConfig,
    /// Per-step model configuration for non-fleet AI steps.
    pub step_models: StepModels,
    /// Stall-detection thresholds.
    pub stall_thresholds: StallThresholds,
    /// Layer-3 agentic code-review gate config.
    pub l3_review: L3ReviewConfig,
    /// The model efficiency profile.
    pub model_profile: ModelProfile,
    /// Whether the Designer (vision/multimodal) band is enabled.
    pub vision_enabled: bool,
    /// The free-text product brief (soft context).
    pub product_brief: String,
    /// The agent operating principles (conduct).
    pub operating_principles: Vec<OperatingPrinciple>,
    /// The curated project memory (Layer 3).
    pub memory: Vec<MemoryEntry>,
    /// The work hierarchy schema (design-page work-type graph). Constructed in code (from the
    /// import request), so no serde attribute; `HierarchySchema: Default` covers `..Default::default()`.
    pub hierarchy_schema: HierarchySchema,
}

/// The limits a project held just before an import overwrote it (#877).
#[derive(Debug, Clone, PartialEq)]
pub struct LimitsBefore {
    /// The Loop guard, stored as the project's `max_iterations`.
    pub max_iterations: usize,
    /// Every saved run limit and effort setting.
    pub limits: camerata_api_types::limits::SavedLimits,
}

/// Outcome of a `ProjectStore::import_or_overwrite` call.
#[derive(Debug)]
pub enum ImportOutcome {
    /// No project with the same name existed; a new one was created.
    Created(Project),
    /// A project with the same name existed and was overwritten in place (same id). Carries the
    /// limits the project held just before, taken under the same lock as the write, so the
    /// import summary can name every limit the overwrite changed (#877).
    Overwritten(Project, LimitsBefore),
    /// A project with the same name existed and `overwrite=false`; nothing was changed.
    Conflict,
}

impl ImportOutcome {
    /// Unwrap the project from `Created` or `Overwritten`; panics on `Conflict`.
    pub fn into_project(self) -> Project {
        match self {
            ImportOutcome::Created(p) | ImportOutcome::Overwritten(p, _) => p,
            ImportOutcome::Conflict => panic!("ImportOutcome::Conflict has no project"),
        }
    }

    /// Whether this outcome produced a project (i.e. not `Conflict`).
    pub fn project(&self) -> Option<&Project> {
        match self {
            ImportOutcome::Created(p) | ImportOutcome::Overwritten(p, _) => Some(p),
            ImportOutcome::Conflict => None,
        }
    }
}

/// Export a project's ruleset as pretty JSON (the portable source of truth).
pub fn export_ruleset(project: &Project) -> String {
    serde_json::to_string_pretty(&project.ruleset).unwrap_or_else(|_| "{}".to_string())
}

/// Parse an imported ruleset JSON into its base + custom parts. The caller applies
/// the base parts via `upsert_base_rules` (preserving existing custom) and may
/// merge custom separately.
pub fn parse_ruleset(json: &str) -> anyhow::Result<ProjectRuleset> {
    Ok(serde_json::from_str(json)?)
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

    /// A project saved before rules were merged names them by their old ids.
    #[test]
    fn a_saved_choice_of_a_merged_rule_becomes_the_rule_that_covers_it() {
        let saved = r#"{"selections":[
            {"rule_id":"PYTHON-PARAMETERIZED-SQL-1","chosen_option":"bound-parameters",
             "repos":["me/api"],"applied_hash":"abc","applied_directive":"old text","applied_version":4},
            {"rule_id":"SEC-NO-RAW-SQL-CONCAT-1","repos":["me/web"]},
            {"rule_id":"PYTHON-FLASK-PARAMETERIZED-SQL-1","repos":["me/api","me/jobs"]},
            {"rule_id":"PYTHON-SETTINGS-FROM-ENV-1","chosen_option":"x","repos":[],"applied_hash":"d"},
            {"rule_id":"SQL-TIMESTAMPTZ-1","chosen_option":"kept","repos":["me/api"],"applied_hash":"e"}
        ],"cross_repo":[{"rule_id":"INTEGRATION-AUTH-SEAM-1"}]}"#;
        let rules: ProjectRuleset = serde_json::from_str(saved).expect("loads");
        let ids: Vec<&str> = rules
            .selections
            .iter()
            .map(|s| s.rule_id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "SEC-NO-RAW-SQL-CONCAT-1",
                "SEC-NO-HARDCODED-SECRETS-1",
                "SQL-TIMESTAMPTZ-1"
            ],
            "each rule once, in the order it first stood"
        );
        // It runs wherever one of the rules it replaces ran.
        assert_eq!(rules.selections[0].repos, ["me/api", "me/web", "me/jobs"]);
        assert!(
            rules.selections[1].repos.is_empty(),
            "no repo named still means every repo"
        );
        // The option and the accepted text belonged to a rule that is gone.
        assert_eq!(rules.selections[0].chosen_option, None);
        assert_eq!(rules.selections[0].applied_hash, None);
        assert_eq!(rules.selections[1].chosen_option, None);
        // A rule that was not merged keeps everything.
        assert_eq!(rules.selections[2].chosen_option.as_deref(), Some("kept"));
        assert_eq!(rules.selections[2].applied_hash.as_deref(), Some("e"));
        // The gate between the parts of a system still runs its checks under their own names.
        assert_eq!(rules.cross_repo[0].rule_id, "INTEGRATION-AUTH-SEAM-1");
    }

    /// The gate between the parts of a system is switched on by ids that were merged. The rule that
    /// covers the fault now does not switch it on, so the old choice has to stay readable.
    #[test]
    fn a_project_that_switched_on_the_integration_gate_keeps_it() {
        let saved = r#"{"selections":[
            {"rule_id":"INTEGRATION-AUTH-SEAM-1","chosen_option":"x","repos":["me/api"]},
            {"rule_id":"INTEGRATION-API-CONTRACT-1","repos":["me/web"]}
        ],"cross_repo":[{"rule_id":"INTEGRATION-API-CONTRACT-1","repos":["me/api"]}]}"#;
        let rules: ProjectRuleset = serde_json::from_str(saved).expect("loads");
        let on = ["INTEGRATION-API-CONTRACT-1", "INTEGRATION-AUTH-SEAM-1"];
        assert_eq!(rules.integration_gate_rules(), on);
        assert_eq!(rules.cross_repo[0].repos, ["me/api", "me/web"]);
        let ids: Vec<&str> = rules
            .selections
            .iter()
            .map(|s| s.rule_id.as_str())
            .collect();
        assert_eq!(ids, ["ARCH-SERVER-AUTHZ-1", "ARCH-APP-SERVER-AGREE-1"]);
        // Saving and reading again changes nothing.
        let text = serde_json::to_string(&rules).expect("saves");
        let again: ProjectRuleset = serde_json::from_str(&text).expect("loads");
        assert_eq!(again, rules);
        // The covering rules alone don't switch the gate on: it stays a choice of the project.
        let plain = r#"{"selections":[{"rule_id":"ARCH-SERVER-AUTHZ-1"}]}"#;
        let plain: ProjectRuleset = serde_json::from_str(plain).expect("loads");
        assert!(plain.integration_gate_rules().is_empty());
    }

    /// A draft of the first setup can be older than the merge of its rules.
    #[test]
    fn upserting_a_merged_rule_stores_the_rule_that_covers_it() {
        let mut p = project_with_selections(vec![]);
        p.upsert_base_rules(
            vec![
                sel("PYTHON-SERVICE-LAYER-1"),
                sel("PYTHON-FLASK-SERVICE-LAYER-1"),
            ],
            vec![],
            vec![],
        );
        assert_eq!(p.ruleset.selections.len(), 1);
        assert_eq!(p.ruleset.selections[0].rule_id, "ARCH-WORKFLOW-ONE-PATH-1");
    }

    /// A rule chosen for every repo stays chosen for every repo when a narrower choice joins it.
    #[test]
    fn a_merged_choice_for_every_repo_is_not_narrowed() {
        for saved in [
            r#"{"selections":[{"rule_id":"PYTHON-PARAMETERIZED-SQL-1","repos":[]},
                {"rule_id":"SEC-NO-RAW-SQL-CONCAT-1","repos":["me/web"]}]}"#,
            r#"{"selections":[{"rule_id":"SEC-NO-RAW-SQL-CONCAT-1","repos":["me/web"]},
                {"rule_id":"PYTHON-PARAMETERIZED-SQL-1","repos":[]}]}"#,
        ] {
            let rules: ProjectRuleset = serde_json::from_str(saved).expect("loads");
            assert_eq!(rules.selections.len(), 1);
            assert!(rules.selections[0].repos.is_empty());
        }
    }

    /// Without a merged rule nothing is touched, also not two placements of one rule.
    #[test]
    fn two_placements_of_one_rule_stay_two() {
        let saved = r#"{"selections":[
            {"rule_id":"SQL-TIMESTAMPTZ-1","chosen_option":"a","repos":["me/api"]},
            {"rule_id":"SQL-TIMESTAMPTZ-1","chosen_option":"b","repos":["me/web"]}]}"#;
        let rules: ProjectRuleset = serde_json::from_str(saved).expect("loads");
        assert_eq!(rules.selections.len(), 2);
    }

    #[test]
    fn resolve_effective_seeds_default_ladder_only_when_empty() {
        // The empty-schema fallback that fixes the design-canvas "planner proposes zero
        // children" bug: an empty (or partially-empty) schema resolves to the default ladder;
        // a usable custom schema is used verbatim.

        // Fully empty → default ladder (Epic → Feature exists).
        let resolved = HierarchySchema::default().resolve_effective();
        assert_eq!(resolved, default_hierarchy_schema());
        assert!(resolved
            .relations
            .iter()
            .any(|r| r.parent == "Epic" && r.child == "Feature"));

        // Types but no relations → still unusable → default ladder.
        let types_only = HierarchySchema {
            types: vec![WorkType {
                name: "Objective".into(),
                builtin: false,
                is_design_root: true,
            }],
            relations: vec![],
        };
        assert!(!types_only.is_usable());
        assert_eq!(types_only.resolve_effective(), default_hierarchy_schema());

        // A usable custom schema is returned unchanged (not clobbered).
        let custom = HierarchySchema {
            types: vec![WorkType {
                name: "Objective".into(),
                builtin: false,
                is_design_root: true,
            }],
            relations: vec![TypeRelation {
                parent: "Objective".into(),
                child: "KeyResult".into(),
            }],
        };
        assert!(custom.is_usable());
        assert_eq!(custom.clone().resolve_effective(), custom);
    }

    #[test]
    fn upsert_base_preserves_custom_rules() {
        let mut p = Project {
            id: "p1".into(),
            name: "Proj".into(),
            repos: vec!["me/api".into()],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset {
                selections: vec![sel("OLD-1")],
                cross_repo: vec![],
                process: vec![],
                custom: vec![CustomRule {
                    name: "house-style".into(),
                    body: "Prefer X.".into(),
                    domain: "*".into(),
                    repos: Vec::new(),
                }],
            },
        };
        // Replace base rules entirely.
        p.upsert_base_rules(vec![sel("NEW-1"), sel("NEW-2")], vec![], vec![]);
        assert_eq!(p.ruleset.selections.len(), 2);
        assert_eq!(p.ruleset.selections[0].rule_id, "NEW-1");
        // Custom rule survived the base upsert.
        assert_eq!(p.ruleset.custom.len(), 1);
        assert_eq!(p.ruleset.custom[0].name, "house-style");
    }

    fn project_with_selections(selections: Vec<RuleSelection>) -> Project {
        Project {
            id: "p1".into(),
            name: "Proj".into(),
            repos: vec!["me/api".into()],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset {
                selections,
                cross_repo: vec![],
                process: vec![],
                custom: vec![],
            },
        }
    }

    /// `set_rule_chosen_option` writes onto the repo-local `selections` list when the rule
    /// lives there — the common case (the audit-integrated alternative-recommendation
    /// `accept-alternatives` persistence step).
    #[test]
    fn set_rule_chosen_option_updates_a_repo_local_selection() {
        let mut p = project_with_selections(vec![sel("RUST-DOMAIN-7")]);
        assert!(p.ruleset.selections[0].chosen_option.is_none());
        let ok = p.set_rule_chosen_option(
            "RUST-DOMAIN-7",
            "explicit-unitofwork-parameter-on-transactional-repository-methods",
        );
        assert!(ok, "a matching selection must be found and updated");
        assert_eq!(
            p.ruleset.selections[0].chosen_option.as_deref(),
            Some("explicit-unitofwork-parameter-on-transactional-repository-methods")
        );
    }

    /// `set_rule_chosen_option` also finds a rule living in `cross_repo` or `process`, not
    /// just `selections` — the accept-alternatives contract makes no assumption about which
    /// list a given rule id lives in.
    #[test]
    fn set_rule_chosen_option_searches_cross_repo_and_process_too() {
        let mut p = project_with_selections(vec![]);
        p.ruleset.cross_repo.push(sel("CROSS-RULE-1"));
        p.ruleset.process.push(sel("PROC-RULE-1"));
        assert!(p.set_rule_chosen_option("CROSS-RULE-1", "opt-x"));
        assert_eq!(
            p.ruleset.cross_repo[0].chosen_option.as_deref(),
            Some("opt-x")
        );
        assert!(p.set_rule_chosen_option("PROC-RULE-1", "opt-y"));
        assert_eq!(p.ruleset.process[0].chosen_option.as_deref(), Some("opt-y"));
    }

    /// A rule id absent from EVERY list is a no-op — `false`, never a panic or a fabricated
    /// insertion (accept-alternatives only ever writes onto a rule the project already knows
    /// about; a stale/removed id must be reported, not silently created).
    #[test]
    fn set_rule_chosen_option_returns_false_for_an_unknown_rule_id() {
        let mut p = project_with_selections(vec![sel("RUST-DOMAIN-7")]);
        assert!(!p.set_rule_chosen_option("NO-SUCH-RULE-1", "opt-x"));
        // The existing selection is untouched.
        assert!(p.ruleset.selections[0].chosen_option.is_none());
    }

    /// Matching is case-insensitive on the rule id (defensive — ids are conventionally
    /// uppercase already, but the caller's normalization must not be load-bearing here).
    #[test]
    fn set_rule_chosen_option_matches_case_insensitively() {
        let mut p = project_with_selections(vec![sel("RUST-DOMAIN-7")]);
        assert!(p.set_rule_chosen_option("rust-domain-7", "opt-x"));
        assert_eq!(
            p.ruleset.selections[0].chosen_option.as_deref(),
            Some("opt-x")
        );
    }

    fn custom(name: &str, body: &str) -> CustomRule {
        CustomRule {
            name: name.to_string(),
            body: body.to_string(),
            domain: "*".to_string(),
            repos: Vec::new(),
        }
    }

    fn proj_on_balanced() -> Project {
        Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec![],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::Balanced,
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset {
                selections: vec![],
                cross_repo: vec![],
                process: vec![],
                custom: vec![],
            },
        }
    }

    #[test]
    fn clear_onboarded_round_trip_preserves_repos_and_ruleset() {
        let mut p = proj_on_balanced();
        p.repos = vec!["me/api".into(), "me/ui".into()];
        p.ruleset.custom = vec![custom("house-style", "Prefer X.")];

        // Onboard both repos, then reset just one — this is the "Reset onboarding" UI
        // action: it must clear the marker WITHOUT touching repos or the ruleset.
        p.mark_onboarded(&["me/api".to_string(), "me/ui".to_string()]);
        assert_eq!(p.onboarded, vec!["me/api", "me/ui"]);

        p.clear_onboarded("me/api");
        assert_eq!(
            p.onboarded,
            vec!["me/ui"],
            "only the cleared repo leaves the onboarded set"
        );
        assert_eq!(
            p.repos,
            vec!["me/api", "me/ui"],
            "repos in scope are untouched by clearing onboarded"
        );
        assert_eq!(
            p.ruleset.custom.len(),
            1,
            "the ruleset survives an onboarding reset"
        );

        // Clearing a repo that was never onboarded (or already cleared) is a harmless no-op.
        p.clear_onboarded("me/api");
        assert_eq!(p.onboarded, vec!["me/ui"]);
    }

    #[test]
    fn manual_step_model_override_flips_profile_to_custom() {
        let mut p = proj_on_balanced();
        assert_eq!(p.model_profile, ModelProfile::Balanced);
        p.set_model_for_step(StepKind::Audit, "some-other-model".into());
        assert_eq!(
            p.model_profile,
            ModelProfile::Custom,
            "a per-step override must deviate the project off its preset"
        );
    }

    #[test]
    fn manual_l3_override_flips_profile_to_custom() {
        let mut p = proj_on_balanced();
        p.set_l3_review(L3ReviewConfig {
            enabled: true,
            model: "pinned-l3".into(),
            ..Default::default()
        });
        assert_eq!(p.model_profile, ModelProfile::Custom);
    }

    /// The reviewer policy (fail closed, fix rounds, tier) is not a model assignment, so
    /// changing only it must not deviate the project off its model-profile preset.
    #[test]
    fn changing_only_a_reviewer_policy_field_does_not_mark_the_profile_custom() {
        let mut p = proj_on_balanced();
        let before = p.model_profile;
        assert_ne!(before, ModelProfile::Custom);
        let mut next = p.l3_review.clone();
        next.on_error = ReviewOnError::FailClosed;
        next.fix_rounds = 2;
        next.tier = ReviewTier::Strongest;
        p.set_l3_review(next);
        assert_eq!(p.model_profile, before);
        // But the on/off toggle or a pinned model still does.
        let mut toggled = p.l3_review.clone();
        toggled.enabled = !toggled.enabled;
        p.set_l3_review(toggled);
        assert_eq!(p.model_profile, ModelProfile::Custom);
    }

    #[test]
    fn merge_custom_keeps_untouched_edits_named_and_never_drops() {
        let mut p = Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec![],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset {
                custom: vec![custom("a", "A1"), custom("b", "B1")],
                ..Default::default()
            },
        };
        // An import that only mentions "a" (edited) and a new "c" — "b" is untouched.
        p.merge_custom(&[custom("a", "A2"), custom("c", "C1")]);
        let by_name = |n: &str| p.ruleset.custom.iter().find(|c| c.name == n).cloned();
        assert_eq!(
            by_name("a").unwrap().body,
            "A2",
            "named custom rule was edited"
        );
        assert_eq!(
            by_name("b").unwrap().body,
            "B1",
            "untouched custom rule REMAINS"
        );
        assert!(by_name("c").is_some(), "new custom rule added");
        assert_eq!(p.ruleset.custom.len(), 3, "nothing dropped");
    }

    #[test]
    fn custom_rules_only_leave_on_explicit_remove() {
        let mut p = Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec![],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset {
                custom: vec![custom("keep", "K"), custom("gone", "G")],
                ..Default::default()
            },
        };
        // A base-rule upsert does NOT remove custom rules.
        p.upsert_base_rules(vec![sel("X")], vec![], vec![]);
        assert_eq!(p.ruleset.custom.len(), 2, "upsert never drops custom");
        // Only an explicit remove does.
        assert!(p.remove_custom("gone"));
        assert!(!p.remove_custom("nope"));
        assert_eq!(p.ruleset.custom.len(), 1);
        assert_eq!(p.ruleset.custom[0].name, "keep");
    }

    #[test]
    fn set_max_iterations_clamps_to_at_least_one() {
        let mut p = Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec![],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset::default(),
        };
        p.set_max_iterations(5);
        assert_eq!(p.max_iterations, 5);
        // 0 must not disable the bounce — clamped up to 1.
        p.set_max_iterations(0);
        assert_eq!(p.max_iterations, 1);
    }

    #[test]
    fn max_iterations_defaults_when_absent_from_persisted_json() {
        // A project JSON written before this field existed must deserialize with the
        // default (serde fills it in), not fail.
        let json = r#"{
            "id": "proj-1",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": []
        }"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert_eq!(p.max_iterations, 1);
    }

    #[test]
    fn a_legacy_project_is_a_client_engagement_with_no_tooling_opt_in() {
        // A project persisted before the client lock existed fails closed: it is treated as a
        // client engagement until the operator turns that off, and never runs client tooling.
        let json = r#"{
            "id": "proj-1",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": []
        }"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert!(p.client_engagement);
        assert!(!p.client_tooling_opt_in);

        let json_off = r#"{
            "id": "proj-2",
            "name": "Internal",
            "client_engagement": false,
            "client_tooling_opt_in": true
        }"#;
        let p: Project = serde_json::from_str(json_off).unwrap();
        assert!(!p.client_engagement);
        assert!(p.client_tooling_opt_in);
    }

    #[test]
    fn backend_defaults_to_cli_when_absent_from_persisted_json() {
        // A project JSON written before `backend` existed (or any project export that
        // doesn't carry it) must deserialize as `backend: Cli` — the new zero-setup
        // subscription default. Mirrors the max_iterations/step_models/tier_map back-compat
        // tests above.
        let json = r#"{
            "id": "proj-1",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": []
        }"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert_eq!(
            p.backend,
            ProjectBackend::Cli,
            "backend must default to Cli when absent"
        );

        // An explicit `"api"` in the JSON round-trips correctly.
        let json_api = r#"{
            "id": "proj-2",
            "name": "Client",
            "repos": [],
            "ruleset": {},
            "onboarded": [],
            "backend": "api"
        }"#;
        let p_api: Project = serde_json::from_str(json_api).unwrap();
        assert_eq!(p_api.backend, ProjectBackend::Api);
    }

    /// The new-project default (`Api`) must not leak into persisted projects: an explicit
    /// `"cli"` stays `Cli`, an absent field stays `Cli` (legacy), and the new-project default
    /// is `Api`.
    #[test]
    fn persisted_backend_is_never_switched_by_the_new_project_default() {
        let explicit_cli = r#"{
            "id": "proj-1", "name": "Cli", "repos": [], "ruleset": {}, "onboarded": [],
            "backend": "cli"
        }"#;
        let p: Project = serde_json::from_str(explicit_cli).unwrap();
        assert_eq!(p.backend, ProjectBackend::Cli);

        let legacy = r#"{
            "id": "proj-2", "name": "Legacy", "repos": [], "ruleset": {}, "onboarded": []
        }"#;
        let p: Project = serde_json::from_str(legacy).unwrap();
        assert_eq!(
            p.backend,
            ProjectBackend::Cli,
            "legacy file keeps the Cli behavior"
        );

        assert_eq!(ProjectBackend::for_new_project(), ProjectBackend::Api);
    }

    /// MIGRATION (per `docs/design/2026-09-22_per-project-backend.md`): a project persisted
    /// by the OLD `cli_active: bool` model (no `backend` key at all) must load as
    /// `backend = Cli` — the legacy `cli_active` key is simply an unknown, ignored field
    /// (`Project` has no `#[serde(deny_unknown_fields)]`), regardless of whether it was
    /// `true` or `false` in the persisted blob.
    #[test]
    fn legacy_cli_active_key_is_ignored_and_backend_defaults_to_cli() {
        let json_cli_active_false = r#"{
            "id": "proj-1",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": [],
            "cli_active": false
        }"#;
        let p: Project = serde_json::from_str(json_cli_active_false).unwrap();
        assert_eq!(
            p.backend,
            ProjectBackend::Cli,
            "a legacy cli_active=false project must migrate to backend=Cli, the new default"
        );

        let json_cli_active_true = r#"{
            "id": "proj-2",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": [],
            "cli_active": true
        }"#;
        let p2: Project = serde_json::from_str(json_cli_active_true).unwrap();
        assert_eq!(
            p2.backend,
            ProjectBackend::Cli,
            "a legacy cli_active=true project must ALSO migrate to backend=Cli — cli_active is \
             an ignored unknown key, not consulted at all"
        );
    }

    #[test]
    fn export_import_round_trip() {
        let project = Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec!["me/api".into()],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset {
                selections: vec![sel("R-1")],
                cross_repo: vec![sel("INTEGRATION-API-CONTRACT-1")],
                process: vec![sel("PROCESS-CONVENTIONAL-COMMIT-1")],
                custom: vec![],
            },
        };
        let json = export_ruleset(&project);
        let back = parse_ruleset(&json).unwrap();
        assert_eq!(back, project.ruleset);
    }

    #[test]
    fn step_models_default_when_absent_from_legacy_project_json() {
        // A project JSON written before step_models existed must deserialize with the
        // default StepModels (serde fills it in), not fail. Mirrors the tier_map/max_iter tests.
        let json = r#"{
            "id": "proj-1",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": []
        }"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert_eq!(
            p.step_models,
            StepModels::default(),
            "legacy project must deserialise with default step_models"
        );
        // And a PARTIAL step_models blob (only one field present) fills the rest from default —
        // the per-field #[serde(default)] is what guarantees this.
        let partial = r#"{
            "id": "proj-2",
            "name": "Partial",
            "repos": [],
            "ruleset": {},
            "onboarded": [],
            "step_models": { "audit": "claude-opus-5" }
        }"#;
        let p2: Project = serde_json::from_str(partial).unwrap();
        assert_eq!(p2.step_models.audit, "claude-opus-5");
        assert_eq!(
            p2.step_models.calibration, DEFAULT_MODEL,
            "absent step fields fall back to DEFAULT_MODEL even in a partial blob"
        );
    }

    #[test]
    fn step_models_custom_values_survive_project_json_roundtrip() {
        let mut original = Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec![],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap::default(),
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset::default(),
        };
        original.set_model_for_step(StepKind::Decomposition, "claude-opus-5".into());
        original.set_model_for_step(StepKind::ResearchChat, "claude-haiku-4-5-20251001".into());
        let json = serde_json::to_string(&original).unwrap();
        let back: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(back.step_models, original.step_models);
        assert_eq!(
            back.model_for_step(StepKind::Decomposition),
            "claude-opus-5"
        );
    }

    #[test]
    fn stall_thresholds_default_when_absent_from_legacy_json() {
        // Guard against a stray env override from the test host: assert against the
        // functions that also produce the serde defaults, so this stays true whether or not
        // CAMERATA_RUN_STALL_THRESHOLD_SECS is set in the environment.
        let json = r#"{"id":"p","name":"P","repos":[],"ruleset":{},"onboarded":[]}"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert_eq!(p.stall_thresholds.watched_secs, default_watched_secs());
        assert_eq!(p.stall_thresholds.routine_secs, default_routine_secs());
    }

    /// LIFECYCLE-6: with no env override, the ROUTINE (autonomous) default is the generous
    /// 30-minute floor, so a walk-away run that auto-cancels on stall gets a long grace period.
    #[test]
    fn routine_stall_default_is_generous_when_env_absent() {
        if std::env::var("CAMERATA_RUN_STALL_THRESHOLD_SECS").is_ok() {
            // An override is set on this host; the env-scaled branch is exercised elsewhere.
            return;
        }
        assert_eq!(default_routine_secs(), DEFAULT_ROUTINE_STALL_SECS);
        assert_eq!(DEFAULT_ROUTINE_STALL_SECS, 1_800);
        // And an autonomous run reads the generous threshold in ms.
        let json = r#"{"id":"p","name":"P","repos":[],"ruleset":{},"onboarded":[]}"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert_eq!(
            p.stall_threshold_ms(true),
            u128::from(DEFAULT_ROUTINE_STALL_SECS) * 1_000
        );
    }

    // ── model_tier co-split: pure serde tests that operate on a Project literal ──

    #[test]
    fn tier_map_defaults_when_absent_from_legacy_project_json() {
        // A project JSON written before tier_map existed must deserialise correctly
        // with serde filling in the default TierMap. Mirrors the max_iterations test.
        let json = r#"{
            "id": "proj-1",
            "name": "Legacy",
            "repos": [],
            "ruleset": {},
            "onboarded": []
        }"#;
        let p: Project = serde_json::from_str(json).unwrap();
        assert_eq!(
            p.tier_map,
            TierMap::default(),
            "legacy project must deserialise with default tier_map"
        );
    }

    #[test]
    fn tier_map_custom_values_survive_project_json_roundtrip() {
        let original = Project {
            id: "p".into(),
            name: "P".into(),
            repos: vec![],
            onboarded: vec![],
            max_iterations: default_max_iterations(),
            tier_map: TierMap {
                fast: vec!["haiku-custom".into()],
                balanced: vec!["sonnet-custom".into()],
                strongest: "opus-custom".into(),
                vision: vec![],
            },
            process_rule_config: ProcessRuleConfig::default(),
            step_models: StepModels::default(),
            stall_thresholds: StallThresholds::default(),
            limits: Default::default(),
            l3_review: L3ReviewConfig::default(),
            model_profile: ModelProfile::default(),
            vision_enabled: false,
            product_brief: String::new(),
            operating_principles: Vec::new(),
            memory: Vec::new(),
            hierarchy_schema: HierarchySchema::default(),
            backend: ProjectBackend::Cli,
            client_name: String::new(),
            client_engagement: true,
            client_tooling_opt_in: false,
            dev_run_spend_limit_cents: None,
            scan_exclusions: Vec::new(),
            review: ReviewSettings::default(),
            ruleset: ProjectRuleset::default(),
        };
        let json = serde_json::to_string(&original).unwrap();
        let back: Project = serde_json::from_str(&json).unwrap();
        assert_eq!(back.tier_map, original.tier_map);
    }

    // ── baseline inheritance on replace ─────────────────────────────────────────

    fn baselined(rule: &str, option: Option<&str>, repos: &[&str]) -> RuleSelection {
        RuleSelection {
            rule_id: rule.into(),
            chosen_option: option.map(str::to_string),
            repos: repos.iter().map(|r| r.to_string()).collect(),
            applied_hash: Some(format!("sha256:{rule}")),
            applied_directive: Some(format!("directive of {rule}")),
            applied_version: Some(3),
        }
    }

    fn bare(rule: &str, option: Option<&str>, repos: &[&str]) -> RuleSelection {
        RuleSelection {
            applied_hash: None,
            applied_directive: None,
            applied_version: None,
            ..baselined(rule, option, repos)
        }
    }

    #[test]
    fn an_unbaselined_replacement_inherits_the_same_decisions_baseline() {
        let prior = [baselined("R-1", Some("a"), &["me/api"])];
        let mut incoming = [bare("R-1", Some("a"), &["me/api"])];
        inherit_baselines(&mut incoming, &prior);
        assert_eq!(incoming[0], prior[0]);
    }

    #[test]
    fn a_replacement_that_carries_its_own_baseline_keeps_it() {
        let prior = [baselined("R-1", None, &["me/api"])];
        let mut own = baselined("R-1", None, &["me/api"]);
        own.applied_hash = Some("sha256:newer".into());
        let mut incoming = [own.clone()];
        inherit_baselines(&mut incoming, &prior);
        assert_eq!(incoming[0], own);
    }

    #[test]
    fn a_changed_option_or_a_different_rule_does_not_inherit() {
        let prior = [baselined("R-1", Some("a"), &["me/api"])];
        let mut incoming = [
            bare("R-1", Some("b"), &["me/api"]),
            bare("R-2", Some("a"), &["me/api"]),
        ];
        inherit_baselines(&mut incoming, &prior);
        assert!(!incoming[0].is_baselined(), "new option = new decision");
        assert!(!incoming[1].is_baselined(), "a different rule");
    }

    #[test]
    fn repo_scoped_placements_each_inherit_their_own_baseline() {
        let mut api = baselined("R-1", None, &["me/api"]);
        api.applied_version = Some(1);
        let mut web = baselined("R-1", None, &["me/web"]);
        web.applied_version = Some(2);
        let prior = [api.clone(), web.clone()];
        // Incoming order differs from the prior order.
        let mut incoming = [
            bare("R-1", None, &["me/web"]),
            bare("R-1", None, &["me/api"]),
        ];
        inherit_baselines(&mut incoming, &prior);
        assert_eq!(incoming[0].applied_version, Some(2));
        assert_eq!(incoming[1].applied_version, Some(1));
    }
}
