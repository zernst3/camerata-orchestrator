//! Project wire views (`ProjectView` and its parts), the hierarchy-schema
//! mutations, and the tier-map defaults.

use super::*;

// ── Projects ───────────────────────────────────────────────────────────────────

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct RuleSelectionView {
    pub(super) rule_id: String,
    #[serde(default)]
    pub(super) chosen_option: Option<String>,
    #[serde(default)]
    pub(super) repos: Vec<String>,
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct CustomRuleView {
    pub(super) name: String,
    #[serde(default)]
    pub(super) body: String,
    #[serde(default)]
    pub(super) domain: String,
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(super) struct RulesetView {
    #[serde(default)]
    pub(super) selections: Vec<RuleSelectionView>,
    #[serde(default)]
    pub(super) cross_repo: Vec<RuleSelectionView>,
    #[serde(default)]
    pub(super) process: Vec<RuleSelectionView>,
    #[serde(default)]
    pub(super) custom: Vec<CustomRuleView>,
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(crate) struct ProjectView {
    pub(super) id: String,
    pub(super) name: String,
    #[serde(default)]
    pub(super) repos: Vec<String>,
    #[serde(default)]
    pub(super) ruleset: RulesetView,
    /// Repos that have been onboarded (`owner/repo`). A repo not here is "not yet onboarded".
    #[serde(default)]
    pub(super) onboarded: Vec<String>,
    /// Max developer→checker bounce-and-revise iterations a stage may take before the
    /// fleet stops the loop and raises the outstanding violations for human review (#29).
    /// Defaults to 1.
    #[serde(default = "default_max_iterations")]
    pub(super) max_iterations: usize,
    /// The project's model tier map: fast/balanced/strongest -> model id.
    /// Serde default fills in the fleet defaults when the field is absent (back-compat).
    #[serde(default)]
    pub(super) tier_map: TierMapView,
    /// Per-step model config for the NON-FLEET AI steps (audit, calibration, research chat,
    /// story authoring, decomposition, escalation, clarification). Serde default fills in
    /// the shipped default model per slot when the field is absent (back-compat).
    #[serde(default)]
    pub(super) step_models: StepModelsView,
    /// The mark of a project locked to the models of its first inspection (#1612).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) inspection_models: Option<camerata_api_types::model_lock::InspectionModelLock>,
    /// Per-project stall-detection thresholds. `#[serde(default)]` so older payloads
    /// that omit the field get the server's built-in defaults.
    #[serde(default)]
    pub(super) stall_thresholds: StallThresholdsView,
    /// L3 agentic code-review gate (R7). Off by default. `#[serde(default)]` so
    /// projects written before this field existed deserialise with the disabled default.
    #[serde(default)]
    pub(super) l3_review: L3ReviewView,
    /// The project's model efficiency profile.
    /// Serde default = Balanced.
    #[serde(default = "default_model_profile_str")]
    pub(super) model_profile: String, // "balanced" | "max_efficiency" | "max_quality" | "custom"
    /// Whether the Designer (vision/multimodal) band is enabled for this project.
    /// Defaults to false (disabled). When true, vision-capable stages are available.
    #[serde(default)]
    pub(super) vision_enabled: bool,
    /// Free-text product brief (#112): the soft context fed into agent grounding. Travels with
    /// the project export. Absent → empty.
    #[serde(default)]
    pub(super) product_brief: String,
    /// Agent operating principles (#112): how-we-work conduct, seeded with defaults + toggleable.
    #[serde(default)]
    pub(super) operating_principles: Vec<OperatingPrincipleView>,
    /// Project memory (#112, Layer 3): the accumulating, human-curated learnings.
    #[serde(default)]
    pub(super) memory: Vec<MemoryEntryView>,
    /// The work hierarchy schema (design-page work-type graph): types + allowed nestings. Edited by
    /// the drag-and-drop builder. Absent → empty (the server seeds a default on the project side).
    #[serde(default)]
    pub(super) hierarchy_schema: HierarchySchemaView,
    /// The project's AI backend (`docs/design/2026-09-22_per-project-backend.md`): the source
    /// of truth for EVERY project-scoped model call (the scan, the alternative-recommendation
    /// pass, the disagreement rescan, and the governed dev loop). Replaces the old
    /// `cli_active: bool` compliance flag. `Cli` (the shared type's `Default` AND serde
    /// default) runs on the operator's Claude Code subscription, no key needed, the
    /// zero-setup path a scan needs to "just work" out of the box. `Api` runs on the
    /// Anthropic API and hard-blocks (never silently falls back to CLI) when no key is
    /// configured, the compliant metered chain for client code. `#[serde(default)]` is what
    /// migrates a project persisted with the old, now-absent `cli_active` field: it
    /// deserializes with no `backend` key present at all, so it lands on the same `Cli`
    /// default as a freshly-created project.
    #[serde(default)]
    pub(super) backend: ProjectBackend,
    /// Who the inspection is for (part of the inspection setup): fills the confidentiality line
    /// on every page and sheet of the export, and a blank one blocks the export. Absent from an
    /// older server -> empty.
    #[serde(default)]
    pub(super) client_name: String,
    /// The project is a client engagement (`camerata_server::client_lock`). Absent → on, the
    /// server's own default for a project persisted before the field existed.
    #[serde(default = "default_client_engagement")]
    pub(super) client_engagement: bool,
    /// The operator's opt-in to run the client's own tooling for this engagement. Absent → off.
    #[serde(default)]
    pub(super) client_tooling_opt_in: bool,
    /// Files excluded by agreement: glob patterns written as `repo-name/path`, one each. The
    /// engine neither reads nor bills a file the list names. Absent from an older payload.
    #[serde(default)]
    pub(super) scan_exclusions: Vec<String>,
    /// The review tree's settings: the escalation rate and floor, the reasons that may exceed
    /// the budget, and the group reviewer's model. Absent from an older server -> the design
    /// values.
    #[serde(default)]
    pub(super) review: camerata_api_types::project::ReviewSettings,
    /// The project's saved limits, raw (#673): the estimate reads each inspection stage's effort
    /// from them, the same settings the run uses (#866). Absent from an older server -> every
    /// limit at its default.
    #[serde(default)]
    pub(super) limits: camerata_api_types::limits::SavedLimits,
    /// The dev run spend limit in cents, read only so the limits resolve as the server resolves
    /// them. Absent -> not set.
    #[serde(default)]
    pub(super) dev_run_spend_limit_cents: Option<u64>,
}

impl ProjectView {
    /// Each inspection stage's effort as the run reads it (`Project::limits`, the same check):
    /// the defaults when no project is loaded, and the sentence naming the setting when a saved
    /// limit cannot be read (the run would refuse to start then, so the estimate does too).
    pub(crate) fn stage_efforts(
        project: Option<&Self>,
    ) -> Result<camerata_api_types::limits::StageEfforts, String> {
        match project {
            None => Ok(camerata_api_types::limits::StageEfforts::default()),
            Some(p) => p
                .limits
                .resolve_for_project(p.dev_run_spend_limit_cents, p.max_iterations)
                .map(|l| l.stage_efforts())
                .map_err(|why| why.sentence),
        }
    }
}

fn default_client_engagement() -> bool {
    true
}

/// One project-memory entry as the BFF reports it (mirrors the server's `MemoryEntry`). Enum-ish
/// fields are plain strings (snake_case) so the UI doesn't need to mirror the server enums.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct MemoryEntryView {
    pub(super) id: String,
    #[serde(default)]
    pub(super) kind: String, // "decision" | "pattern" | "gotcha" | "constraint"
    pub(super) text: String,
    #[serde(default)]
    pub(super) source: String,
    #[serde(default)]
    pub(super) status: String, // "proposed" | "approved" | "archived"
}

/// One agent operating principle as the BFF reports it (mirrors the server's `OperatingPrinciple`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct OperatingPrincipleView {
    pub(super) id: String,
    pub(super) text: String,
    #[serde(default = "default_true_op")]
    pub(super) enabled: bool,
}

fn default_true_op() -> bool {
    true
}

/// One work-item TYPE in a project's hierarchy schema, as the BFF reports it (mirrors the server's
/// `WorkType`). See the epic design page notes §3.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct WorkTypeView {
    pub(super) name: String,
    #[serde(default)]
    pub(super) builtin: bool,
    #[serde(default)]
    pub(super) is_design_root: bool,
}

/// One allowed parent→child nesting (mirrors the server's `TypeRelation`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct TypeRelationView {
    pub(super) parent: String,
    pub(super) child: String,
}

/// A project's WORK HIERARCHY SCHEMA (mirrors the server's `HierarchySchema`): the work-item types
/// this project uses + the allowed parent→child nestings (a DAG). Edited by the drag-and-drop
/// builder and POSTed back whole.
#[derive(Clone, PartialEq, Default, serde::Deserialize, serde::Serialize)]
pub(super) struct HierarchySchemaView {
    #[serde(default)]
    pub(super) types: Vec<WorkTypeView>,
    #[serde(default)]
    pub(super) relations: Vec<TypeRelationView>,
}

/// The default palette the builder offers (the common Scrum/ADO types). A short explanation per type
/// powers the `(i)` hover so people new to the terminology are not lost.
pub(super) const DEFAULT_TYPE_PALETTE: &[(&str, &str)] = &[
    (
        "Initiative",
        "A large, cross-team goal spanning multiple epics; the top of the ladder.",
    ),
    (
        "Epic",
        "A large body of work delivered over multiple sprints, decomposed into features/stories.",
    ),
    (
        "Feature",
        "A shippable capability under an epic; groups the stories that build it.",
    ),
    (
        "Story",
        "A user-facing increment of value, small enough to finish in a sprint.",
    ),
    (
        "Defect",
        "A flaw in delivered work that must be corrected; tracked alongside stories.",
    ),
    (
        "Task",
        "A unit of implementation work under a story; often a technical step.",
    ),
    (
        "Bug",
        "A specific coding error to fix; the smallest defect-style item.",
    ),
];

// ── Pure schema mutations (unit-tested; the component calls these on its working copy) ──────────

/// Add a work type by name if it is not already present. `builtin` marks palette types. Returns
/// `true` if it was added (`false` if it already existed or the name was blank).
pub(super) fn schema_add_type(schema: &mut HierarchySchemaView, name: &str, builtin: bool) -> bool {
    let name = name.trim();
    if name.is_empty() || schema.types.iter().any(|t| t.name == name) {
        return false;
    }
    schema.types.push(WorkTypeView {
        name: name.to_string(),
        builtin,
        is_design_root: false,
    });
    true
}

/// Remove a type AND every relation that references it (so no dangling edges remain).
pub(super) fn schema_remove_type(schema: &mut HierarchySchemaView, name: &str) {
    schema.types.retain(|t| t.name != name);
    schema
        .relations
        .retain(|r| r.parent != name && r.child != name);
}

/// Toggle whether a type may be a design root (the top of a design tree).
pub(super) fn schema_toggle_root(schema: &mut HierarchySchemaView, name: &str) {
    if let Some(t) = schema.types.iter_mut().find(|t| t.name == name) {
        t.is_design_root = !t.is_design_root;
    }
}

/// Whether adding `parent → child` would create a cycle (i.e. `parent` is already reachable FROM
/// `child` through existing relations, so the new edge would close a loop). Keeps the schema a DAG.
fn schema_would_cycle(schema: &HierarchySchemaView, parent: &str, child: &str) -> bool {
    // Can we reach `parent` starting from `child`? If so, parent→child closes a cycle.
    let mut stack = vec![child.to_string()];
    let mut seen = std::collections::HashSet::new();
    while let Some(node) = stack.pop() {
        if node == parent {
            return true;
        }
        if !seen.insert(node.clone()) {
            continue;
        }
        for r in schema.relations.iter().filter(|r| r.parent == node) {
            stack.push(r.child.clone());
        }
    }
    false
}

/// Add an allowed `parent → child` nesting. Returns `Err(reason)` if it would be a self-loop, a
/// duplicate, or would create a cycle; otherwise adds it (auto-adding the child type if the name is
/// a known type not yet in the schema is the caller's job) and returns `Ok(())`.
pub(super) fn schema_add_relation(
    schema: &mut HierarchySchemaView,
    parent: &str,
    child: &str,
) -> Result<(), &'static str> {
    if parent == child {
        return Err("a type cannot nest under itself");
    }
    if schema
        .relations
        .iter()
        .any(|r| r.parent == parent && r.child == child)
    {
        return Err("that nesting already exists");
    }
    if schema_would_cycle(schema, parent, child) {
        return Err("that would create a cycle");
    }
    schema.relations.push(TypeRelationView {
        parent: parent.to_string(),
        child: child.to_string(),
    });
    Ok(())
}

/// Remove an allowed `parent → child` nesting.
pub(super) fn schema_remove_relation(schema: &mut HierarchySchemaView, parent: &str, child: &str) {
    schema
        .relations
        .retain(|r| !(r.parent == parent && r.child == child));
}

/// Save the project's work hierarchy schema (the whole graph) — the drag-and-drop builder's Save.
/// POSTs the schema object directly (the server handler deserializes a `HierarchySchema` body).
pub(super) async fn set_hierarchy_schema(id: &str, schema: &HierarchySchemaView) -> bool {
    reqwest::Client::new()
        .post(format!(
            "{}/api/projects/{}/hierarchy",
            crate::bff_base(),
            id
        ))
        .json(schema)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// UI mirror of `camerata_fleet::tier::TierMap`. Three model-id slots, one per
/// capability band. `fast` and `balanced` are ordered chains (Vec<String>); `strongest`
/// stays a single model. `vision` is an optional chain for the Designer (vision) band.
/// Serde defaults match the fleet defaults.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct TierMapView {
    #[serde(default = "default_fast_chain_str")]
    pub(super) fast: Vec<String>,
    #[serde(default = "default_balanced_chain_str")]
    pub(super) balanced: Vec<String>,
    #[serde(default = "default_strongest_model_str")]
    pub(super) strongest: String,
    /// Model chain for the Designer (vision/multimodal) band. Empty = no model pinned.
    #[serde(default)]
    pub(super) vision: Vec<String>,
}

fn default_fast_chain_str() -> Vec<String> {
    vec!["claude-haiku-5-5".to_string()]
}

fn default_balanced_chain_str() -> Vec<String> {
    vec!["claude-sonnet-5-5".to_string()]
}

fn default_strongest_model_str() -> String {
    "claude-opus-5-5".to_string()
}

impl Default for TierMapView {
    fn default() -> Self {
        Self {
            fast: default_fast_chain_str(),
            balanced: default_balanced_chain_str(),
            strongest: default_strongest_model_str(),
            vision: Vec::new(),
        }
    }
}

fn default_max_iterations() -> usize {
    1
}

fn default_model_profile_str() -> String {
    "balanced".to_string()
}

// `impl Default for Disposition` moved to `camerata_ui_core::triage` alongside `Disposition`
// itself (the orphan rule requires the impl to live in the crate that owns the now-foreign type).

/// Custom-rule helpers for onboarding. `domain` routes a rule: a repo's `owner/repo` =
/// repo-scoped (the "Custom" domain, shown only in that repo's table); `*` = all repos (the
/// "Custom Global" domain, shown everywhere like a project-level rule). `body` is the free-text
/// directive — the architect owns its wording. (Struct defined above; this adds onboarding methods.)
impl CustomRuleView {
    /// True for a Custom Global rule (applies to every repo).
    pub(super) fn is_global(&self) -> bool {
        let d = self.domain.trim();
        d == "*" || d.is_empty()
    }
    /// Stable table id for this custom rule.
    pub(super) fn rule_id(&self) -> String {
        format!("CUSTOM-{}", self.name)
    }
    /// Render as a proposed-rule row so it lives in the table alongside corpus rules. A single
    /// option carries the body, so directive resolution (audit/arm) returns the body, not the
    /// name, and it never reads as "needs a choice".
    pub(super) fn to_proposed(&self, all_repos: &[String]) -> ProposedRuleView {
        let repos = if self.is_global() {
            all_repos.to_vec()
        } else {
            vec![self.domain.clone()]
        };
        ProposedRuleView {
            id: self.rule_id(),
            title: self.name.clone(),
            kind: "review".to_string(),
            enforcement: "prose".to_string(),
            options: vec![RuleOptionView {
                id: "custom".to_string(),
                label: self.name.clone(),
                directive: self.body.clone(),
                why: String::new(),
            }],
            default_option: Some("custom".to_string()),
            decision_question: None,
            decision_why: None,
            scope: "repo-local".to_string(),
            domain: if self.is_global() {
                "Custom Global".to_string()
            } else {
                "Custom".to_string()
            },
            repos,
            placement: "Guidance in AGENTS.md, reviewed at PR (custom · prose)".to_string(),
            finding_count: 0,
            recommended: true,
            // Custom rules are user-authored; they don't go through the corpus grounding
            // ladder. Emit them as `verified` (the architect authored + trusts them) so
            // they show the checkmark badge alongside corpus-verified rules, and
            // is_auto_recommended = true so they are pre-checked on the proposed-rules table.
            is_auto_recommended: true,
            verification: "verified".to_string(),
            sources: Vec::new(),
        }
    }
}
