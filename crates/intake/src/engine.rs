//! The lead-engineer seam: evaluate a Product-Owner [`IntakeForm`] and emit an
//! [`Intake`] (a [`Plan`] when ready, or clarifying questions).
//!
//! Two implementations ship:
//!
//! - [`ClaudeLeadEngineer`] — the REAL evaluation. It spawns a headless
//!   `claude -p` (no governance gate: this is a planning/architecture call, not a
//!   worktree write), asks for a strict-JSON plan over the form, and parses it.
//!   The governance gate is for the BUILDERS; the lead engineer only *plans*.
//! - [`StubLeadEngineer`] — a deterministic, no-network fallback that derives a
//!   plan straight from the form's shape. Used in tests and as the `po-demo`
//!   fallback when the live call fails, so the pipeline always has SOMETHING to
//!   hand the governed fleet.
//!
//! Provider / model / tier live BEHIND this seam (same stance as
//! [`camerata_core::AgentDriver`]). Core never names a model; PO mode names one
//! only in the concrete [`ClaudeLeadEngineer`].
//!
//! ## Staff-engineer behavior (CONSUMER_UX.md §"The lead engineer's behavior")
//!
//! - **Checklist-driven**: [`LeadEngineerResponse`] carries an explicit
//!   [`ChecklistItem`] list so the UI can show progress. Each item is either
//!   `resolved` (the PO answered it) or `open` (still needs a reply).
//! - **Confidence-scored**: a [`ConfidenceScore`] (0–100) rises as checklist
//!   items are resolved. It is the honest signal of "how ready am I to build."
//! - **Proactively suggestive**: [`ProductSuggestion`] carries things the PO did
//!   not think of (admin/RBAC alongside login, soft-delete, audit log, etc.),
//!   explained in plain language.
//! - **Honest about limits**: [`HonestyVerdict`] distinguishes `Proceed` from
//!   `RecommendArchitect` (needs a human in the loop) and `TooComplex` (beyond
//!   Camerata's reach). The clarify driver surfaces these; it never silently falls
//!   back.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::form::IntakeForm;
use crate::plan::{Plan, PlanTask, TaskKind};
use crate::story::StoryId;
use crate::Intake;

// ─── confidence score newtype ─────────────────────────────────────────────────

/// A 0–100 confidence score: how ready the lead engineer is to build well.
///
/// 0 = no idea yet; 100 = fully pinned down. It rises as [`ChecklistItem`]s are
/// resolved. The UI renders it as a progress signal so the PO understands the
/// trade-off of skipping ahead ("lower-confidence build is your call").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConfidenceScore(u8);

impl ConfidenceScore {
    /// Construct a score, clamping to [0, 100].
    pub fn new(raw: u8) -> Self {
        Self(raw.min(100))
    }

    /// The raw value in [0, 100].
    pub fn value(self) -> u8 {
        self.0
    }

    /// Whether the score is high enough to build confidently (>= 80 by
    /// convention; the lead engineer can still ask clarifying questions below
    /// this threshold).
    pub fn is_build_ready(self) -> bool {
        self.0 >= 80
    }
}

// ─── checklist item ───────────────────────────────────────────────────────────

/// One item on the lead engineer's clarification checklist.
///
/// Each item represents something the engineer needs pinned down before it can
/// build well. The UI shows the full list with resolved/open status so the PO
/// can see how close the engineer is to "ready."
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChecklistItem {
    /// Short identifier, stable across turns (e.g. `"auth_model"`,
    /// `"currency"`, `"soft_delete"`). Snake_case; used for dedup and progress
    /// tracking.
    pub id: String,
    /// The plain-language question or concern, written for a non-technical PO.
    pub question: String,
    /// A one-sentence explanation of WHY this matters, so the PO understands
    /// it rather than feeling interrogated.
    pub reason: String,
    /// `true` once the PO has answered this item (resolved by a prior Q&A
    /// round). New items start `false`.
    #[serde(default)]
    pub resolved: bool,
}

impl ChecklistItem {
    /// Construct an open (unresolved) checklist item.
    pub fn open(
        id: impl Into<String>,
        question: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            question: question.into(),
            reason: reason.into(),
            resolved: false,
        }
    }

    /// Construct a resolved checklist item (used in tests / stub completions).
    pub fn resolved(
        id: impl Into<String>,
        question: impl Into<String>,
        reason: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            question: question.into(),
            reason: reason.into(),
            resolved: true,
        }
    }
}

// ─── product suggestion ───────────────────────────────────────────────────────

/// A proactive product-level suggestion the lead engineer raises unprompted.
///
/// These are things a Product Owner would miss (admin panel / RBAC alongside
/// login, soft-delete instead of hard-delete, audit log, etc.), written so a
/// non-technical person understands them. The PO can accept or decline each one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProductSuggestion {
    /// Short identifier (e.g. `"admin_users"`, `"soft_delete"`, `"audit_log"`).
    pub id: String,
    /// The suggestion in plain language, written for a non-technical PO.
    /// Example: "You added login. Apps like this usually also need a place for
    /// an admin to manage users and decide who can do what."
    pub suggestion: String,
    /// The rationale in one sentence, so the PO can decide without needing
    /// engineering context.
    pub rationale: String,
    /// The [`StoryId`](crate::story::StoryId) this suggestion is about, when it
    /// arises from a specific user story (e.g. an "admin area" suggestion that
    /// references the "log in" story). `None` for project-wide suggestions that
    /// do not attach to one story. The UI renders the link so the PO sees WHICH
    /// part of their app the suggestion concerns.
    #[serde(default)]
    pub story_id: Option<StoryId>,
}

impl ProductSuggestion {
    /// Construct a project-wide product suggestion (not tied to one story).
    pub fn new(
        id: impl Into<String>,
        suggestion: impl Into<String>,
        rationale: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            suggestion: suggestion.into(),
            rationale: rationale.into(),
            story_id: None,
        }
    }

    /// Construct a product suggestion that references a specific user story.
    pub fn for_story(
        id: impl Into<String>,
        story_id: StoryId,
        suggestion: impl Into<String>,
        rationale: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            suggestion: suggestion.into(),
            rationale: rationale.into(),
            story_id: Some(story_id),
        }
    }

    /// Attach (or replace) the referenced story id. Builder form.
    pub fn referencing(mut self, story_id: StoryId) -> Self {
        self.story_id = Some(story_id);
        self
    }
}

// ─── honesty verdict ──────────────────────────────────────────────────────────

/// The lead engineer's honest assessment of whether it can build this well.
///
/// This is the "honest about limits" dimension from CONSUMER_UX.md. It is NOT a
/// failure mode — it is a TRUST FEATURE. The UI surfaces each variant plainly:
/// `Proceed` = full speed ahead; `RecommendArchitect` = route to a human;
/// `TooComplex` = plain decline rather than building something fragile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "verdict", rename_all = "snake_case")]
pub enum HonestyVerdict {
    /// The request is well-within Camerata's reach. Build when the checklist
    /// clears (or earlier, at the PO's discretion).
    #[default]
    Proceed,
    /// The app has complexity that warrants a human architect in the loop. The
    /// `reason` field explains why in plain language.
    RecommendArchitect {
        /// Plain-language explanation for the PO.
        reason: String,
    },
    /// The app is beyond what Camerata can build well on its own. The `reason`
    /// field says so plainly, rather than silently building something fragile.
    TooComplex {
        /// Plain-language explanation for the PO.
        reason: String,
    },
}

impl HonestyVerdict {
    /// Whether this verdict permits Camerata to attempt a build (possibly with
    /// lower confidence). `RecommendArchitect` and `TooComplex` do not.
    pub fn can_build(&self) -> bool {
        matches!(self, HonestyVerdict::Proceed)
    }
}

// ─── lead engineer response ───────────────────────────────────────────────────

/// The full, rich response from a lead engineer evaluation — everything the UI
/// needs to render the clarify step as described in CONSUMER_UX.md §2.
///
/// This is what a single `evaluate` call returns INSIDE the outer [`Intake`]
/// enum. The [`Intake`] variants then wrap or unwrap it:
///
/// - [`Intake::Ready`] — `LeadEngineerResponse` with a `Plan` AND a completed
///   checklist and full confidence.
/// - [`Intake::NeedsClarification`] — `LeadEngineerResponse` with open items,
///   the questions to ask next, and the current confidence.
/// - [`Intake::RecommendArchitect`] / [`Intake::TooComplex`] — honest limits.
///
/// Fields:
/// - `checklist`: the running list of things the engineer needs pinned down.
/// - `confidence`: the current confidence score (rises as checklist fills).
/// - `suggestions`: proactive product-level suggestions.
/// - `verdict`: the honesty assessment.
/// - `questions`: the subset of open checklist items turned into PO-facing
///   questions for this turn (empty when `Ready`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeadEngineerResponse {
    /// The running checklist of things the engineer needs to know.
    pub checklist: Vec<ChecklistItem>,
    /// Current confidence (0–100). Rises as the checklist fills.
    pub confidence: ConfidenceScore,
    /// Product-level suggestions the PO did not think of.
    #[serde(default)]
    pub suggestions: Vec<ProductSuggestion>,
    /// Honesty assessment: whether Camerata can build this well.
    #[serde(default)]
    pub verdict: HonestyVerdict,
    /// The questions to show the PO on this turn (subset of open checklist
    /// items). Empty when the engineer is ready to build.
    #[serde(default)]
    pub questions: Vec<String>,
}

impl LeadEngineerResponse {
    /// How many checklist items are resolved.
    pub fn resolved_count(&self) -> usize {
        self.checklist.iter().filter(|i| i.resolved).count()
    }

    /// How many checklist items are still open.
    pub fn open_count(&self) -> usize {
        self.checklist.iter().filter(|i| !i.resolved).count()
    }

    /// Whether all checklist items are resolved.
    pub fn checklist_complete(&self) -> bool {
        self.checklist.iter().all(|i| i.resolved)
    }
}

// ─── errors ───────────────────────────────────────────────────────────────────

/// Errors from running a lead engineer over a form (RUST-DOMAIN-4 / -6).
#[derive(Debug, Error)]
pub enum LeadEngineerError {
    /// The `claude` process could not be spawned.
    #[error("failed to spawn `claude`: {0}")]
    Spawn(#[source] std::io::Error),

    /// `claude -p` exited non-zero.
    #[error("`claude -p` exited with status {status}: {stderr}")]
    NonZeroExit { status: String, stderr: String },

    /// The CLI's outer JSON envelope did not parse.
    #[error("could not parse `claude -p` JSON envelope: {0}")]
    ParseEnvelope(#[source] serde_json::Error),

    /// The model's inner `result` text was not the JSON plan we asked for.
    #[error("lead engineer did not return a parseable plan: {0}")]
    ParsePlan(String),
}

/// LEAD-ENGINEER SEAM — evaluate a PO form and produce an [`Intake`].
///
/// This is the PO-mode entry point: it is to the intake form what the
/// investigation agent is to a Story in architect mode. It returns an [`Intake`]
/// so a future multi-turn clarify loop can branch on
/// [`Intake::NeedsClarification`]; V1 drives the [`Intake::Ready`] arm.
// Written in the form `#[async_trait]` expands to, so implementations keep using the
// macro unchanged. Declaring it with the macro adds a bare `#[must_use]` to each method,
// which clippy (Rust 1.99+) reports as `double_must_use`: the boxed future is already
// `#[must_use]`.
pub trait LeadEngineer: Send + Sync {
    /// Evaluate `form` and return either a buildable plan or clarifying
    /// questions.
    fn evaluate<'life0, 'life1, 'async_trait>(
        &'life0 self,
        form: &'life1 IntakeForm,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<Intake, LeadEngineerError>>
                + Send
                + 'async_trait,
        >,
    >
    where
        'life0: 'async_trait,
        'life1: 'async_trait,
        Self: 'async_trait;
}

// ─── deterministic fallback ──────────────────────────────────────────────────

/// A deterministic, no-network lead engineer.
///
/// It derives a plan directly from the form's shape: one backend task (the
/// entity types) plus one test task. It never asks clarifying questions — it is
/// the fallback that guarantees the PO pipeline always has a plan to build, even
/// when the live model call is unavailable. This is honest: when `po-demo`
/// reports it fell back to the stub, that is a real signal that the live
/// evaluation did not happen, not a faked success.
///
/// The stub also produces a deterministic [`LeadEngineerResponse`] (checklist,
/// confidence, suggestions) so tests for the new staff-engineer behavior do not
/// require a network call.
#[derive(Debug, Default, Clone)]
pub struct StubLeadEngineer;

impl StubLeadEngineer {
    /// Construct the stub lead engineer.
    pub fn new() -> Self {
        Self
    }

    /// The deterministic plan derived from a form. Public so `po-demo` can build
    /// the exact same fleet tasks whether the plan came from the model or the
    /// stub (the governed fleet consumes a `Plan`, not a `LeadEngineer`).
    pub fn plan_for(form: &IntakeForm) -> Plan {
        let entity_names: Vec<&str> = form.entities.iter().map(|e| e.name.as_str()).collect();
        let entities_joined = entity_names.join(", ");

        let backend = PlanTask {
            role: "Implementer".to_string(),
            kind: TaskKind::Backend,
            description: format!(
                "Define the core domain types for the {app} app: {entities}. \
                 For each entity, a public Rust struct with the listed fields. \
                 Plain library Rust, no tests.",
                app = form.app_name,
                entities = entities_joined,
            ),
        };
        let test = PlanTask {
            role: "Tester".to_string(),
            kind: TaskKind::Test,
            description: format!(
                "Add a `#[cfg(test)]` module that constructs each of \
                 [{entities}] and asserts the fields round-trip.",
                entities = entities_joined,
            ),
        };

        Plan {
            app_name: form.app_name.clone(),
            summary: format!(
                "Bespoke CRUD app '{app}': {n} entity(ies) ({entities}) with \
                 {v} view(s). Backend domain types first, then tests.",
                app = form.app_name,
                n = form.entities.len(),
                entities = entities_joined,
                v = form.views.len(),
            ),
            tasks: vec![backend, test],
        }
    }

    /// Build the deterministic [`LeadEngineerResponse`] the stub attaches to
    /// every [`Intake::Ready`] result. The checklist is fully resolved (the stub
    /// never asks questions), confidence is 90, and suggestions are derived from
    /// the form shape (e.g. a login suggestion when no auth role is declared).
    ///
    /// Public so tests can assert against the exact stub response shape without
    /// going through `evaluate`.
    pub fn response_for(form: &IntakeForm) -> LeadEngineerResponse {
        let entity_names: Vec<&str> = form.entities.iter().map(|e| e.name.as_str()).collect();

        // Deterministic checklist — two items, both pre-resolved (stub is already
        // "sure").
        let checklist = vec![
            ChecklistItem::resolved(
                "entity_scope",
                format!(
                    "Which entities does the app track? (Found: {})",
                    entity_names.join(", ")
                ),
                "The entity list is the spine of the data model.",
            ),
            ChecklistItem::resolved(
                "user_roles",
                "Who are the kinds of people that use the app?",
                "User roles drive access control and the navigation structure.",
            ),
        ];

        // Proactive suggestions derived from form shape.
        let mut suggestions: Vec<ProductSuggestion> = Vec::new();

        let has_auth_role = form.roles.iter().any(|r| {
            let name = r.name.to_lowercase();
            name.contains("admin") || name.contains("owner") || name.contains("member")
        });
        if has_auth_role {
            suggestions.push(ProductSuggestion::new(
                "admin_users",
                "You have roles that imply login. Apps like this usually also need a place \
                 for an admin to manage users and decide who can do what. Want me to include \
                 a simple users-and-permissions area?",
                "Without an admin panel, adding or removing users requires direct database \
                 access, which is not workable for a real app.",
            ));
        }

        let has_removable = form.entities.iter().any(|e| e.capabilities.can_remove);
        if has_removable {
            suggestions.push(ProductSuggestion::new(
                "soft_delete",
                "You have entities that can be removed. Should removed items disappear \
                 permanently, or should they be hidden but recoverable (soft delete)?",
                "Permanent deletion is irreversible. Soft-delete lets you or the PO restore \
                 an item that was removed by accident.",
            ));
        }

        LeadEngineerResponse {
            checklist,
            confidence: ConfidenceScore::new(90),
            suggestions,
            verdict: HonestyVerdict::Proceed,
            questions: vec![], // stub is always ready; no questions.
        }
    }
}

#[async_trait]
impl LeadEngineer for StubLeadEngineer {
    async fn evaluate(&self, form: &IntakeForm) -> Result<Intake, LeadEngineerError> {
        Ok(Intake::Ready {
            plan: Self::plan_for(form),
            response: Self::response_for(form),
        })
    }
}

// ─── the real Claude lead engineer ───────────────────────────────────────────

/// The fallback model id the live lead-engineer call uses when no model is
/// configured by the caller. Matches the server catalog's `DEFAULT_MODEL`
/// (`camerata_server::llm::DEFAULT_MODEL`); kept in sync manually — both must
/// name the same id so the server default and the CLI fallback agree. Behind
/// the seam: only this concrete type names a model.
///
/// Callers that want a different model should use [`ClaudeLeadEngineer::with_model`]
/// (the open project's setting). The environment is never consulted.
pub const DEFAULT_LEAD_ENGINEER_MODEL: &str = "claude-sonnet-5-5";

/// The read-only built-in tools the ungoverned planning calls (lead engineer + refinement
/// reviewer) allow so the agent can SCAN the bound repo on demand. These cannot mutate the
/// repo, so offering them adds NO write path to a call that has no gateway and no write tool.
/// Kept in sync with `camerata_agent::READONLY_BUILTINS` (the governed agents' read set).
pub const READ_ONLY_TOOLS: &[&str] = &["Read", "Glob", "Grep", "LS"];

/// The REAL lead engineer: a headless `claude -p` call that evaluates the form
/// as a staff engineer and returns a strict-JSON [`ModelOutput`] (checklist,
/// confidence, suggestions, honesty verdict, and optionally a plan).
///
/// No governance gate is involved — this is a planning call that writes nothing
/// to the worktree. (The gate governs the BUILDERS, which run later in the
/// governed fleet.) The call is constrained to be read-only and JSON-only.
#[derive(Debug, Clone)]
pub struct ClaudeLeadEngineer {
    model: String,
    /// The PROJECT-GROUNDING block (repo digest + rule context) injected into the prompt.
    /// THE INVARIANT: every in-project agent is grounded in the real repo + rules. The
    /// digest is the cheap always-on baseline; on-demand full-repo read (below) is the
    /// authoritative window. Set via [`Self::with_grounding`]; `None` = ungrounded.
    grounding: Option<String>,
    /// The active project's local repo clone. When set, the planning call runs WITH this
    /// directory as its cwd + `--add-dir` and the read-only built-ins (Read/Grep/Glob/LS)
    /// enabled, so the lead engineer can SCAN ANY FILE in the repo while planning — not just
    /// the digest. THE INVARIANT: on-demand full-repo read for every in-project agent. This
    /// is READ-ONLY: this is a planning call with NO write tools and NO governance gateway,
    /// so it writes nothing. `None` = no repo bound (digest-only, e.g. a generic CLI demo).
    repo_dir: Option<std::path::PathBuf>,
    /// ADDITIONAL local repo clones the lead engineer may READ — the OTHER repos in the
    /// active project (a project has MULTIPLE repos). Each is added as its own read-only
    /// `--add-dir` on top of `repo_dir` (the cwd), so planning can scan ACROSS all the
    /// project's repos. READ-ONLY, same posture as `repo_dir`. Empty = primary repo only.
    extra_repo_dirs: Vec<std::path::PathBuf>,
}

impl Default for ClaudeLeadEngineer {
    fn default() -> Self {
        Self::new()
    }
}

/// The shape the model must return from a single `claude -p` call.
///
/// This is the internal deserialization target; the public API surfaces
/// [`Intake`] + [`LeadEngineerResponse`].
#[derive(Debug, Clone, Deserialize)]
struct ModelOutput {
    /// The app name (echoed or normalized from the form).
    app_name: String,
    /// A one-paragraph engineering summary.
    summary: String,
    /// The ordered build tasks. Empty when `needs_clarification` is true or when
    /// the verdict is `recommend_architect` / `too_complex`.
    #[serde(default)]
    tasks: Vec<crate::plan::PlanTask>,
    /// Whether the model wants clarification before committing to a plan.
    #[serde(default)]
    needs_clarification: bool,
    /// The clarify-turn questions for the PO (present when
    /// `needs_clarification` is true).
    #[serde(default)]
    questions: Vec<String>,
    /// The running checklist of things the model needs to know.
    #[serde(default)]
    checklist: Vec<ChecklistItem>,
    /// Confidence score 0–100.
    #[serde(default)]
    confidence: u8,
    /// Proactive product-level suggestions.
    #[serde(default)]
    suggestions: Vec<ProductSuggestion>,
    /// The honesty verdict.
    #[serde(default)]
    verdict: HonestyVerdict,
}

/// The prompt as it is handed to `claude -p`: through the model-input chokepoint
/// (`camerata_secrets::model_input`), so nothing handed to a model carries a raw secret.
pub(crate) fn stdin_prompt(prompt: &str) -> String {
    camerata_secrets::model_input::redact_for_model(prompt).into_owned()
}

/// Run a `claude -p` command to completion with `prompt` on its stdin. The prompt is not an
/// argument because the OS caps the argument list (macOS `ARG_MAX`, about 1 MB) and a prompt
/// that carries a large grounding block exceeds it ("Argument list too long"). The write runs on
/// its own task so a child that answers before it has read everything cannot block on a full
/// pipe. A write that ends early fails the call when the child exited successfully (its answer is
/// to a truncated prompt); a child that exited with a failure is reported by its exit status.
/// The child starts through the process tree (#867): a cancelled call stops it and every tool it
/// started.
pub(crate) async fn output_with_prompt(
    mut cmd: tokio::process::Command,
    prompt: &str,
) -> std::io::Result<std::process::Output> {
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = camerata_process_tree::TreeCommand::spawn_tree(&mut cmd)?;
    // Dropped (so aborted) on every way out of this function, a cancelled call included.
    let writer = child.take_stdin().map(|stdin| {
        camerata_api_types::claude_cli::PromptWriter::start(
            stdin,
            stdin_prompt(prompt).into_bytes(),
        )
    });
    let out = child.wait_with_output().await?;
    // Any write failure (a broken pipe, the child closing its input early, included) means the
    // prompt did not arrive whole: a child that exited successfully fails the call rather than
    // return the answer to a truncated prompt; a failed exit is explained by its own status.
    if let Some(writer) = writer {
        if let Err(e) = writer.finish().await {
            eprintln!("[camerata-intake] writing the prompt to the claude CLI failed: {e}");
            if out.status.success() {
                return Err(e);
            }
        }
    }
    Ok(out)
}

impl ClaudeLeadEngineer {
    /// The `claude -p` command for one planning call (everything except the spawn), so the exact
    /// argument list is testable without a `claude` binary. The prompt is not in it: it goes to
    /// the child on stdin (see [`output_with_prompt`]).
    fn build_command(&self) -> tokio::process::Command {
        // A READ-ONLY, JSON-output, ungoverned planning call. There is NO MCP gateway and
        // NO write tools — the lead engineer reasons and plans, it does not build. THE
        // INVARIANT: when a repo clone is bound, the call runs WITH it as cwd + `--add-dir`
        // and the read-only built-ins (Read/Grep/Glob/LS) enabled, so the engineer can scan
        // ANY file in the real codebase while planning, not just the inlined digest. Reads
        // are inherently safe here: no write/exec tool is offered, so this adds no write path.
        let program = camerata_api_types::claude_cli::claude_program();
        let mut cmd = tokio::process::Command::new(program);
        // The subscription CLI must never inherit an API key from the parent's `.env`.
        camerata_api_types::claude_cli::scrub_anthropic_key_env(cmd.as_std_mut());
        // The model-input chokepoint (`camerata_secrets::model_input`): nothing handed to a model
        // carries a raw secret, and the prompt reaches `claude -p` on stdin.
        cmd.arg("-p")
            .arg("--model")
            .arg(&self.model)
            // The closed list: with permissions skipped, `--allowedTools` alone leaves every
            // other built-in in the session. No MCP server is loaded either.
            .arg("--tools")
            .arg(READ_ONLY_TOOLS.join(","))
            .arg("--strict-mcp-config")
            .arg("--allowedTools")
            .arg(READ_ONLY_TOOLS.join(" "))
            .arg("--dangerously-skip-permissions")
            .arg("--output-format")
            .arg("json");
        // Isolation: the repo as cwd when bound, else an empty engine-owned directory; never the
        // launcher's directory, and no project settings or operator memory.
        camerata_api_types::claude_cli::isolate_claude_call(
            cmd.as_std_mut(),
            self.repo_dir.as_deref(),
        );
        if let Some(dir) = &self.repo_dir {
            cmd.arg("--add-dir").arg(dir);
            // MULTI-REPO READ: add each OTHER project-repo clone as its own read-only
            // `--add-dir` so the lead engineer can scan across all the project's repos.
            // READ-only — no write tool is offered. Skip any that duplicate the cwd.
            for extra in &self.extra_repo_dirs {
                if extra != dir {
                    cmd.arg("--add-dir").arg(extra);
                }
            }
        }
        cmd
    }

    /// Construct on the built-in [`DEFAULT_LEAD_ENGINEER_MODEL`]; the environment is never
    /// read. Use
    /// [`Self::with_model`] when the caller supplies an explicit model id (e.g.
    /// from the server's `/api/models` catalog or a per-project config).
    pub fn new() -> Self {
        Self {
            model: DEFAULT_LEAD_ENGINEER_MODEL.to_string(),
            grounding: None,
            repo_dir: None,
            extra_repo_dirs: Vec::new(),
        }
    }

    /// Construct with an explicit model id (e.g. from the server model catalog
    /// or a per-form UI picker). Blank ids are treated as the default.
    pub fn with_model(model: impl Into<String>) -> Self {
        let m = model.into();
        if m.trim().is_empty() {
            Self::new()
        } else {
            Self {
                model: m,
                grounding: None,
                repo_dir: None,
                extra_repo_dirs: Vec::new(),
            }
        }
    }

    /// Attach the project-grounding block (repo digest + rule context). Builder-style so it
    /// chains off `new`/`with_model`. An empty/blank block is treated as `None`.
    pub fn with_grounding(mut self, grounding: impl Into<String>) -> Self {
        let g = grounding.into();
        self.grounding = if g.trim().is_empty() { None } else { Some(g) };
        self
    }

    /// Bind the active project's local repo clone so the planning call can READ any file in
    /// it on demand (cwd + `--add-dir` + read-only built-ins). Builder-style. THE INVARIANT:
    /// on-demand full-repo read for every in-project agent. READ-ONLY — this is a planning
    /// call with no write tools and no gateway, so binding a repo adds no write path.
    pub fn with_repo_dir(mut self, repo_dir: impl Into<std::path::PathBuf>) -> Self {
        self.repo_dir = Some(repo_dir.into());
        self
    }

    /// Bind ALL the active project's local repo clones (a project has MULTIPLE repos). The
    /// FIRST becomes the cwd + primary `--add-dir` (like [`Self::with_repo_dir`]); every other
    /// is added as its own read-only `--add-dir`, so planning can scan ACROSS every repo.
    /// Builder-style. READ-ONLY — no write tools, no gateway. Empty input clears the binding.
    pub fn with_repo_dirs(mut self, dirs: impl IntoIterator<Item = std::path::PathBuf>) -> Self {
        let mut iter = dirs.into_iter();
        match iter.next() {
            Some(primary) => {
                self.repo_dir = Some(primary);
                self.extra_repo_dirs = iter.collect();
            }
            None => {
                self.repo_dir = None;
                self.extra_repo_dirs = Vec::new();
            }
        }
        self
    }

    /// Build the prompt that asks the model to act as a staff engineer: maintain
    /// a checklist, score confidence, raise product-level suggestions, and
    /// honestly flag architect-needed / too-complex situations.
    ///
    /// Pure + public so it is unit-testable without spawning a process, and so
    /// the demo can show exactly what the lead engineer was asked.
    pub fn build_prompt(form: &IntakeForm, grounding: Option<&str>) -> String {
        // GROUNDING (the invariant): prepend the project's repo + rule digest so the lead
        // engineer plans against the ACTUAL codebase, not a generic CRUD app. Without it
        // this agent is blind and asks context-less questions (e.g. about auth for a
        // no-auth app). Empty/absent = ungrounded (generic CLI demo with no repo).
        let grounding_block = match grounding {
            Some(g) if !g.trim().is_empty() => format!("{}\n\n", g.trim()),
            _ => String::new(),
        };
        format!(
            "You are a STAFF LEAD ENGINEER evaluating a Product Owner's intake \
             form for a small bespoke CRUD app. Act as an experienced Staff \
             Engineer would in a planning session: maintain a checklist of what \
             you still need to know, score your own confidence, proactively raise \
             product-level additions the PO did not think of, and be honest when \
             the request is beyond what a governed agent team can build well.\n\n\
             {grounding_block}\
             === INTAKE FORM ===\n{brief}\n\
             === END FORM ===\n\n\
             === YOUR JOB ===\n\
             1. CHECKLIST: Identify every gap, contradiction, and unstated \
                assumption. For each, produce a checklist item with an `id` \
                (snake_case, stable across turns), a plain-language `question` \
                for the PO, and a one-sentence `reason` explaining why it matters. \
                Mark items `resolved: true` if the form or prior Q&A already \
                answered them.\n\
             2. CONFIDENCE: Score your confidence 0–100 based on how many \
                checklist items are resolved. 0 = no idea; 100 = fully pinned \
                down. A score >= 80 means you are ready to build.\n\
             3. SUGGESTIONS: Raise product-level things the PO almost certainly \
                needs but did not ask for. Example: if they added login, suggest an \
                admin users-and-permissions area. Explain each suggestion in plain \
                language the PO understands without technical context.\n\
             4. VERDICT: Decide honestly — \"proceed\" (within Camerata's reach), \
                \"recommend_architect\" (real architectural complexity needing a \
                human in the loop), or \"too_complex\" (beyond Camerata's reach \
                entirely). Include a plain-language `reason` for non-proceed \
                verdicts.\n\
             5. PLAN: If confidence >= 80 AND verdict is \"proceed\", output a \
                build plan with ordered tasks. Otherwise leave `tasks` empty and \
                set `needs_clarification: true` with the open questions.\n\n\
             === OUTPUT FORMAT ===\n\
             Output ONLY a single JSON object (no prose, no markdown fences):\n\
             {{\n\
             \x20 \"app_name\": string,\n\
             \x20 \"summary\": string,\n\
             \x20 \"needs_clarification\": boolean,\n\
             \x20 \"questions\": [string],\n\
             \x20 \"checklist\": [\n\
             \x20   {{ \"id\": string, \"question\": string, \"reason\": string, \
                       \"resolved\": boolean }}\n\
             \x20 ],\n\
             \x20 \"confidence\": number,\n\
             \x20 \"suggestions\": [\n\
             \x20   {{ \"id\": string, \"suggestion\": string, \"rationale\": string }}\n\
             \x20 ],\n\
             \x20 \"verdict\": {{ \"verdict\": \"proceed\" }}\n\
             \x20   | {{ \"verdict\": \"recommend_architect\", \"reason\": string }}\n\
             \x20   | {{ \"verdict\": \"too_complex\", \"reason\": string }},\n\
             \x20 \"tasks\": [\n\
             \x20   {{ \"role\": string, \"kind\": \"database\"|\"backend\"|\"frontend\"|\"test\",\n\
             \x20      \"description\": string }}\n\
             \x20 ]\n\
             }}\n\n\
             Keep plans small and CRUD-shaped. Each task description must be \
             precise enough for a single governed agent. Output the JSON object \
             and nothing else.",
            brief = form.brief(),
        )
    }

    /// Parse the model's inner `result` text into an [`Intake`]. The model is
    /// asked for a bare JSON object; we tolerate it being wrapped in prose or a
    /// ```json fence by extracting the first balanced `{...}` span.
    ///
    /// Public + pure so the parsing contract is unit-tested directly (no process).
    pub fn parse_response(result_text: &str) -> Result<Intake, LeadEngineerError> {
        let json = extract_json_object(result_text).ok_or_else(|| {
            LeadEngineerError::ParsePlan(format!(
                "no JSON object found in model output: {}",
                truncate(result_text, 200)
            ))
        })?;
        let output: ModelOutput = serde_json::from_str(json).map_err(|e| {
            LeadEngineerError::ParsePlan(format!("{e}; raw: {}", truncate(json, 200)))
        })?;

        let response = LeadEngineerResponse {
            checklist: output.checklist,
            confidence: ConfidenceScore::new(output.confidence),
            suggestions: output.suggestions,
            verdict: output.verdict.clone(),
            questions: output.questions.clone(),
        };

        // Honesty short-circuits: surface non-proceed verdicts immediately.
        match &output.verdict {
            HonestyVerdict::RecommendArchitect { reason } => {
                return Ok(Intake::RecommendArchitect {
                    reason: reason.clone(),
                    response,
                });
            }
            HonestyVerdict::TooComplex { reason } => {
                return Ok(Intake::TooComplex {
                    reason: reason.clone(),
                    response,
                });
            }
            HonestyVerdict::Proceed => {}
        }

        if output.needs_clarification || output.tasks.is_empty() {
            if output.questions.is_empty() {
                return Err(LeadEngineerError::ParsePlan(
                    "model set needs_clarification but supplied no questions".to_string(),
                ));
            }
            return Ok(Intake::NeedsClarification {
                questions: output.questions,
                response,
            });
        }

        let plan = Plan {
            app_name: output.app_name,
            summary: output.summary,
            tasks: output.tasks,
        };
        if !plan.is_buildable() {
            return Err(LeadEngineerError::ParsePlan(
                "model returned a plan with zero tasks".to_string(),
            ));
        }
        Ok(Intake::Ready { plan, response })
    }

    /// Back-compat alias: parse a bare plan from text (used in existing tests
    /// that pre-date the staff-engineer shape). Wraps the result in a minimal
    /// `LeadEngineerResponse` with no checklist, 100 confidence, no suggestions.
    pub fn parse_plan(result_text: &str) -> Result<Intake, LeadEngineerError> {
        // Try the new rich format first.
        if let Ok(intake) = Self::parse_response(result_text) {
            return Ok(intake);
        }
        // Fall back to bare Plan JSON (the old format, for backward-compat tests).
        let json = extract_json_object(result_text).ok_or_else(|| {
            LeadEngineerError::ParsePlan(format!(
                "no JSON object found in model output: {}",
                truncate(result_text, 200)
            ))
        })?;
        let plan: Plan = serde_json::from_str(json).map_err(|e| {
            LeadEngineerError::ParsePlan(format!("{e}; raw: {}", truncate(json, 200)))
        })?;
        if !plan.is_buildable() {
            return Err(LeadEngineerError::ParsePlan(
                "model returned a plan with zero tasks".to_string(),
            ));
        }
        Ok(Intake::Ready {
            plan,
            response: LeadEngineerResponse {
                checklist: vec![],
                confidence: ConfidenceScore::new(100),
                suggestions: vec![],
                verdict: HonestyVerdict::Proceed,
                questions: vec![],
            },
        })
    }
}

#[async_trait]
impl LeadEngineer for ClaudeLeadEngineer {
    async fn evaluate(&self, form: &IntakeForm) -> Result<Intake, LeadEngineerError> {
        let prompt = Self::build_prompt(form, self.grounding.as_deref());

        let out = output_with_prompt(self.build_command(), &prompt)
            .await
            .map_err(LeadEngineerError::Spawn)?;

        if !out.status.success() {
            return Err(LeadEngineerError::NonZeroExit {
                status: out.status.to_string(),
                stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            });
        }

        let envelope: serde_json::Value =
            serde_json::from_slice(&out.stdout).map_err(LeadEngineerError::ParseEnvelope)?;
        // The `result` field must be a JSON string. A missing or non-string value
        // means the CLI returned an unexpected envelope shape; surface that clearly
        // rather than silently passing an empty string to parse_response (which
        // would produce a confusing "no JSON object found" error instead).
        let result_text = envelope["result"].as_str().ok_or_else(|| {
            LeadEngineerError::ParsePlan(format!(
                "`claude -p` envelope is missing the `result` string field; \
                 got: {}",
                truncate(&envelope.to_string(), 200)
            ))
        })?;
        Self::parse_response(result_text)
    }
}

// ─── helpers ─────────────────────────────────────────────────────────────────

/// Extract the first balanced top-level `{...}` JSON object span from `s`,
/// tolerating surrounding prose or a ```json fence. Returns the substring (not a
/// parsed value) so the caller can deserialize into a typed [`Plan`].
fn extract_json_object(s: &str) -> Option<&str> {
    let start = s.find('{')?;
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, ch) in s[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&s[start..=start + i]);
                }
            }
            _ => {}
        }
    }
    None
}

/// Truncate `s` to at most `n` chars for bounded error messages.
fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        let truncated: String = s.chars().take(n).collect();
        format!("{truncated}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::form::IntakeForm;

    #[test]
    fn read_only_tools_are_read_class_only_no_writers() {
        // The planning calls offer ONLY read-class built-ins so they can scan the repo;
        // no write/exec/spawn tool may be present (these calls have no gateway either).
        for t in READ_ONLY_TOOLS {
            assert!(
                ["Read", "Glob", "Grep", "LS"].contains(t),
                "unexpected tool {t}"
            );
        }
        for forbidden in ["Write", "Edit", "Bash", "Task", "MultiEdit", "NotebookEdit"] {
            assert!(
                !READ_ONLY_TOOLS.contains(&forbidden),
                "{forbidden} must never be in the planning read-tool set"
            );
        }
    }

    /// Nothing sent to a model contains a raw secret: the prompt reaches `claude -p` on stdin,
    /// so it is redacted on its way there, and it is not in the argv at all.
    #[test]
    fn the_prompt_handed_to_claude_carries_no_raw_secret() {
        let planted =
            camerata_secrets::fixtures::planted(camerata_secrets::SecretShape::StripeLiveSecretKey);
        let cmd = ClaudeLeadEngineer::new().build_command();
        let argv: Vec<String> = cmd
            .as_std()
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            !argv.iter().any(|a| a.starts_with("Review this.")),
            "the prompt must not ride in the claude argv: {argv:?}"
        );
        let prompt = stdin_prompt(&format!("Review this. The config says {}.", planted.text));
        assert!(
            !prompt.contains(&planted.value),
            "a secret value reached the claude stdin"
        );
        assert!(prompt.starts_with("Review this."), "{prompt:?}");
    }

    /// The session has the read-only built-ins and no other tool, whatever the CLI ships.
    #[test]
    fn the_tools_of_the_call_are_a_closed_read_only_list() {
        for cmd in [
            ClaudeLeadEngineer::new().build_command(),
            ClaudeLeadEngineer::new()
                .with_repo_dir("/tmp/repo")
                .build_command(),
        ] {
            let args: Vec<String> = cmd
                .as_std()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            let at = args.iter().position(|a| a == "--tools");
            assert_eq!(
                at.map(|i| args[i + 1].as_str()),
                Some("Read,Glob,Grep,LS"),
                "{args:?}"
            );
            assert!(args.iter().any(|a| a == "--strict-mcp-config"), "{args:?}");
        }
    }

    /// The planning call is isolated from the launcher: with no repo it runs in the engine's
    /// empty directory; with a repo it keeps that repo; both leave project settings and the
    /// operator's memory out.
    #[test]
    fn the_planning_call_is_isolated_from_the_launcher() {
        let argv = |cmd: &tokio::process::Command| -> Vec<String> {
            cmd.as_std()
                .get_args()
                .map(|a| a.to_string_lossy().into_owned())
                .collect()
        };
        let bare = ClaudeLeadEngineer::new().build_command();
        assert_eq!(
            bare.as_std().get_current_dir(),
            Some(camerata_api_types::claude_cli::engine_empty_cwd().as_path())
        );
        let bound = ClaudeLeadEngineer::new()
            .with_repo_dir("/Users/auditor/clients/acme")
            .build_command();
        assert_eq!(
            bound.as_std().get_current_dir(),
            Some(std::path::Path::new("/Users/auditor/clients/acme"))
        );
        for cmd in [&bare, &bound] {
            let args = argv(cmd);
            let at = args.iter().position(|a| a == "--setting-sources");
            assert_eq!(at.map(|i| args[i + 1].as_str()), Some("user"), "{args:?}");
            assert!(cmd
                .as_std()
                .get_envs()
                .any(|(k, v)| k == "CLAUDE_CODE_DISABLE_AUTO_MEMORY" && v.is_some()));
        }
    }

    #[test]
    fn with_repo_dir_binds_the_repo_for_on_demand_read() {
        let le = ClaudeLeadEngineer::new().with_repo_dir("/tmp/repo");
        assert_eq!(
            le.repo_dir.as_deref(),
            Some(std::path::Path::new("/tmp/repo"))
        );
        // Default (no repo) leaves it unbound (digest-only fallback).
        assert!(ClaudeLeadEngineer::new().repo_dir.is_none());
    }

    #[tokio::test]
    async fn stub_produces_a_buildable_plan_for_the_sample_form() {
        let form = IntakeForm::sample_app();
        let intake = StubLeadEngineer::new().evaluate(&form).await.unwrap();
        assert!(intake.is_ready());
        let plan = intake.plan().unwrap();
        assert!(plan.is_buildable());
        assert_eq!(plan.app_name, "expense-tracker");
        // Backend task then test task.
        assert_eq!(plan.tasks.len(), 2);
        assert!(plan.tasks[0].description.contains("Expense"));
        assert!(plan.summary.contains("Expense"));
    }

    #[tokio::test]
    async fn stub_response_has_checklist_confidence_and_suggestions() {
        let form = IntakeForm::sample_app();
        let intake = StubLeadEngineer::new().evaluate(&form).await.unwrap();
        let response = intake.response();
        // Stub always produces confidence 90.
        assert_eq!(response.confidence.value(), 90);
        // All checklist items pre-resolved.
        assert!(!response.checklist.is_empty());
        assert!(response.checklist.iter().all(|i| i.resolved));
        // Proceed verdict.
        assert!(matches!(response.verdict, HonestyVerdict::Proceed));
        // Suggestions include admin_users (Owner role in sample_app).
        assert!(
            response.suggestions.iter().any(|s| s.id == "admin_users"),
            "expected admin_users suggestion for Owner role"
        );
    }

    #[tokio::test]
    async fn stub_can_build_check() {
        let form = IntakeForm::sample_app();
        let intake = StubLeadEngineer::new().evaluate(&form).await.unwrap();
        assert!(intake.can_build());
    }

    #[test]
    fn prompt_injects_grounding_when_supplied() {
        let form = IntakeForm::sample_app();
        let grounding = "=== PROJECT GROUNDING ===\nLanguages: Rust\nFrameworks: Axum, SQLx\n";
        let prompt = ClaudeLeadEngineer::build_prompt(&form, Some(grounding));
        assert!(prompt.contains("PROJECT GROUNDING"));
        assert!(prompt.contains("Axum, SQLx"));
        assert!(prompt.contains("expense-tracker"));
        let bare = ClaudeLeadEngineer::build_prompt(&form, None);
        assert!(!bare.contains("PROJECT GROUNDING"));
        assert!(bare.contains("expense-tracker"));
        assert_eq!(ClaudeLeadEngineer::build_prompt(&form, Some("   ")), bare);
    }

    #[test]
    fn prompt_inlines_the_brief_and_demands_json() {
        let form = IntakeForm::sample_app();
        let prompt = ClaudeLeadEngineer::build_prompt(&form, None);
        assert!(prompt.contains("expense-tracker"));
        assert!(prompt.contains("Expense"));
        assert!(prompt.contains("\"tasks\""));
        assert!(prompt.contains("STAFF LEAD ENGINEER"));
        // Staff-engineer additions are in the prompt.
        assert!(prompt.contains("checklist"));
        assert!(prompt.contains("confidence"));
        assert!(prompt.contains("suggestions"));
        assert!(prompt.contains("verdict"));
    }

    #[test]
    fn parse_response_accepts_rich_json_ready() {
        let raw = r#"{
            "app_name": "budget-tracker",
            "summary": "expense CRUD",
            "needs_clarification": false,
            "questions": [],
            "checklist": [
                {"id": "entity_scope", "question": "What entities?", "reason": "needed", "resolved": true}
            ],
            "confidence": 85,
            "suggestions": [
                {"id": "soft_delete", "suggestion": "Consider soft delete", "rationale": "reversible"}
            ],
            "verdict": {"verdict": "proceed"},
            "tasks": [
                {"role": "Implementer", "kind": "backend", "description": "define Expense"}
            ]
        }"#;
        let intake = ClaudeLeadEngineer::parse_response(raw).unwrap();
        assert!(intake.is_ready());
        let plan = intake.plan().unwrap();
        assert_eq!(plan.app_name, "budget-tracker");
        let response = intake.response();
        assert_eq!(response.confidence.value(), 85);
        assert_eq!(response.checklist.len(), 1);
        assert!(response.checklist[0].resolved);
        assert_eq!(response.suggestions.len(), 1);
        assert_eq!(response.suggestions[0].id, "soft_delete");
        assert!(matches!(response.verdict, HonestyVerdict::Proceed));
    }

    #[test]
    fn parse_response_accepts_needs_clarification() {
        let raw = r#"{
            "app_name": "my-app",
            "summary": "unclear",
            "needs_clarification": true,
            "questions": ["Which currency?", "What roles?"],
            "checklist": [
                {"id": "currency", "question": "Which currency?", "reason": "for money fields", "resolved": false}
            ],
            "confidence": 40,
            "suggestions": [],
            "verdict": {"verdict": "proceed"},
            "tasks": []
        }"#;
        let intake = ClaudeLeadEngineer::parse_response(raw).unwrap();
        assert!(!intake.is_ready());
        assert_eq!(
            intake.questions(),
            &["Which currency?".to_string(), "What roles?".to_string()]
        );
        let response = intake.response();
        assert_eq!(response.confidence.value(), 40);
        assert_eq!(response.open_count(), 1);
    }

    #[test]
    fn parse_response_surfaces_recommend_architect() {
        let raw = r#"{
            "app_name": "complex-app",
            "summary": "too hard",
            "needs_clarification": false,
            "questions": [],
            "checklist": [],
            "confidence": 20,
            "suggestions": [],
            "verdict": {"verdict": "recommend_architect", "reason": "needs event sourcing"},
            "tasks": []
        }"#;
        let intake = ClaudeLeadEngineer::parse_response(raw).unwrap();
        assert!(!intake.is_ready());
        assert!(!intake.can_build());
        assert!(matches!(intake, crate::Intake::RecommendArchitect { .. }));
    }

    #[test]
    fn parse_response_surfaces_too_complex() {
        let raw = r#"{
            "app_name": "ml-app",
            "summary": "way too hard",
            "needs_clarification": false,
            "questions": [],
            "checklist": [],
            "confidence": 5,
            "suggestions": [],
            "verdict": {"verdict": "too_complex", "reason": "ML pipeline required"},
            "tasks": []
        }"#;
        let intake = ClaudeLeadEngineer::parse_response(raw).unwrap();
        assert!(!intake.is_ready());
        assert!(!intake.can_build());
        assert!(matches!(intake, crate::Intake::TooComplex { .. }));
    }

    // Back-compat: parse_plan still accepts the old bare plan format.
    #[test]
    fn parse_plan_accepts_a_bare_json_object() {
        let raw = r#"{"app_name":"budget-tracker","summary":"s","tasks":[
            {"role":"Implementer","kind":"backend","description":"build Expense"}]}"#;
        let intake = ClaudeLeadEngineer::parse_plan(raw).unwrap();
        let plan = intake.plan().unwrap();
        assert_eq!(plan.app_name, "budget-tracker");
        assert_eq!(plan.tasks.len(), 1);
        assert_eq!(plan.tasks[0].kind, TaskKind::Backend);
    }

    #[test]
    fn parse_plan_tolerates_prose_and_a_fence_around_the_json() {
        let raw = "Sure, here is the plan:\n```json\n\
            {\"app_name\":\"x\",\"summary\":\"s\",\"tasks\":[\
            {\"role\":\"R\",\"kind\":\"test\",\"description\":\"d\"}]}\n```\nDone.";
        let intake = ClaudeLeadEngineer::parse_plan(raw).unwrap();
        assert_eq!(intake.plan().unwrap().tasks[0].kind, TaskKind::Test);
    }

    #[test]
    fn parse_plan_rejects_a_zero_task_plan() {
        // Old bare format with empty tasks — should fail even via back-compat path.
        let raw = r#"{"app_name":"x","summary":"s","tasks":[]}"#;
        let err = ClaudeLeadEngineer::parse_plan(raw).unwrap_err();
        assert!(matches!(err, LeadEngineerError::ParsePlan(_)));
    }

    #[test]
    fn parse_plan_rejects_non_json_output() {
        let err = ClaudeLeadEngineer::parse_plan("I cannot help with that.").unwrap_err();
        assert!(matches!(err, LeadEngineerError::ParsePlan(_)));
    }

    #[test]
    fn extract_json_object_handles_nested_braces_and_strings() {
        let s = r#"prefix {"a":{"b":1},"c":"}not the end"} suffix"#;
        let extracted = extract_json_object(s).unwrap();
        assert_eq!(extracted, r#"{"a":{"b":1},"c":"}not the end"}"#);
    }

    #[test]
    fn honesty_verdict_can_build_only_for_proceed() {
        assert!(HonestyVerdict::Proceed.can_build());
        assert!(!HonestyVerdict::RecommendArchitect { reason: "x".into() }.can_build());
        assert!(!HonestyVerdict::TooComplex { reason: "x".into() }.can_build());
    }

    #[test]
    fn confidence_score_clamping_and_build_ready() {
        assert_eq!(ConfidenceScore::new(200).value(), 100);
        assert!(ConfidenceScore::new(80).is_build_ready());
        assert!(!ConfidenceScore::new(79).is_build_ready());
    }

    #[test]
    fn checklist_item_round_trips_json() {
        let item = ChecklistItem::open("currency", "Which currency?", "needed for money fields");
        let json = serde_json::to_string(&item).unwrap();
        let back: ChecklistItem = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, "currency");
        assert!(!back.resolved);
    }

    #[test]
    fn product_suggestion_round_trips_json() {
        let sug = ProductSuggestion::new(
            "admin_users",
            "You need an admin panel",
            "without it you need DB access",
        );
        let json = serde_json::to_string(&sug).unwrap();
        let back: ProductSuggestion = serde_json::from_str(&json).unwrap();
        assert_eq!(back.id, "admin_users");
        assert_eq!(back.suggestion, "You need an admin panel");
    }

    #[test]
    fn lead_engineer_response_counts() {
        let response = LeadEngineerResponse {
            checklist: vec![
                ChecklistItem::resolved("a", "q1", "r1"),
                ChecklistItem::open("b", "q2", "r2"),
            ],
            confidence: ConfidenceScore::new(60),
            suggestions: vec![],
            verdict: HonestyVerdict::Proceed,
            questions: vec![],
        };
        assert_eq!(response.resolved_count(), 1);
        assert_eq!(response.open_count(), 1);
        assert!(!response.checklist_complete());
    }

    // ─── envelope result-field extraction error paths ─────────────────────────
    //
    // These tests prove that a malformed or missing `result` field in the
    // `claude -p` JSON envelope produces a typed ParsePlan error with a helpful
    // message instead of silently proceeding with an empty string.

    #[test]
    fn parse_response_rejects_empty_string() {
        // An empty result string cannot contain a JSON object.
        let err = ClaudeLeadEngineer::parse_response("").unwrap_err();
        assert!(
            matches!(err, LeadEngineerError::ParsePlan(_)),
            "empty result must yield ParsePlan, got {err:?}"
        );
        let msg = err.to_string();
        assert!(
            msg.contains("no JSON object"),
            "error message must say no JSON object found: {msg}"
        );
    }

    #[test]
    fn parse_response_rejects_structurally_invalid_json() {
        // The model returned JSON that cannot be deserialized into ModelOutput.
        let err = ClaudeLeadEngineer::parse_response(r#"{"not_a_plan": true}"#).unwrap_err();
        // Should fail at the serde step (missing required fields like app_name).
        assert!(
            matches!(err, LeadEngineerError::ParsePlan(_)),
            "invalid model output must yield ParsePlan, got {err:?}"
        );
    }

    #[test]
    fn parse_response_rejects_clarification_with_no_questions() {
        // needs_clarification=true but questions=[]: the model violated its contract.
        let raw = r#"{
            "app_name": "x",
            "summary": "y",
            "needs_clarification": true,
            "questions": [],
            "checklist": [],
            "confidence": 30,
            "suggestions": [],
            "verdict": {"verdict": "proceed"},
            "tasks": []
        }"#;
        let err = ClaudeLeadEngineer::parse_response(raw).unwrap_err();
        assert!(
            matches!(err, LeadEngineerError::ParsePlan(_)),
            "clarification with no questions must yield ParsePlan: {err:?}"
        );
        let msg = err.to_string();
        assert!(
            msg.contains("no questions"),
            "error must mention missing questions: {msg}"
        );
    }

    #[test]
    fn parse_response_rejects_proceed_verdict_with_zero_tasks_and_no_clarification() {
        // proceed verdict + no clarification + empty tasks is a model contract violation.
        // The code path: needs_clarification=false AND tasks.is_empty() -> enters the
        // clarification branch but questions=[] -> error "no questions". Then the
        // `parse_plan` back-compat path also finds an empty task list and errors
        // "zero tasks". Either error is a ParsePlan.
        let raw = r#"{
            "app_name": "x",
            "summary": "y",
            "needs_clarification": false,
            "questions": [],
            "checklist": [],
            "confidence": 85,
            "suggestions": [],
            "verdict": {"verdict": "proceed"},
            "tasks": []
        }"#;
        let err = ClaudeLeadEngineer::parse_response(raw).unwrap_err();
        assert!(
            matches!(err, LeadEngineerError::ParsePlan(_)),
            "proceed + zero tasks + no clarification must yield ParsePlan: {err:?}"
        );
        // The model returned zero tasks (empty plan); the error must name the problem.
        let msg = err.to_string();
        assert!(
            msg.contains("tasks") || msg.contains("questions") || msg.contains("plan"),
            "error must identify the model contract violation: {msg}"
        );
    }

    // ── model selection ───────────────────────────────────────────────────────

    #[test]
    fn with_model_uses_supplied_id() {
        let le = ClaudeLeadEngineer::with_model("claude-opus-5");
        assert_eq!(le.model, "claude-opus-5");
    }

    #[test]
    fn with_model_blank_falls_back_to_default() {
        // A blank model id is treated as "use the configured default" so callers
        // that forward an empty form field don't accidentally pin a blank model.
        let le = ClaudeLeadEngineer::with_model("   ");
        // The model must be non-blank (the constant or env-var default).
        assert!(!le.model.trim().is_empty());
    }

    #[test]
    fn default_constant_matches_expected_catalog_id() {
        // Keep this in sync with camerata_server::llm::DEFAULT_MODEL.
        // If the catalog's default changes, this test will fail as a reminder to
        // update DEFAULT_LEAD_ENGINEER_MODEL in this crate too.
        assert_eq!(DEFAULT_LEAD_ENGINEER_MODEL, "claude-sonnet-5-5");
    }

    #[test]
    #[serial_test::serial(process_env)]
    fn new_ignores_the_environment_and_uses_the_constant() {
        // The lead engineer's model variable was removed: set to anything, it changes nothing.
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_LEAD_ENGINEER_MODEL", "env-model");
        let le = ClaudeLeadEngineer::new();
        assert_eq!(le.model, DEFAULT_LEAD_ENGINEER_MODEL);
        // An explicit model (the project's setting) is the only way to change it.
        assert_eq!(ClaudeLeadEngineer::with_model("picked").model, "picked");
        // A blank pick is the built-in default, not the environment.
        assert_eq!(
            ClaudeLeadEngineer::with_model("  ").model,
            DEFAULT_LEAD_ENGINEER_MODEL
        );
    }
}
