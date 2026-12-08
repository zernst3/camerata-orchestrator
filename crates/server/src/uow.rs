//! Unit of Work (UoW) — the dev-side projection of a story.
//!
//! A story carries rich tracker/product status. The UoW is what the development
//! side knows about that story: which branch the work lives on, the AI development
//! history (the record of every governed run, note, and action), and a dedicated
//! DEV status (New / InProgress / Done) shown alongside the story's own status.
//!
//! The UoW persists across sessions so switching between stories never loses dev
//! context. The store mirrors [`crate::draft::DraftStore`]: Arc<Mutex>-wrapped,
//! JSON-file-persisted, with an in-memory fallback when no data dir is resolvable.
//!
//! Note: branch + history are designed to be auto-populated by the governed run
//! (Pillar 2 — fleet execution). For now they are settable via the API endpoints;
//! the UI shows them read-only. Auto-population lands when the fleet wires in.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use camerata_agent::post_story_hook::{PostStoryHook, StoryCompletion, StoryDocEmitter};
use camerata_persistence::{
    encode, ArtifactKind, ArtifactStore, EditActor, NewRevision, RevisionOp,
};
use camerata_worktracker::investigation::{DecisionOutcome, DecisionRecord, InvestigationArtifact};
use camerata_worktracker::{ExternalRef, Provider};

use crate::lifecycle::{TransitionError, UowStage, UowTransitions};

// The pure, serde-only leaf domain types now live in the framework-agnostic core
// (RUST-HEADLESS-CORE-1); re-exported so every `crate::uow::X` call site — including the
// `UnitOfWork` fields below — resolves unchanged. The `UnitOfWork` aggregate root and the
// `UowStore` (Arc<Mutex> + JSON persistence + ArtifactStore integration) STAY in this
// adapter: `UnitOfWork` embeds a `crate::evidence::UowEvidenceRecord`, which transitively
// needs the adapter-only `crate::onboard` (filesystem/audit) engine that must never enter
// app-core.
pub use camerata_app_core::uow::{
    AuthorChatMessage, AuthoringState, BranchMode, ChatTurn, DevStatus, DevelopmentState,
    GateProvenance, HistoryEntry, IntakeState, InvestigationState, PhaseTab, ProposedChild,
    RepoScope, SignOff, UowAttachment, UowMeta,
};

/// The single SQLite project id under which all UoW-owned artifacts (decision
/// records, investigation notes) are filed in the central [`ArtifactStore`].
///
/// Camerata's artifact store partitions by `project_id`; the UoW layer is
/// per-story, not per-tracker-project, so we file every UoW artifact under one
/// stable namespace and use the `artifact_id` (derived from the story id) to key
/// per-story history. This keeps the store's composite identity
/// `(project_id, kind, artifact_id)` unique per story without threading a real
/// project id through the sync UoW API.
pub const UOW_ARTIFACT_PROJECT: &str = "camerata-uow";

/// The artifact id under which a story's full decision set is versioned in the
/// [`ArtifactStore`]. One revision per `set_decisions` call, so the decision
/// history is the revision history.
fn decisions_artifact_id(story_id: &str) -> String {
    format!("{story_id}/decisions")
}

/// The artifact id under which a story's investigation note is versioned.
/// Matches the convention documented on
/// [`camerata_worktracker::investigation::InvestigationArtifact`].
fn investigation_artifact_id(story_id: &str) -> String {
    format!("{story_id}/investigation")
}

pub use camerata_api_types::uow::{
    FindingsSource, RecordedReviewFinding, RetestEvidence, ReviewFindingStatus, UowSource,
};

/// Why [`UowStore::accept_review_finding`] refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AcceptReviewFindingError {
    /// No such unit, or the index is out of range.
    NotFound,
    /// The finding was already fixed or accepted.
    NotOpen,
}

/// The Unit of Work for one story. Keyed by `story_id`.
#[derive(Clone, Default, Serialize, Deserialize, Debug)]
pub struct UnitOfWork {
    /// The story this UoW belongs to.
    pub story_id: String,
    /// The work-item link for a UoW whose KEY is not itself the work-item story id.
    ///
    /// For a normal UoW created from an existing issue the key IS the work-item story
    /// id (`owner/repo#num`) and this stays `None` — `/api/uows` resolves the work item
    /// from the spine by the key. For a DRAFT UoW authored with AI (keyed `draft-<uuid>`)
    /// this carries the real work-item story id after publish so the link survives without
    /// re-keying the UoW (see the build decision doc: draft-id-no-rekey). Defaults to
    /// `None` so a legacy `uow.json` loads unchanged.
    #[serde(default)]
    pub work_item: Option<String>,
    /// The repository this unit's code lands in (`OWNER/REPO`, or the repository name a
    /// project lists). Set when the unit is created; read through [`UnitOfWork::repo`], never
    /// by parsing [`Self::story_id`]. `None` for a unit that names no repository yet (a blank
    /// draft, a native unit whose repository is picked at Intake). Serde default so a legacy
    /// `uow.json` loads; a legacy GitHub-keyed record gets it from its key when loaded (see
    /// [`UnitOfWork::adopt_legacy_github_key`]).
    #[serde(default)]
    pub repo: Option<String>,
    /// The external tracker item this unit is linked to (a GitHub issue today), if any.
    /// `None` for a NATIVE unit, which Camerata tracks itself with no board. The tracker is an
    /// optional adapter: nothing in the development path needs this to be set. Serde default
    /// so a legacy `uow.json` loads; filled for a legacy GitHub-keyed record on load.
    #[serde(default)]
    pub external_ref: Option<ExternalRef>,
    /// The unit's own reference number when it is a NATIVE unit (no tracker item), used where
    /// a numeric reference is required, such as the story-id reference in commit messages.
    /// Assigned once at creation, one more than the highest native number in the store.
    /// `None` for tracker-linked units (their number is the tracker's) and legacy records.
    #[serde(default)]
    pub native_number: Option<u64>,
    /// The AI story-authoring state for a DRAFT UoW (created blank, no work item yet).
    /// `None` for a normal UoW that references an existing work item. `Some` while the
    /// architect is authoring a story with AI; it carries the requirements prompt, the
    /// clarification chat, and the drafted issue title/body. Defaults to `None` so a
    /// legacy `uow.json` loads unchanged.
    #[serde(default)]
    pub authoring: Option<AuthoringState>,
    /// The git branch this work lives on (if set). Auto-populated by the fleet;
    /// also settable via the `/api/uow/:id/branch` endpoint.
    #[serde(default)]
    pub branch: Option<String>,
    /// The GitHub pull-request number for this UoW's branch, once a PR exists (issue:
    /// per-UoW PR lifecycle, Decision 2). Set when the console opens a PR, OR backfilled
    /// by discovery (`resolve_pr_for_uow`) when a PR was opened directly in GitHub. The
    /// STORED number always wins over a head-branch search; discovery only backfills it.
    /// `None` until a PR exists. Defaults to `None` so a legacy `uow.json` loads unchanged.
    #[serde(default)]
    pub pr_number: Option<u64>,
    /// The GitHub `html_url` of this UoW's PR, stored alongside `pr_number` so the console
    /// can render a link without re-fetching. `None` until a PR exists. Defaults to `None`.
    #[serde(default)]
    pub pr_url: Option<String>,
    /// The dev-side status, orthogonal to the tracker story status.
    #[serde(default)]
    pub dev_status: DevStatus,
    /// The precise governed-development lifecycle stage (Pillar 2). Orthogonal to
    /// `dev_status` (which is the coarse badge): this drives the no-code-first gate
    /// and the QA gate. Defaults to [`UowStage::Intake`]. Mutated ONLY through the
    /// transition methods on [`UowStore`], which run the pure state machine in
    /// [`crate::lifecycle`].
    #[serde(default)]
    pub stage: UowStage,
    /// The structured decision records surfaced during this story's investigation.
    ///
    /// This field is now a READ CACHE: the durable home for decisions is the
    /// central [`ArtifactStore`] (ROUTE-A, landed in the
    /// `2026-06-20_artifactstore_decisions_migration` decision doc), keyed by
    /// story id, where every `set_decisions` is a new revision with actor + op
    /// provenance so the per-story decision history is queryable and versioned.
    ///
    /// When a [`UowStore`] is backed by an [`ArtifactStore`], this field is kept
    /// in sync on write (mirrored from the store) and hydrated on read
    /// (read-through from the store's latest revision). When there is no store
    /// (in-memory tests, no data dir), it remains the authoritative home so the
    /// gate still works. Either way the JSON-serialized value here is also the
    /// back-compat carrier: an existing `uow.json` with inline decisions still
    /// loads, and is migrated into the store on first store-backed write.
    #[serde(default)]
    pub decisions: Vec<DecisionRecord>,
    /// The ordered AI development history: every governed run, note, and action.
    #[serde(default)]
    pub history: Vec<HistoryEntry>,
    /// The frozen gate provenance from the most recent completed governed run, if any.
    /// Stamped by [`UowStore::record_gate_provenance`] when a run finishes; the durable
    /// record the architect reviews at QA. `None` until a run has completed.
    #[serde(default)]
    pub gate_provenance: Option<GateProvenance>,
    /// The architect's sign-off on this story's governed work (issue #21), if any.
    /// `None` until an architect explicitly signs the run off. Persisted so the
    /// sign-off survives sessions and is visible alongside the dev status.
    #[serde(default)]
    pub sign_off: Option<SignOff>,
    /// Every Layer-3 reviewer finding recorded for this unit's runs, so none is dropped
    /// silently: fixed by a later pass, accepted by the architect with a reason, or still open
    /// at sign-off (an open HIGH or MEDIUM blocks it). Empty until a review has run.
    #[serde(default)]
    pub review_findings: Vec<RecordedReviewFinding>,
    /// Where this unit came from, when it was created from something other than a typed title
    /// or a tracker item: today only an inspection's findings (roadmap 2c). `None` on every unit
    /// created before this existed.
    #[serde(default)]
    pub source: Option<UowSource>,
    /// What each delta retest found about this unit's source findings, oldest first. Kept
    /// beside the unit, never inside the hash-sealed evidence record.
    #[serde(default)]
    pub retests: Vec<RetestEvidence>,
    /// The SOC-2 evidence record for the most recent completed governed run (issue #53).
    ///
    /// Assembled and attached by [`UowStore::attach_evidence`] when a run finishes.
    /// `None` until a run has completed and evidence was assembled. Additive: if the run
    /// produced no evidence (e.g. token-free scripted path without a changed-file diff),
    /// this remains `None` and sign-off is not blocked by the evidence gate. Persisted
    /// alongside the provenance so the QA reviewer can read the full governance artifact
    /// without needing the in-memory run.
    #[serde(default)]
    pub evidence: Option<crate::evidence::UowEvidenceRecord>,
    /// The parent issue number (normalized: digits only, e.g. `"42"` not `"#42"`), when
    /// this draft UoW should be published as a GitHub sub-issue of an existing issue. Set
    /// at blank-UoW creation time and carried through to the publish step, where the
    /// native GitHub sub-issue link is created. `None` for a normal UoW with no parent.
    /// `#[serde(default)]` for back-compat: existing `uow.json` records without this
    /// field round-trip unchanged.
    #[serde(default)]
    pub parent_id: Option<String>,
    /// The schema work type this node represents in the design tree (e.g. "Epic",
    /// "Feature", "Story"). `None` for a normal story-authoring UoW that is not part
    /// of a design tree. Serde default so legacy `uow.json` records load unchanged.
    #[serde(default)]
    pub node_type: Option<String>,
    /// The parent node's draft story_id (e.g. `"draft-<token>"`) in the design tree.
    /// Distinct from `parent_id`, which carries a digits-only PUBLISHED GitHub issue
    /// number. At design-publish time `draft_parent_id` is resolved to the parent's
    /// newly created issue number and stored there. `None` for root design nodes and
    /// for normal (non-design) UoWs. Serde default for back-compat.
    #[serde(default)]
    pub draft_parent_id: Option<String>,
    /// Children proposed by the AI during design-mode authoring (design-mode `author`
    /// endpoint). Cleared when the architect materializes them via `POST /api/designs/:id/nodes`.
    /// Empty for normal (non-design) UoWs. Serde default for back-compat.
    #[serde(default)]
    pub proposed_children: Vec<ProposedChild>,
    /// Children the AI proposed during design-mode authoring that were DROPPED because
    /// their `node_type` is not allowed under this node's type per the project's
    /// hierarchy schema. Persisted alongside `proposed_children` (the KEPT set) so the
    /// Design Canvas can render the drop as a visible outcome instead of silently
    /// showing nothing. Empty for normal (non-design) UoWs and whenever no child was
    /// dropped. Serde default for back-compat.
    #[serde(default)]
    pub dropped_children: Vec<ProposedChild>,
    /// The per-node repo assignment for design publish: the `owner/repo` targets this
    /// node's issue should be created in. Empty means "not chosen yet", in which case
    /// publish falls back to the design's project repos. Set via
    /// `POST /api/uow/:id/publish-repos`. Empty for normal (non-design) UoWs. Serde
    /// default for back-compat.
    #[serde(default)]
    pub publish_repos: Vec<String>,
    /// `true` when this UoW is the ROOT of a Design-Canvas design tree — i.e. it was
    /// created via [`UowStore::create_blank_design`] with NO `draft_parent_id`.
    ///
    /// This is the reliable marker that distinguishes a DESIGN ROOT from every other
    /// `draft-<token>` UoW. A plain AI-authored draft story (`create_blank*`) never sets
    /// it, and a design CHILD node (created with a `draft_parent_id`) never sets it, so
    /// the design-list / design-status / design-delete endpoints can enumerate exactly the
    /// designs of a project by `is_design_root && project_id == :id && draft_parent_id is None`.
    /// The `draft-` story_id prefix alone is NOT reliable (it is shared with AI draft
    /// stories), so an explicit marker is used. Serde default `false` so legacy `uow.json`
    /// records load unchanged (they are treated as non-design, which is correct — no design
    /// canvas existed when they were written).
    #[serde(default)]
    pub is_design_root: bool,
    /// The Design-Canvas status lifecycle for a design ROOT: one of `"draft"` (the
    /// default when absent), `"published"`, or `"archived"`. Set only on design roots;
    /// `None` for every non-design UoW and for design child nodes. Distinct from the
    /// dev-run [`UowStage`] / [`DevStatus`], which drive the DEVELOPMENT lifecycle — this
    /// is the DESIGN's own publish/archive lifecycle. `None` reads as `"draft"`. Serde
    /// default `None` so legacy `uow.json` records load unchanged.
    #[serde(default)]
    pub design_status: Option<String>,
    /// Files attached to this UoW. Stored inline (UTF-8 or base64 content), portable
    /// (travels with the UoW in JSON), and embedded into the published GitHub issue body
    /// as a collapsed `<details>` block at publish time. Empty by default. Serde default
    /// for back-compat so legacy `uow.json` records load unchanged.
    #[serde(default)]
    pub attachments: Vec<UowAttachment>,
    /// AI-generated Mermaid diagram source text for this UoW. When present it is embedded
    /// as a ```mermaid fenced block in the published GitHub issue body (GitHub renders it
    /// natively). None by default; serde(default) for back-compat.
    #[serde(default)]
    pub diagram: Option<String>,
    /// The id of the project that CREATED this UoW, when it is a project-scoped draft.
    ///
    /// A brand-new blank draft has no `work_item` and a `draft-<uuid>` `story_id`, so it
    /// resolves to NO repo and would be excluded from every project's list by repo
    /// resolution alone. Stamping the creating project's id here lets
    /// [`UowStore::list_for_project`] include a draft in its OWN project's view while still
    /// excluding it from any OTHER project's view (whose id differs and which shares none of
    /// the draft's non-existent repo). `None` for a normal UoW that resolves by repo, and
    /// for legacy `uow.json` records written before this field existed (back-compat).
    #[serde(default)]
    pub project_id: Option<String>,
    /// The Intake-phase state: free-text context for the investigation agent + the
    /// per-story repo/branch scope (R6). Defaults to an empty intake state so a legacy
    /// `uow.json` loads unchanged (3-phase doc §3 / §7).
    #[serde(default)]
    pub intake: IntakeState,
    /// The Investigation & Refinement-phase state: the refinement chat transcript + the
    /// prose interface contract (R3.g). Defaults to empty for back-compat (§4 / §7).
    #[serde(default)]
    pub investigation: InvestigationState,
    /// The Development-phase state: the dev-agent chat transcript (clarification + bug-fix
    /// back-and-forth). Defaults to empty for back-compat (§5 / §7).
    #[serde(default)]
    pub development: DevelopmentState,
    /// The 3-phase cockpit shell metadata: viewed phase, per-phase finished flags,
    /// done/archived flag. Defaults to empty for back-compat (§2 / §7).
    #[serde(default)]
    pub meta: UowMeta,
    /// RFC 3339 timestamp of the last mutation. Stamped by every mutator.
    #[serde(default)]
    pub updated: String,
}

/// The digits of a legacy demo story key: `story-<digits>` and nothing else.
fn legacy_demo_number(key: &str) -> Option<&str> {
    key.strip_prefix("story-")
        .filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

impl UnitOfWork {
    /// A new unit keyed `story_id`, with every other field at its default except the tracker
    /// link a legacy GitHub issue key implies (see [`Self::adopt_legacy_github_key`]). Every
    /// store path that materializes a unit for a key goes through this, so a unit created
    /// implicitly for an `OWNER/REPO#N` key (the from-work-item path, a run started on a spine
    /// story) carries its repository and issue link as fields from the start.
    pub fn keyed(story_id: &str) -> Self {
        let mut uow = Self {
            story_id: story_id.to_string(),
            ..Default::default()
        };
        uow.adopt_legacy_github_key();
        uow
    }

    /// Migration for units that predate their own identity fields: a unit keyed (or, for a
    /// published draft, linked through [`Self::work_item`]) by a GitHub issue key
    /// `OWNER/REPO#N` gets that issue as its [`Self::external_ref`] and, when it names no
    /// repository, the issue's repository as its [`Self::repo`]. A no-op for a unit that
    /// already has a tracker link or is native, and for keys that are not GitHub issue keys.
    /// The key is parsed by the GitHub adapter ([`crate::workitems::parse_github_key`]).
    pub fn adopt_legacy_github_key(&mut self) {
        if self.external_ref.is_some() || self.native_number.is_some() {
            return;
        }
        let key = self.work_item.as_deref().unwrap_or(&self.story_id);
        let Some(link) = crate::workitems::github_issue_ref_for_key(key) else {
            return;
        };
        if self.repo.is_none() {
            self.repo.clone_from(&link.container);
        }
        self.external_ref = Some(link);
    }

    /// The repository this unit works in: its own [`Self::repo`], else its tracker item's
    /// container, else the one repository in its Intake scope when it has exactly one. `None`
    /// when the unit names no repository. This is THE accessor for a unit's repository; no
    /// caller derives it from the key.
    pub fn repo(&self) -> Option<&str> {
        let own = self
            .repo
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty());
        let tracked = || {
            self.external_ref
                .as_ref()
                .and_then(|r| r.container.as_deref())
                .filter(|r| !r.trim().is_empty())
        };
        let sole_scoped = || match self.intake.repos.as_slice() {
            [only] if !only.repo.trim().is_empty() => Some(only.repo.as_str()),
            _ => None,
        };
        let candidate = own.or_else(tracked).or_else(sole_scoped)?;
        // The repository becomes a directory under the workspace root and a push URL, so a
        // value that is not `OWNER/REPO` (from a hand-edited record, a tracker container or a
        // scope) is treated as no repository at all.
        camerata_api_types::uow::validate_repo_name(candidate).ok()?;
        Some(candidate)
    }

    /// `true` for a NATIVE unit: Camerata tracks it itself (it has its own number and no
    /// tracker item). A unit with only a `uow-` key and no number is not native; it is a
    /// phantom the store never numbered.
    pub fn is_native(&self) -> bool {
        self.external_ref.is_none() && self.native_number.is_some()
    }

    /// Where this unit is tracked: the tracker item's provider, or [`Provider::Native`] when
    /// Camerata tracks it itself.
    pub fn provider(&self) -> Provider {
        self.external_ref
            .as_ref()
            .map(|r| r.provider)
            .unwrap_or(Provider::Native)
    }

    /// The unit's numeric reference: its native number, else its tracker item's numeric id
    /// (the GitHub issue number). `None` when it has neither.
    pub fn reference_number(&self) -> Option<u64> {
        self.native_number.or_else(|| {
            self.external_ref
                .as_ref()
                .and_then(|r| r.external_id.trim().parse().ok())
        })
    }

    /// The numeric part of the story-id reference written into Camerata's commit and PR
    /// messages: [`Self::reference_number`], else the digits of a legacy demo key
    /// (`story-42`, and only that exact shape). Empty when there is none, which the commit
    /// gate reports when the project requires a story id; a reference is never fabricated
    /// from a key (a `uow-` key without a number, a draft key ending in digits).
    ///
    /// A native unit's number is NOT a tracker number, so it must not be written as `#<n>`:
    /// GitHub would link that to issue or pull request `n`. Callers pair it with
    /// [`crate::vcs_choke::config_for_unit`], which gives a native unit the `uow-<n>` form.
    pub fn commit_reference(&self) -> String {
        if let Some(n) = self.reference_number() {
            return n.to_string();
        }
        legacy_demo_number(&self.story_id)
            .map(str::to_string)
            .unwrap_or_default()
    }

    /// The findings this unit was created from, when it came from an inspection.
    pub fn findings_source(&self) -> Option<&FindingsSource> {
        match self.source.as_ref()? {
            UowSource::Findings(f) => Some(f),
        }
    }

    /// The rule ids this unit must satisfy (the primary rule first); empty for every unit that
    /// did not come from findings. They flow into the implementer's Layer 1 subset.
    pub fn source_rule_ids(&self) -> Vec<String> {
        self.findings_source()
            .map(|f| f.rule_ids.clone())
            .unwrap_or_default()
    }

    /// `true` when this UoW has an evidence record with a critical scoped-scan finding
    /// that blocks the `AwaitingQa → SignedOff` transition until an explicit waive-with-
    /// reason is supplied. `false` when there is no evidence record yet (the gate does not
    /// block a sign-off without evidence — only an existing critical finding blocks it).
    pub fn is_sign_off_blocked(&self) -> bool {
        self.evidence
            .as_ref()
            .is_some_and(|e| e.is_sign_off_blocked())
    }

    /// How many recorded reviewer findings still block sign-off: open and ranked HIGH or
    /// MEDIUM. LOW findings, fixed ones and accepted ones never block.
    pub fn open_blocking_review_findings(&self) -> usize {
        self.review_findings
            .iter()
            .filter(|f| f.blocks_sign_off())
            .count()
    }
}

// ── store ─────────────────────────────────────────────────────────────────────

/// Persists a `HashMap<story_id, UnitOfWork>` to `<data_dir>/camerata/uow.json`,
/// with an in-memory mirror so a session without a resolvable data dir still works.
/// `Clone` is a shallow handle (shared `Arc`) so it can live in [`crate::AppState`].
///
/// # Decision + investigation persistence (ROUTE-A)
///
/// When [`with_artifacts`](Self::with_artifacts) attaches an [`ArtifactStore`], the
/// per-story decision set and investigation note are ALSO persisted into the central,
/// version-tracked store (one revision per write, with actor + op provenance). The
/// `uow.json` file remains for the rest of the UoW (branch, stage, history, evidence,
/// …) and as the back-compat carrier for decisions; the store is the source of truth
/// for decision history. The store handle is optional so tests and a no-data-dir launch
/// keep working with the inline-decisions behaviour unchanged.
///
/// # Post-story documentation (PROC-STORY-DOCS-1)
///
/// When [`with_story_doc_hook`](Self::with_story_doc_hook) attaches a
/// [`PostStoryHook`], the hook is called inside [`Self::sign_off`] after the sign-off
/// is persisted. The [`camerata_agent::StoryDocEmitter`] implementation emits two
/// DRAFT markdown files per story under `docs/<story-id>/` in the workspace root (for
/// the `per-story-docs` convention, which is the PROC-STORY-DOCS-1 default). For all
/// other conventions the hook is a no-op. Hook failures are non-fatal: the sign-off
/// is already persisted when the hook runs, so a doc-write error only logs and never
/// rolls back the sign-off.
/// Outcome of [`UowStore::mark_investigation_reviewed`], distinguishing the idempotent
/// already-reviewed success from the error case where no note exists to review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReviewOutcome {
    /// The note was newly marked reviewed, persisted as revision `version`.
    NewlyReviewed(i64),
    /// The note was already reviewed; nothing was persisted, but this is a success.
    AlreadyReviewed,
    /// No investigation note exists for the story (or no artifact store is attached),
    /// so there is nothing to review.
    NoNote,
}

/// The store file as written: the units plus the native-number counter. Older files held
/// only the unit map; [`UowStore::try_at`] still reads them.
#[derive(serde::Serialize)]
struct StoreFileRef<'a> {
    version: u32,
    next_native_number: u64,
    units: &'a HashMap<String, UnitOfWork>,
}

#[derive(Clone, Default)]
pub struct UowStore {
    path: Option<Arc<PathBuf>>,
    mem: Arc<Mutex<HashMap<String, UnitOfWork>>>,
    /// The next native unit number to hand out. Monotonic: it only ever goes up, so deleting
    /// a native unit never frees its number for reuse (a commit or PR that already carries
    /// `uow-<n>` keeps pointing at the same unit). Persisted in the store file next to the
    /// units. Lock order: `mem` first, then this.
    next_native: Arc<Mutex<u64>>,
    /// The central artifact store backing decision-record + investigation-note
    /// history. `None` for an in-memory store with no artifact backing (the inline
    /// `decisions` field is then authoritative).
    artifacts: Option<Arc<dyn ArtifactStore>>,
    /// A handle to the tokio runtime, captured at construction so the sync UoW API
    /// can drive the async [`ArtifactStore`] calls. `None` when no artifact store is
    /// attached, or when no runtime was available at construction (defensive).
    runtime: Option<tokio::runtime::Handle>,
    /// Optional post-story hook, called at the END of [`Self::sign_off`] after the
    /// sign-off is persisted. The hook receives a [`StoryCompletion`] snapshot and
    /// can emit documentation, trigger CI, post Slack messages, etc. Hook failures
    /// are intentionally non-fatal (logged only) — the sign-off is already committed
    /// by the time the hook fires. `None` disables the hook (the default).
    post_story_hook: Option<Arc<dyn PostStoryHook>>,
    /// The absolute workspace root passed to the post-story hook. When `None` (the
    /// default), the hook receives a workspace root of the current directory
    /// (`PathBuf::new()`), which will cause doc-write to fail gracefully unless the
    /// hook itself handles the absence. Set via `with_workspace_root` or inferred
    /// from the settings store by the caller.
    workspace_root: Option<PathBuf>,
}

mod lifecycle;
mod store_core;
mod tree_ops;

// ── tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests;

// ── ArtifactStore-backed decision + investigation persistence (ROUTE-A) ─────────
//
// These tests exercise the store-backed path: a real in-memory `SqliteStore` is
// attached to the `UowStore`, so decisions are persisted as versioned revisions and
// read back through the store. They run on a MULTI-THREAD tokio runtime because the
// sync UoW API drives the async store via `block_in_place`, which requires it.
#[cfg(test)]
mod artifact_store_tests;

// ── Post-story documentation hook tests (PROC-STORY-DOCS-1) ──────────────────
//
// These tests exercise the hook wiring inside `UowStore::sign_off`. They use a
// real `StoryDocEmitter` backed by a temp directory so the file-write path is
// exercised end-to-end. The UoW store is in-memory (no JSON file or SQLite).
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod post_story_hook_tests;

// ── Concurrency / runtime regression tests ────────────────────────────────────
//
// Regression tests for BUG-UOW-1, BUG-INT-1, BUG-UOW-2, BUG-UOW-3, BUG-UOW-4.
// Each test is labelled with the bug id it covers.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod concurrency_regression_tests;

// The HTTP side of the reviewer findings (sign-off block, accept route). Registered here, not in
// `lib.rs`, because the source-scanning tests cut `lib.rs` at its first `#[cfg(test)]`.
#[cfg(test)]
#[path = "review_findings_http_tests.rs"]
mod review_findings_http_tests;

#[cfg(test)]
mod review_finding_tests;
