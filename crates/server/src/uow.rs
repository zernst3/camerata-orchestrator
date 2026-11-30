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
            self.repo = link.container.clone();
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

impl UowStore {
    /// In-memory only — no persistence (tests / no data dir).
    pub fn new() -> Self {
        Self::default()
    }

    /// Persist to (and rehydrate from) `path`.
    ///
    /// # Panics
    ///
    /// When the file exists but cannot be read or holds a record that does not parse
    /// ([`Self::try_at`] reports it). The server refuses to start rather than load an empty
    /// store: the next write would replace the file and silently delete every unit in it.
    pub fn at(path: PathBuf) -> Self {
        match Self::try_at(path) {
            Ok(store) => store,
            Err(e) => {
                eprintln!("[camerata] refusing to start: {e}");
                panic!("refusing to start: {e}");
            }
        }
    }

    /// Like [`Self::at`], reporting a bad store file instead of panicking. A missing file is
    /// an empty store. A file that cannot be read, is not a JSON object, or holds a record
    /// that does not deserialize is an `Err` naming every bad record; the file is left
    /// untouched so it can be repaired by hand.
    ///
    /// The file holds either the current envelope (`version`, `next_native_number`, `units`)
    /// or the legacy shape (the unit map itself), which still loads.
    pub fn try_at(path: PathBuf) -> Result<Self, String> {
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        let mut mem: HashMap<String, UnitOfWork> = HashMap::new();
        let mut stored_next = 0u64;
        if !text.trim().is_empty() {
            let value: serde_json::Value = serde_json::from_str(&text)
                .map_err(|e| format!("{} is not valid JSON: {e}", path.display()))?;
            let serde_json::Value::Object(top) = value else {
                return Err(format!("{} is not a JSON object", path.display()));
            };
            let is_envelope = top.get("version").is_some()
                && top.get("units").is_some_and(serde_json::Value::is_object);
            let (records, next) = if is_envelope {
                let units = match top.get("units") {
                    Some(serde_json::Value::Object(units)) => units.clone(),
                    _ => serde_json::Map::new(),
                };
                let next = top
                    .get("next_native_number")
                    .and_then(serde_json::Value::as_u64)
                    .unwrap_or(0);
                (units, next)
            } else {
                (top, 0)
            };
            stored_next = next;
            let mut bad: Vec<String> = Vec::new();
            for (key, record) in records {
                match serde_json::from_value::<UnitOfWork>(record) {
                    Ok(uow) => {
                        mem.insert(key, uow);
                    }
                    Err(e) => bad.push(format!("`{key}`: {e}")),
                }
            }
            if !bad.is_empty() {
                bad.sort();
                return Err(format!(
                    "{} holds {} record(s) that do not parse ({}). The file was not changed; \
                     repair or remove those records and start again.",
                    path.display(),
                    bad.len(),
                    bad.join("; ")
                ));
            }
        }
        // Records written before units carried their own repository and tracker link get
        // them from their GitHub issue key (in memory; persisted on the next write).
        for uow in mem.values_mut() {
            uow.adopt_legacy_github_key();
        }
        let highest = mem
            .values()
            .filter_map(|u| u.native_number)
            .max()
            .unwrap_or(0);
        let next_native = stored_next.max(highest + 1).max(1);
        Ok(Self {
            path: Some(Arc::new(path)),
            mem: Arc::new(Mutex::new(mem)),
            next_native: Arc::new(Mutex::new(next_native)),
            artifacts: None,
            runtime: None,
            post_story_hook: None,
            workspace_root: None,
        })
    }

    /// Attach a central [`ArtifactStore`] so decision records and investigation
    /// notes are persisted with full revision history (ROUTE-A). Returns a new
    /// handle sharing the same in-memory map + file path as `self`.
    ///
    /// The current tokio runtime handle is captured here so the sync mutator API
    /// can drive the store's async methods. Call this from inside the tokio
    /// runtime (it is, during `AppState` construction). If no runtime is current,
    /// the store is still attached but writes degrade gracefully to in-memory/JSON
    /// only (the handle capture is best-effort).
    pub fn with_artifacts(mut self, artifacts: Arc<dyn ArtifactStore>) -> Self {
        self.runtime = tokio::runtime::Handle::try_current().ok();
        self.artifacts = Some(artifacts);
        self
    }

    /// Attach a [`PostStoryHook`] to be called at the END of [`Self::sign_off`]
    /// (PROC-STORY-DOCS-1). The hook is invoked with a [`StoryCompletion`] snapshot
    /// that includes the story id, decisions, run summary, and workspace root.
    ///
    /// Hook failures are non-fatal: the sign-off is already persisted by the time the
    /// hook fires. A doc-write error is logged (to stderr in the current process) and
    /// the sign-off result is returned unchanged.
    ///
    /// Builder form: returns a new handle sharing the same in-memory map + file path
    /// as `self`.
    pub fn with_story_doc_hook(mut self, hook: Arc<dyn PostStoryHook>) -> Self {
        self.post_story_hook = Some(hook);
        self
    }

    /// Attach the post-story documentation hook **gated on the project's ruleset**
    /// (PROC-STORY-DOCS-1), mirroring how the test-tamper guard consults
    /// [`crate::test_tamper::test_tamper_escalation`] before it acts.
    ///
    /// The hook is attached only when `PROC-STORY-DOCS-1` is SELECTED in the
    /// project's rule selections, and the emitter is built with the chosen
    /// option's [`camerata_agent::post_story_hook::DocConvention`]. When the rule
    /// is NOT selected, NO hook is attached, so [`Self::sign_off`] never emits docs
    /// for a project that did not opt in. (When selected with a non-`per-story-docs`
    /// option, the hook IS attached but the emitter no-ops for that convention.)
    ///
    /// This closes the same class of gap the test-tamper guard fixed: a mechanism
    /// that fired structurally (whenever a hook was attached) rather than on the
    /// project's selection + chosen option.
    ///
    /// Builder form: returns a new handle sharing the same in-memory map + file path.
    pub fn with_story_doc_hook_for_selections(
        self,
        selections: &[crate::project::RuleSelection],
    ) -> Self {
        match crate::story_docs_gate::story_docs_convention(selections) {
            // Selected: attach an emitter built with the chosen convention. The
            // emitter itself honours the option (no-op for non-per-story-docs).
            Some(convention) => {
                self.with_story_doc_hook(Arc::new(StoryDocEmitter::new(convention)))
            }
            // Not selected: leave the hook unset so sign_off never emits docs.
            None => self,
        }
    }

    /// Set the workspace root passed to the post-story hook in [`Self::sign_off`].
    ///
    /// The workspace root is the ABSOLUTE path to the root of the repo being
    /// governed. Documentation is written under `<workspace_root>/docs/<story_id>/`.
    ///
    /// Builder form: returns a new handle sharing the same in-memory map + file path.
    pub fn with_workspace_root(mut self, root: PathBuf) -> Self {
        self.workspace_root = Some(root);
        self
    }

    // ── private helpers ───────────────────────────────────────────────────────

    fn now_rfc3339() -> String {
        chrono::Utc::now().to_rfc3339()
    }

    /// A process-unique token for a draft UoW id (`draft-<token>`). Combines the
    /// nanosecond wall clock with a monotonic process-local counter so two blanks
    /// created in the same nanosecond still get distinct ids (no `uuid` dependency).
    fn next_draft_token() -> String {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        format!("{nanos:x}-{n:x}")
    }

    /// Run an async artifact-store operation to completion from the sync UoW API.
    ///
    /// Uses the captured runtime handle. When called from within a tokio worker
    /// thread (the normal case, inside an Axum handler), wraps the blocking wait in
    /// [`tokio::task::block_in_place`] so the worker thread is allowed to block
    /// without stalling the scheduler. Returns `None` when no runtime/store is
    /// attached.
    ///
    /// # Runtime flavour requirement (BUG-UOW-1 / BUG-INT-1)
    ///
    /// `block_in_place` is only valid on a `rt-multi-thread` Tokio runtime. The
    /// server entry point uses `#[tokio::main]` with the multi-thread flavour, so
    /// this is always satisfied in production. Calling this from a `current-thread`
    /// runtime (e.g. the default `#[tokio::test]` harness) previously caused a panic
    /// that was silently swallowed by `catch_unwind`, silently discarding artifact
    /// writes. The fix makes the invariant explicit:
    ///
    /// - On a `MultiThread` runtime: use `block_in_place` as before (correct).
    /// - On a `CurrentThread` runtime: emit a `tracing::warn!` and return `None` so
    ///   the failure is observable rather than silent. This gracefully degrades to the
    ///   inline-only path in any test that uses the default single-thread harness.
    ///
    /// The `catch_unwind` / `AssertUnwindSafe` approach is removed: it asserted
    /// unwind-safety without evidence, masked all panics from `block_in_place`
    /// (including unexpected internal state corruption), and produced an indistinct
    /// `None` that callers could not distinguish from "no runtime attached".
    fn block_on_artifacts<F, T>(&self, fut: F) -> Option<T>
    where
        F: std::future::Future<Output = T>,
    {
        let handle = self.runtime.as_ref()?;
        // Assert the multi-thread runtime invariant explicitly (BUG-UOW-1 / BUG-INT-1).
        match handle.runtime_flavor() {
            tokio::runtime::RuntimeFlavor::MultiThread => {
                // Safe to block the current worker thread.
                Some(tokio::task::block_in_place(|| handle.block_on(fut)))
            }
            other => {
                // CurrentThread (or any other future flavour): block_in_place would
                // panic. Degrade gracefully so the inline/JSON path still works.
                eprintln!(
                    "[camerata] block_on_artifacts: block_in_place requires rt-multi-thread \
                     (current flavor: {other:?}); artifact store write skipped. \
                     Use #[tokio::test(flavor = \"multi_thread\")] in tests that exercise \
                     the artifact store path."
                );
                None
            }
        }
    }

    /// Persist a story's full decision set into the artifact store as one new
    /// revision, if a store is attached. Best-effort: a store failure never breaks
    /// the in-memory/JSON write that already happened. `op` is `Create` for the
    /// first revision of this story's decisions and `Update` thereafter; `actor`
    /// reflects who drove the change.
    fn persist_decisions(&self, story_id: &str, decisions: &[DecisionRecord]) {
        let Some(artifacts) = self.artifacts.clone() else {
            return;
        };
        let aid = decisions_artifact_id(story_id);
        let payload = match encode(&decisions.to_vec()) {
            Ok(p) => p,
            Err(_) => return,
        };
        // Decide Create vs Update by whether a prior revision exists. The actor is
        // derived from the freshest decision provenance: a set with any user-touched
        // decision is attributed to the user, else the AI.
        let actor = if decisions.iter().any(|d| {
            matches!(
                d.outcome,
                DecisionOutcome::Approved | DecisionOutcome::Rejected { .. }
            )
        }) {
            EditActor::User
        } else {
            EditActor::Ai
        };
        let now = chrono::Utc::now();
        let _ = self.block_on_artifacts(async move {
            let existing = artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::DecisionRecord, &aid)
                .await
                .ok()
                .flatten();
            let op = if existing.is_some() {
                RevisionOp::Update
            } else {
                RevisionOp::Create
            };
            artifacts
                .record_revision(&NewRevision::new(
                    UOW_ARTIFACT_PROJECT,
                    ArtifactKind::DecisionRecord,
                    &aid,
                    actor,
                    op,
                    payload,
                    now,
                ))
                .await
        });
    }

    /// Read a story's decision set from the artifact store's latest revision, if a
    /// store is attached and a revision exists. Returns `None` when there is no
    /// store, no revision, or the payload cannot be decoded — the caller then falls
    /// back to the inline `decisions` cache (back-compat).
    fn load_decisions_from_store(&self, story_id: &str) -> Option<Vec<DecisionRecord>> {
        let artifacts = self.artifacts.clone()?;
        let aid = decisions_artifact_id(story_id);
        let rev = self.block_on_artifacts(async move {
            artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::DecisionRecord, &aid)
                .await
                .ok()
                .flatten()
        })??;
        rev.decode::<Vec<DecisionRecord>>().ok()
    }

    /// One-time hydrate: if this story has inline decisions (loaded from an older
    /// `uow.json`) but NO revision yet in the store, migrate them into the store as
    /// the first revision so no data is lost when the store becomes the source of
    /// truth. Best-effort and idempotent (skips when a revision already exists).
    ///
    /// Returns the existing store contents when the hydrate is skipped (store already
    /// had history), or the newly-written `inline` slice (as `Some(inline.to_vec())`)
    /// when the hydrate ran. Returns `None` when no artifacts store is attached or the
    /// inline set is empty.
    ///
    /// The caller (`decisions_for`) uses this return value to avoid a second
    /// `load_decisions_from_store` round-trip on the same call (BUG-UOW-4).
    fn hydrate_inline_decisions_into_store(
        &self,
        story_id: &str,
        inline: &[DecisionRecord],
    ) -> Option<Vec<DecisionRecord>> {
        if self.artifacts.is_none() || inline.is_empty() {
            return None;
        }
        // Check whether the store already has a revision.
        if let Some(existing) = self.load_decisions_from_store(story_id) {
            return Some(existing); // store already has history; nothing to migrate.
        }
        // No revision yet — seed the store from the inline cache.
        self.persist_decisions(story_id, inline);
        // Return the inline set; it is now the store's first revision.
        Some(inline.to_vec())
    }

    /// Best-effort flush to disk. The in-memory state is always authoritative.
    fn flush(&self) {
        let Some(p) = &self.path else { return };
        let Ok(map) = self.mem.lock() else { return };
        let Ok(next) = self.next_native.lock() else {
            return;
        };
        let file = StoreFileRef {
            version: 2,
            next_native_number: *next,
            units: &map,
        };
        if let Ok(s) = serde_json::to_string(&file) {
            let _ = std::fs::write(p.as_ref(), s);
        }
    }

    // ── public API ────────────────────────────────────────────────────────────

    /// Delete a UoW entirely. Returns `true` if one was removed. Persists the removal.
    /// The UI gates this behind an "are you sure?" confirmation.
    pub fn delete(&self, story_id: &str) -> bool {
        let removed = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            map.remove(story_id).is_some()
        };
        if removed {
            self.flush();
        }
        removed
    }

    /// Delete several UoWs at once and persist once. When the write fails nothing is removed
    /// (memory and file agree) and the error is returned. Returns how many were removed.
    pub fn remove_many(&self, story_ids: &[String]) -> std::io::Result<usize> {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let kept: HashMap<String, UnitOfWork> = map
            .iter()
            .filter(|(id, _)| !story_ids.iter().any(|s| s == *id))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let removed = map.len() - kept.len();
        if removed == 0 {
            return Ok(0);
        }
        if let Some(p) = &self.path {
            let next = self
                .next_native
                .lock()
                .map_err(|_| std::io::Error::other("uow counter poisoned"))?;
            let file = StoreFileRef {
                version: 2,
                next_native_number: *next,
                units: &kept,
            };
            let json = serde_json::to_string(&file).map_err(std::io::Error::other)?;
            std::fs::write(p.as_ref(), json)?;
        }
        *map = kept;
        Ok(removed)
    }

    /// Return the UoW for `story_id`, creating a default one if it does not exist yet.
    ///
    /// When this materializes a NEW UoW it persists immediately. Without this, a UoW
    /// created via `/api/uow/from-workitem` (which only calls `get_or_create`, with no
    /// follow-up mutating call) never reached `uow.json` and vanished between sessions —
    /// the architect would create UoWs and find them gone on reopening Camerata.
    pub fn get_or_create(&self, story_id: &str) -> UnitOfWork {
        // Materialize under the lock, then release it BEFORE flushing (flush re-locks the
        // same mutex — flushing while holding the guard would deadlock).
        let (uow, created) = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let created = !map.contains_key(story_id);
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    updated: Self::now_rfc3339(),
                    ..UnitOfWork::keyed(story_id)
                })
                .clone();
            (uow, created)
        };
        if created {
            self.flush();
        }
        uow
    }

    /// ROUTES-8: return the UoW for `story_id` WITHOUT creating one, or `None` if absent.
    ///
    /// READ handlers (`GET /api/uow/:id`, attachments, diagram, and the mockup parent lookup)
    /// must use this, not `get_or_create`: a GET with a typo'd / non-existent id used to
    /// materialize AND PERSIST a junk empty UoW that then showed up in every list view. A read
    /// has no business writing. `get_or_create` remains for WRITE paths that legitimately
    /// upsert (author, attach, diagram-set, publish, run start).
    pub fn get(&self, story_id: &str) -> Option<UnitOfWork> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id).cloned()
    }

    /// ROUTES-8: return the stored UoW for `story_id`, or a TRANSIENT default (with the
    /// `story_id` set) that is NOT persisted. For read handlers that must always return a
    /// UoW-shaped body (e.g. `GET /api/uow/:id`) but must not write a junk record for an
    /// unknown id. The prior `get_or_create` behaviour persisted the default; this does not.
    pub fn get_or_default(&self, story_id: &str) -> UnitOfWork {
        self.get(story_id)
            .unwrap_or_else(|| UnitOfWork::keyed(story_id))
    }

    /// The repository of the unit `story_id` ([`UnitOfWork::repo`]). Reads without creating:
    /// an unknown id resolves like a fresh unit for that key would. `None` when the unit names
    /// no repository.
    pub fn repo_for(&self, story_id: &str) -> Option<String> {
        self.get_or_default(story_id).repo().map(str::to_string)
    }

    /// The numeric story-id reference for Camerata's commit and PR messages on the unit
    /// `story_id` ([`UnitOfWork::commit_reference`]). Reads without creating.
    pub fn commit_reference_for(&self, story_id: &str) -> String {
        self.get_or_default(story_id).commit_reference()
    }

    /// Create a NATIVE unit of work: tracked by Camerata itself, with no board and no tracker
    /// item. The key is `uow-<token>`; the unit gets the next native number (a counter that
    /// only goes up and is saved with the store, so a deleted unit's number is never handed
    /// out again), the repository it works in (`None` to pick it at Intake), and the creating
    /// project. Persists immediately and returns the unit.
    ///
    /// # Errors
    ///
    /// When `repo` is given but is not an `OWNER/REPO` coordinate
    /// ([`camerata_api_types::uow::validate_repo_name`]); nothing is created.
    pub fn create_native(
        &self,
        repo: Option<String>,
        project_id: Option<String>,
    ) -> Result<UnitOfWork, String> {
        let repo = repo.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
        if let Some(repo) = repo.as_deref() {
            camerata_api_types::uow::validate_repo_name(repo)?;
        }
        let id = format!("uow-{}", Self::next_draft_token());
        let now = Self::now_rfc3339();
        let uow = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let mut next = self.next_native.lock().expect("uow counter poisoned");
            let highest = map
                .values()
                .filter_map(|u| u.native_number)
                .max()
                .unwrap_or(0);
            let number = (*next).max(highest + 1).max(1);
            *next = number + 1;
            let uow = UnitOfWork {
                story_id: id.clone(),
                repo,
                native_number: Some(number),
                project_id,
                updated: now,
                ..Default::default()
            };
            map.insert(id.clone(), uow.clone());
            uow
        };
        self.flush();
        Ok(uow)
    }

    /// Create a blank DRAFT UoW with an empty authoring state and no work item.
    ///
    /// The key is a draft id (`draft-<uuid>`); the UoW carries `authoring =
    /// Some(default)` and `work_item` stays unset (resolved as `None` by `/api/uows`).
    /// The draft id is the UoW key for its whole lifecycle: after publish the work-item
    /// reference is carried on the spine story, so the key is never re-mapped (see the
    /// build decision doc). Persists immediately. Returns the created UoW.
    pub fn create_blank(&self) -> UnitOfWork {
        self.create_blank_with_parent(None, None)
    }

    /// Create a blank DRAFT UoW with an optional `parent_id` and an optional
    /// `project_id`. When `parent_id` is `Some`, the normalized number string is stored on
    /// the UoW and carried through to the publish step, where a native GitHub sub-issue link
    /// is created. When `project_id` is `Some`, the draft is scoped to that project so it
    /// appears in that project's `list_for_project` view (and only that project's) even
    /// though it has no resolvable repo yet. Otherwise identical to [`Self::create_blank`].
    pub fn create_blank_with_parent(
        &self,
        parent_id: Option<String>,
        project_id: Option<String>,
    ) -> UnitOfWork {
        let id = format!("draft-{}", Self::next_draft_token());
        let now = Self::now_rfc3339();
        let uow = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = UnitOfWork {
                story_id: id.clone(),
                authoring: Some(AuthoringState::default()),
                parent_id,
                project_id,
                updated: now,
                ..Default::default()
            };
            map.insert(id.clone(), uow.clone());
            uow
        };
        self.flush();
        uow
    }

    /// Set (or clear) the `parent_id` on an existing DRAFT UoW. The architect picks the
    /// parent issue from the authoring screen itself (rather than up front in the nav), so
    /// this updates the stored value the publish step later consumes to create a native
    /// GitHub sub-issue link. `parent_id = None` clears any previously-set parent. Returns
    /// the updated UoW (a no-op clone when the story id is unknown). Persists.
    pub fn set_draft_parent(&self, story_id: &str, parent_id: Option<String>) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            uow.parent_id = parent_id;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Append a chat turn to a draft UoW's authoring state and overwrite the current
    /// draft title/body. The first user message is also recorded as the
    /// `requirements_prompt` (when it is still empty). Materializes an authoring state
    /// if the UoW does not have one yet. Returns the updated UoW.
    ///
    /// `user_message` / `ai_reply` are appended in that order (user first, then ai).
    /// `draft_title` / `draft_body` replace the current draft. Persists.
    #[allow(clippy::too_many_arguments)]
    pub fn append_authoring_turn(
        &self,
        story_id: &str,
        user_message: &str,
        ai_reply: &str,
        draft_title: &str,
        draft_body: &str,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            let st = uow.authoring.get_or_insert_with(AuthoringState::default);
            if st.requirements_prompt.trim().is_empty() {
                st.requirements_prompt = user_message.to_string();
            }
            st.chat.push(AuthorChatMessage {
                role: "user".to_string(),
                text: user_message.to_string(),
            });
            st.chat.push(AuthorChatMessage {
                role: "ai".to_string(),
                text: ai_reply.to_string(),
            });
            st.draft_title = draft_title.to_string();
            st.draft_body = draft_body.to_string();
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Link a (draft) UoW to a newly-created work item: set its `work_item` reference
    /// to the canonical story id. The UoW KEY is NOT changed (the draft id stays the
    /// key; the work-item ref carries the real `owner/repo#num`). Appends a history
    /// entry so the publish act is visible in the timeline. Returns the updated UoW.
    pub fn link_work_item(&self, story_id: &str, work_item_story_id: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.work_item = Some(work_item_story_id.to_string());
            // The published issue becomes the draft's tracker link and repository.
            uow.adopt_legacy_github_key();
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "authored".to_string(),
                text: format!(
                    "Story authored with AI and published to the board: {work_item_story_id}"
                ),
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// All known UoWs, in arbitrary order.
    pub fn list(&self) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .cloned()
            .collect()
    }

    /// UoWs whose repo is in `repos`, resolved purely by repo (NO project-id scoping).
    ///
    /// The repo is the unit's own ([`UnitOfWork::repo`]): a draft published to an issue took
    /// the issue's repository when it was linked, while its KEY stays the original `draft-…`
    /// id. This keeps a LINKED draft visible under its work item's project while still
    /// EXCLUDING an unlinked draft that names no repository.
    ///
    /// Use this for repo-only sweeps (e.g. the startup worktree teardown that unions every
    /// project's repos): a blank draft has no worktree and no resolvable repo, so it must
    /// NOT be included. For an active-project view that should also include that project's
    /// own blank drafts, use [`Self::list_for_project`].
    pub fn list_for_repos(&self, repos: &[String]) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .filter(|u| u.repo().is_some_and(|r| repos.iter().any(|p| p == r)))
            .cloned()
            .collect()
    }

    /// UoWs visible to the project `project_id` whose repos are `repos`.
    ///
    /// A UoW is included when EITHER:
    /// - it was created by this project (`u.project_id == Some(project_id)`) — this is what
    ///   brings a brand-new blank draft (no `work_item`, `draft-<uuid>` key, no resolvable
    ///   repo) into its OWN project's view, OR
    /// - its repo (resolved `work_item` → else `story_id`) is in `repos` — the normal
    ///   repo-resident UoW path.
    ///
    /// Cross-project isolation is preserved: another project's draft has a DIFFERENT
    /// `project_id` and no in-`repos` repo, so it is excluded here.
    pub fn list_for_project(&self, project_id: &str, repos: &[String]) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .filter(|u| {
                if u.project_id.as_deref() == Some(project_id) {
                    return true;
                }
                u.repo().is_some_and(|r| repos.iter().any(|p| p == r))
            })
            .cloned()
            .collect()
    }

    /// Return `true` when the story's UoW has an evidence record with a critical
    /// scoped-scan finding that blocks sign-off. Reads under the mutex so the result
    /// reflects the CURRENT (not a snapshot) state.
    ///
    /// # BUG-12 partial mitigation
    ///
    /// The `sign_off_run` handler in `lib.rs` calls `get_or_create` to snapshot the
    /// UoW, checks `snapshot.is_sign_off_blocked()`, and then calls `uow.sign_off`.
    /// Between the snapshot and the sign-off mutation a concurrent `attach_evidence`
    /// could change the block state. Using THIS method instead of snapshotting reduces
    /// the window to the gap between the method returning and the sign_off call, but
    /// does not fully eliminate the race (a full fix requires the block check inside
    /// the sign_off mutex, which requires touching lib.rs — out of this agent's confine).
    /// The single-server architecture makes the race extremely unlikely in practice.
    pub fn is_sign_off_blocked(&self, story_id: &str) -> bool {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id)
            .map(|uow| uow.is_sign_off_blocked())
            .unwrap_or(false)
    }

    /// Set the dev status for a story's UoW, creating it if needed.
    pub fn set_status(&self, story_id: &str, status: DevStatus) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.dev_status = status;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// The findings of a story's unit that are still `Open`, oldest first. A read: it never
    /// creates a unit.
    pub fn open_review_findings(&self, story_id: &str) -> Vec<RecordedReviewFinding> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id)
            .map(|u| {
                u.review_findings
                    .iter()
                    .filter(|f| matches!(f.status, ReviewFindingStatus::Open))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Record one Layer-3 review of a story's unit (creating it if needed).
    ///
    /// `findings` are what the review reported. A finding with the same `(severity, title)` as
    /// one still `Open` is the same finding and stays `Open` (not added twice); every other
    /// finding is added `Open`. LOW findings of a passing review are recorded too: the architect
    /// decides them at sign-off.
    ///
    /// `confirmed_fixed` are the titles the reviewer verified gone (`[FIXED]` lines of a
    /// trustworthy reply). An `Open` finding becomes `Fixed { run_id, iteration }` ONLY when its
    /// title is confirmed and this review did not report it again. A finding the review merely
    /// failed to mention stays `Open`: silence is not evidence. Returns how many findings this
    /// review marked fixed.
    pub fn record_review_findings(
        &self,
        story_id: &str,
        run_id: &str,
        iteration: usize,
        findings: &[crate::review_agent::ReviewFinding],
        confirmed_fixed: &[String],
    ) -> usize {
        let severity_wire = |f: &crate::review_agent::ReviewFinding| match f.severity {
            crate::review_agent::ReviewSeverity::High => "high",
            crate::review_agent::ReviewSeverity::Medium => "medium",
            crate::review_agent::ReviewSeverity::Low => "low",
        };
        // Titles compare ignoring case and runs of whitespace.
        let norm = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        let confirmed: Vec<String> = confirmed_fixed.iter().map(|t| norm(t)).collect();
        let reported: Vec<String> = findings.iter().map(|f| norm(&f.title)).collect();
        let mut fixed = 0usize;
        {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork::keyed(story_id));
            for rec in uow.review_findings.iter_mut() {
                let title = norm(&rec.title);
                if matches!(rec.status, ReviewFindingStatus::Open)
                    && confirmed.contains(&title)
                    && !reported.contains(&title)
                {
                    rec.status = ReviewFindingStatus::Fixed {
                        run_id: run_id.to_string(),
                        iteration,
                    };
                    fixed += 1;
                }
            }
            for f in findings {
                let sev = severity_wire(f);
                let already_open = uow.review_findings.iter().any(|rec| {
                    matches!(rec.status, ReviewFindingStatus::Open)
                        && rec.severity == sev
                        && rec.title == f.title
                });
                if !already_open {
                    uow.review_findings.push(RecordedReviewFinding {
                        run_id: run_id.to_string(),
                        iteration,
                        severity: sev.to_string(),
                        title: f.title.clone(),
                        scenario: f.scenario.clone(),
                        rule: f.rule.clone(),
                        location: f.location.clone(),
                        status: ReviewFindingStatus::Open,
                    });
                }
            }
            uow.updated = Self::now_rfc3339();
        }
        self.flush();
        fixed
    }

    /// Accept one recorded reviewer finding as is, with the architect's reason. Only an
    /// `Open` finding can be accepted. Does NOT write the decision record or history line:
    /// the HTTP handler does, so it can report a failure of either.
    pub fn accept_review_finding(
        &self,
        story_id: &str,
        index: usize,
        by: &str,
        reason: &str,
    ) -> Result<RecordedReviewFinding, AcceptReviewFindingError> {
        let accepted = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .get_mut(story_id)
                .ok_or(AcceptReviewFindingError::NotFound)?;
            let rec = uow
                .review_findings
                .get_mut(index)
                .ok_or(AcceptReviewFindingError::NotFound)?;
            if !matches!(rec.status, ReviewFindingStatus::Open) {
                return Err(AcceptReviewFindingError::NotOpen);
            }
            rec.status = ReviewFindingStatus::Accepted {
                by: by.to_string(),
                reason: reason.to_string(),
                at: Self::now_rfc3339(),
            };
            let accepted = rec.clone();
            uow.updated = Self::now_rfc3339();
            accepted
        };
        self.flush();
        Ok(accepted)
    }

    /// Set (or clear) the branch for a story's UoW.
    pub fn set_branch(&self, story_id: &str, branch: Option<String>) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.branch = branch;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Set (or clear) where a story's UoW came from. Creates the UoW if needed (the
    /// [`Self::set_branch`] idiom).
    pub fn set_source(&self, story_id: &str, source: Option<UowSource>) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork::keyed(story_id));
        uow.source = source;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Record one delta retest's verdict on a story's UoW and append a `retest` history entry
    /// saying so (`history_text`). Creates the UoW if needed.
    pub fn push_retest(&self, story_id: &str, evidence: RetestEvidence, history_text: &str) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork::keyed(story_id));
        uow.retests.push(evidence);
        uow.history.push(HistoryEntry {
            ts: Self::now_rfc3339(),
            kind: "retest".to_string(),
            text: history_text.to_string(),
        });
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Set (or clear) the PR number + url for a story's UoW, creating it if needed,
    /// flushing to disk (mirrors [`Self::set_branch`]). Used both when the console opens
    /// a PR and when discovery backfills a PR opened directly in GitHub. Passing `None`
    /// for both clears the stored PR (e.g. after a closed PR is reconciled away).
    pub fn set_pr(&self, story_id: &str, pr_number: Option<u64>, pr_url: Option<String>) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.pr_number = pr_number;
        uow.pr_url = pr_url;
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    /// Append an entry to the AI development history for a story's UoW.
    pub fn append_history(&self, story_id: &str, kind: &str, text: &str) {
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        let uow = map
            .entry(story_id.to_string())
            .or_insert_with(|| UnitOfWork {
                ..UnitOfWork::keyed(story_id)
            });
        uow.history.push(HistoryEntry {
            ts: Self::now_rfc3339(),
            kind: kind.to_string(),
            text: text.to_string(),
        });
        uow.updated = Self::now_rfc3339();
        drop(map);
        self.flush();
    }

    // ── 3-phase cockpit state (intake / investigation / development / meta) ──────

    /// Set the Intake free-text context for the investigation agent (3-phase doc §3).
    /// Creates the UoW if needed. Returns the updated UoW. Persists.
    pub fn set_intake_context(&self, story_id: &str, context: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.intake.context = context.to_string();
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Replace the per-story repo/branch scope (R6). Out-of-scope repos are dropped from
    /// the in-scope set entirely (the absence of a repo IS its out-of-scope state). Creates
    /// the UoW if needed. Returns the updated UoW. Persists.
    ///
    /// # Errors
    ///
    /// When any scoped repository is not an `OWNER/REPO` coordinate
    /// ([`camerata_api_types::uow::validate_repo_name`]); nothing is recorded.
    pub fn set_intake_repos(
        &self,
        story_id: &str,
        repos: Vec<RepoScope>,
    ) -> Result<UnitOfWork, String> {
        for scope in &repos {
            camerata_api_types::uow::validate_repo_name(&scope.repo)?;
        }
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.intake.repos = repos;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        Ok(updated)
    }

    /// Append one turn to the investigation/refinement agent chat transcript (3-phase
    /// doc §4). `role` is `"user"` or `"agent"`. Creates the UoW if needed. Returns the
    /// updated UoW. Persists.
    pub fn append_investigation_chat(&self, story_id: &str, role: &str, text: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.investigation.chat.push(ChatTurn {
                role: role.to_string(),
                text: text.to_string(),
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Set the prose interface contract + the `crosses_boundary` flag (R3.g / §4.6).
    /// Creates the UoW if needed. Returns the updated UoW. Persists.
    pub fn set_contract(
        &self,
        story_id: &str,
        contract: &str,
        crosses_boundary: bool,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.investigation.contract = contract.to_string();
            uow.investigation.crosses_boundary = crosses_boundary;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Append one turn to the development agent chat transcript (3-phase doc §5). `role`
    /// is `"user"` or `"agent"`. Creates the UoW if needed. Returns the updated UoW. Persists.
    pub fn append_development_chat(&self, story_id: &str, role: &str, text: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.development.chat.push(ChatTurn {
                role: role.to_string(),
                text: text.to_string(),
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Update the 3-phase cockpit meta (viewed phase + per-phase finished flags +
    /// done/archived). Each argument is `Option`: `None` leaves that field unchanged so a
    /// single endpoint can patch any subset (3-phase doc §2 / §7). Creates the UoW if
    /// needed. Returns the updated UoW. Persists.
    #[allow(clippy::too_many_arguments)]
    pub fn set_meta(
        &self,
        story_id: &str,
        viewed_phase: Option<PhaseTab>,
        intake_finished: Option<bool>,
        investigation_finished: Option<bool>,
        development_finished: Option<bool>,
        done: Option<bool>,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            if let Some(p) = viewed_phase {
                uow.meta.viewed_phase = p;
            }
            if let Some(b) = intake_finished {
                uow.meta.intake_finished = b;
            }
            if let Some(b) = investigation_finished {
                uow.meta.investigation_finished = b;
            }
            if let Some(b) = development_finished {
                uow.meta.development_finished = b;
            }
            if let Some(b) = done {
                uow.meta.done = b;
            }
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Record an architect's sign-off on a story's governed run (issue #21). Sets the
    /// `sign_off` and also appends a `sign_off` history entry so the act shows in the
    /// AI development timeline. Returns the updated UoW. Camerata never calls this on
    /// its own — it is driven solely by the explicit sign-off action.
    pub fn sign_off(
        &self,
        story_id: &str,
        by: &str,
        run_id: &str,
        note: Option<&str>,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let sign_off = SignOff {
            ts: now.clone(),
            by: by.to_string(),
            run_id: run_id.to_string(),
            note: note.map(|s| s.to_string()),
        };
        let history_text = match note.filter(|n| !n.trim().is_empty()) {
            Some(n) => format!("Run {run_id} signed off by {by}: {n}"),
            None => format!("Run {run_id} signed off by {by}"),
        };
        // ── BUG-UOW-3 fix: capture the frozen decision snapshot atomically ────
        //
        // The hook (PROC-STORY-DOCS-1) must receive the decision set that gated the
        // sign-off. Previously `decisions_for` was called AFTER the mutex was released
        // and the flush was done; a concurrent `set_decisions` between the flush and
        // the `decisions_for` call could update `uow.decisions`, so the hook saw
        // decisions that DIDN'T gate the sign-off event. For an audit system this is a
        // coherence bug: the `StoryCompletion` could describe a different decision set
        // than what the gate evaluated.
        //
        // Fix: capture `uow.decisions.clone()` INSIDE the same mutex block where the
        // sign-off is written, before the lock is released. The hook then receives this
        // frozen snapshot regardless of any concurrent writes that happen after the lock.
        let (mut updated, decisions_snapshot) = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.sign_off = Some(sign_off.clone());
            // ── BUG-9 fix: propagate sign-off into the durable evidence record ───
            // Previously only the PR-comment clone (`evidence_for_pr` in lib.rs)
            // received the sign-off; the UoW's own `evidence` field kept `sign_off:
            // None` and the pre-sign-off hash. A QA reviewer reading `uow.evidence`
            // directly (via the cockpit or any downstream verifier) saw evidence with
            // the sign-off absent. Fix: update the persisted evidence in-place and
            // recompute its hash so the durable record is the authoritative signed-off
            // state. The lib.rs PR-comment clone then reads the already-set sign-off
            // off `uow.sign_off` and may redundantly call `set_sign_off` — that is
            // idempotent so the redundancy is harmless.
            if let Some(ev) = uow.evidence.as_mut() {
                ev.set_sign_off(&sign_off);
                ev.compute_hash();
            }
            // Advance the lifecycle stage to SignedOff when the UoW is at AwaitingQa
            // (the legal point). Sign-off is the explicit, never-automatic QA gate; if
            // the stage is somewhere else (e.g. a manual sign-off before the stage was
            // driven there) we still record the sign-off but leave the stage, since the
            // pure state machine forbids the jump and we never fabricate a transition.
            if let Ok(next) = uow.stage.sign_off() {
                let from = uow.stage;
                uow.stage = next;
                uow.history.push(HistoryEntry {
                    ts: now.clone(),
                    kind: "stage".to_string(),
                    text: format!("Stage advanced: {} → {}", from.label(), next.label()),
                });
            }
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "sign_off".to_string(),
                text: history_text,
            });
            uow.updated = now;
            // Freeze the decision set atomically with the sign-off (BUG-UOW-3).
            let snapshot = uow.decisions.clone();
            (uow.clone(), snapshot)
        };
        self.flush();

        // ── Post-story documentation hook (PROC-STORY-DOCS-1) ────────────────
        // The sign-off is already persisted above. The hook runs best-effort:
        // a doc-write failure is logged to stderr but never propagates so the
        // caller always receives the signed-off UoW regardless of hook outcome.
        if let Some(hook) = &self.post_story_hook {
            // Use the frozen decision snapshot captured atomically at sign-off time
            // (BUG-UOW-3). Do NOT re-read via decisions_for here: any concurrent
            // set_decisions call after the mutex was released would produce a snapshot
            // that no longer matches what the gate evaluated.
            let decisions = decisions_snapshot;
            // Derive a run summary from the most recent gate provenance stamped on
            // the UoW. If no provenance exists yet, produce a minimal summary.
            let run_summary = updated
                .gate_provenance
                .as_ref()
                .map(|p| {
                    format!(
                        "Run {} completed (mode: {}): {} allowed, {} denied ({} bounces).",
                        p.run_id, p.mode, p.allow_count, p.deny_count, p.total_bounces
                    )
                })
                .unwrap_or_else(|| format!("Story {} signed off.", story_id));
            let workspace_root = self
                .workspace_root
                .clone()
                .unwrap_or_else(|| PathBuf::from("."));
            let completion = StoryCompletion {
                story_id: story_id.to_string(),
                decisions,
                run_summary,
                workspace_root,
                signed_off_at: updated
                    .sign_off
                    .as_ref()
                    .map(|s| s.ts.clone())
                    .unwrap_or_else(Self::now_rfc3339),
            };
            match hook.emit(&completion) {
                Ok(files) if !files.is_empty() => {
                    // Record the emitted file paths in the UoW history so the
                    // architect can see where the drafts landed.
                    let paths = files
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let summary = format!("Story docs emitted (DRAFT): {paths}");
                    self.append_history(story_id, "story_docs", &summary);
                    // Re-read after the history append so the returned UoW
                    // reflects the doc-emit history entry.
                    updated = self.get_or_create(story_id);
                }
                Ok(_) => {
                    // Empty result: either an INTENTIONAL no-op (mechanical-minimum) or a
                    // RECOGNIZED-BUT-UNIMPLEMENTED convention (living-central-docs /
                    // adr-per-change). For the latter, record an honest history line so
                    // sign-off never silently claims documentation was handled when the hook
                    // emitted nothing (PROC-STORY-DOCS-1). Intentional no-ops record nothing.
                    if let Some(notice) = hook.unimplemented_notice() {
                        self.append_history(story_id, "story_docs", &notice);
                        // Re-read so the returned UoW reflects the honest history entry.
                        updated = self.get_or_create(story_id);
                    }
                }
                Err(e) => {
                    // Hook failure is non-fatal: the sign-off is already persisted.
                    // Log to stderr and continue.
                    eprintln!("[camerata] post-story doc hook failed for {story_id}: {e:#}");
                }
            }
        }

        updated
    }

    // ── lifecycle (Pillar 2) ────────────────────────────────────────────────────

    /// Replace the full set of decision records for a story's UoW. Used when the
    /// investigation phase surfaces (or the architect approves/rejects) decisions; the
    /// governed-dev gate reads these to decide whether development may start.
    ///
    /// When an [`ArtifactStore`] is attached, this ALSO records the new decision set as
    /// a fresh revision in the central store (ROUTE-A) so the per-story decision history
    /// is queryable + versioned. The inline `decisions` field is kept in sync as the
    /// read cache + back-compat carrier.
    pub fn set_decisions(&self, story_id: &str, decisions: Vec<DecisionRecord>) -> UnitOfWork {
        let now = Self::now_rfc3339();
        // Persist to the artifact store first (best-effort) so the durable history is
        // recorded; the in-memory/JSON write below is the authoritative read cache.
        self.persist_decisions(story_id, &decisions);
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.decisions = decisions;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// The current decision set for a story, read THROUGH the artifact store when one
    /// is attached (the source of truth for decision history), falling back to the
    /// inline `decisions` cache otherwise.
    ///
    /// On the store-backed path this also performs the one-time hydrate of any inline
    /// decisions loaded from an older `uow.json` that have no store revision yet, so the
    /// migration is lazy and lossless: the first read of a legacy UoW seeds the store.
    /// The returned set is the authoritative decision state the gate should use.
    ///
    /// # Concurrency fixes (BUG-UOW-2)
    ///
    /// The previous implementation acquired the in-memory mutex twice: once in
    /// `get_or_create` (released) and again when syncing `from_store` back into the
    /// inline cache. Between those two acquisitions a concurrent `set_decisions` could
    /// update `uow.decisions`; the second lock then overwrote that concurrent write with
    /// the stale `from_store` snapshot (TOCTOU race).
    ///
    /// Fix: the inline snapshot and the cache-sync write now happen inside a single
    /// lock scope. The store read (async, via `block_on_artifacts`) intentionally
    /// happens OUTSIDE the lock (blocking under the mutex would deadlock), but the
    /// cache write compares against the CURRENT in-memory decisions (re-read under the
    /// lock) rather than the snapshot taken before the store read.
    ///
    /// # Store round-trip deduplication (BUG-UOW-4)
    ///
    /// `hydrate_inline_decisions_into_store` returns the store-side decision set it
    /// already loaded during the idempotency check, so `decisions_for` reuses that
    /// result instead of issuing a second `load_decisions_from_store` query.
    pub fn decisions_for(&self, story_id: &str) -> Vec<DecisionRecord> {
        // ROUTES-8: this is a READ (the decisions-review GET calls it), so it must NOT
        // create a UoW for an unknown/typo'd id. Snapshot the inline cache without inserting;
        // an absent story yields an empty decisions slice (and the store branch below, if
        // any, hydrates real decisions on demand).
        let inline = {
            let map = self.mem.lock().expect("uow mutex poisoned");
            map.get(story_id)
                .map(|uow| uow.decisions.clone())
                .unwrap_or_default()
        };
        if self.artifacts.is_none() {
            return inline;
        }
        // Lazy back-compat migration: seed the store from legacy inline decisions.
        // Returns the current store contents (either pre-existing or the just-written
        // inline slice), avoiding a second store round-trip (BUG-UOW-4).
        let from_store_opt = match self.hydrate_inline_decisions_into_store(story_id, &inline) {
            Some(from_hydrate) => Some(from_hydrate),
            // No hydrate ran (empty inline or just seeded — no revision existed):
            // fall through to a direct store read.
            None => self.load_decisions_from_store(story_id),
        };
        match from_store_opt {
            Some(from_store) => {
                // Keep the inline cache coherent with the store's source of truth so a
                // subsequent `uow.json` flush reflects the same decisions.
                // Compare against the CURRENT in-memory decisions inside a fresh lock
                // acquisition to avoid overwriting a concurrent `set_decisions` write
                // (BUG-UOW-2).
                {
                    let mut map = self.mem.lock().expect("uow mutex poisoned");
                    if let Some(uow) = map.get_mut(story_id) {
                        if uow.decisions != from_store {
                            uow.decisions = from_store.clone();
                        }
                    }
                }
                self.flush();
                from_store
            }
            None => inline,
        }
    }

    // ── investigation notes (ROUTE-A) ───────────────────────────────────────────

    /// Persist a story's investigation note into the central [`ArtifactStore`] as a new
    /// revision (ROUTE-A), keyed by the `"{story_id}/investigation"` artifact id with
    /// actor + op provenance. One investigation note exists per story; each save is a
    /// new revision so the architect can diff the agent's first draft against revisions.
    ///
    /// Returns the recorded revision's version number on success, or `None` when no
    /// artifact store is attached (the investigation phase is store-backed only — unlike
    /// decisions, there is no inline-on-the-UoW fallback home for the note).
    ///
    /// The `actor` recorded is derived from the note's own provenance so a
    /// `mark_reviewed` save is attributed to the architect and an authoring save to the AI.
    pub fn set_investigation_note(&self, note: &InvestigationArtifact) -> Option<i64> {
        let artifacts = self.artifacts.clone()?;
        let aid = investigation_artifact_id(&note.story_id);
        let payload = encode(note).ok()?;
        let actor = match note.provenance.actor {
            camerata_worktracker::investigation::RevisionActor::User => EditActor::User,
            camerata_worktracker::investigation::RevisionActor::Ai => EditActor::Ai,
        };
        let now = chrono::Utc::now();
        let rev = self.block_on_artifacts(async move {
            let existing = artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::InvestigationNote, &aid)
                .await
                .ok()
                .flatten();
            let op = if existing.is_some() {
                RevisionOp::Update
            } else {
                RevisionOp::Create
            };
            artifacts
                .record_revision(&NewRevision::new(
                    UOW_ARTIFACT_PROJECT,
                    ArtifactKind::InvestigationNote,
                    &aid,
                    actor,
                    op,
                    payload,
                    now,
                ))
                .await
                .ok()
        })??;
        Some(rev.version)
    }

    /// Mark a story's current investigation note as REVIEWED by the architect, persisting
    /// the reviewed copy as a new revision (provenance → User) and appending a history
    /// entry. This is the ROUTE-B check the development gate relies on alongside the
    /// decision gate.
    ///
    /// Returns a [`ReviewOutcome`] so callers can distinguish the idempotent
    /// already-reviewed case (still a success) from the error case where no note exists
    /// to review at all.
    pub fn mark_investigation_reviewed(&self, story_id: &str) -> ReviewOutcome {
        let Some(note) = self.investigation_note_for(story_id) else {
            return ReviewOutcome::NoNote;
        };
        if note.reviewed {
            // Idempotent: already reviewed, so no new revision, but this is a success.
            return ReviewOutcome::AlreadyReviewed;
        }
        let reviewed = note.mark_reviewed(chrono::Utc::now());
        let Some(version) = self.set_investigation_note(&reviewed) else {
            return ReviewOutcome::NoNote;
        };
        self.append_history(
            story_id,
            "note",
            "Investigation note marked reviewed by the architect.",
        );
        ReviewOutcome::NewlyReviewed(version)
    }

    /// Read a story's current investigation note from the central [`ArtifactStore`],
    /// or `None` when no store is attached, no note has been recorded, or the latest
    /// revision is a deletion.
    pub fn investigation_note_for(&self, story_id: &str) -> Option<InvestigationArtifact> {
        let artifacts = self.artifacts.clone()?;
        let aid = investigation_artifact_id(story_id);
        let rev = self.block_on_artifacts(async move {
            artifacts
                .current_artifact(UOW_ARTIFACT_PROJECT, ArtifactKind::InvestigationNote, &aid)
                .await
                .ok()
                .flatten()
        })??;
        rev.decode::<InvestigationArtifact>().ok()
    }

    /// Apply a pure stage transition to a story's UoW, persisting the new stage and
    /// appending a `stage` history entry on success. On failure the UoW is unchanged
    /// and the [`TransitionError`] is returned so the caller can surface exactly why
    /// the move was blocked.
    ///
    /// `transition` is the pure function from the current [`UowStage`] to the next one
    /// (e.g. `|s| s.begin_investigation()`), so all the rule enforcement lives in
    /// [`crate::lifecycle`] and this method only owns the persistence + history.
    fn apply_transition<F>(
        &self,
        story_id: &str,
        transition: F,
    ) -> Result<UnitOfWork, TransitionError>
    where
        F: FnOnce(UowStage) -> Result<UowStage, TransitionError>,
    {
        let now = Self::now_rfc3339();
        let result = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            match transition(uow.stage) {
                Ok(next) => {
                    let from = uow.stage;
                    uow.stage = next;
                    uow.history.push(HistoryEntry {
                        ts: now.clone(),
                        kind: "stage".to_string(),
                        text: format!("Stage advanced: {} → {}", from.label(), next.label()),
                    });
                    uow.updated = now;
                    Ok(uow.clone())
                }
                Err(e) => Err(e),
            }
        };
        if result.is_ok() {
            self.flush();
        }
        result
    }

    /// Intake → Investigating. See [`UowStage::begin_investigation`].
    pub fn begin_investigation(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        self.apply_transition(story_id, |s| s.begin_investigation())
    }

    /// Investigating → DecisionsApproved, gated by the UoW's current decision records.
    /// See [`UowStage::approve_decisions`].
    pub fn approve_decisions(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        // Read the decisions THROUGH the artifact store (the source of truth) when one
        // is attached, falling back to the inline cache otherwise. The transition then
        // re-locks; cloning is cheap relative to correctness.
        let decisions = self.decisions_for(story_id);
        self.apply_transition(story_id, |s| s.approve_decisions(&decisions))
    }

    /// DecisionsApproved → Development, re-checking the decision gate. See
    /// [`UowStage::start_development`]. Returns the [`TransitionError`] (so the run
    /// start can block + surface why) when the gate is not satisfied.
    pub fn start_development(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        let decisions = self.decisions_for(story_id);
        self.apply_transition(story_id, |s| s.start_development(&decisions))
    }

    /// Development → AwaitingQa. See [`UowStage::finish_development`].
    pub fn finish_development(&self, story_id: &str) -> Result<UnitOfWork, TransitionError> {
        self.apply_transition(story_id, |s| s.finish_development())
    }

    /// Attach the SOC-2 evidence record from a completed governed run onto a story's UoW
    /// (issue #53). Appends an `evidence` history entry so the act is visible in the
    /// AI development timeline. Does NOT change the stage.
    ///
    /// If the evidence record contains a critical scoped-scan finding, that sets a
    /// blocking signal on the UoW (readable via [`UnitOfWork::is_sign_off_blocked`]).
    /// The sign-off handler enforces this block: a Critical finding requires an explicit
    /// waive-with-reason before the `AwaitingQa → SignedOff` transition is allowed.
    pub fn attach_evidence(
        &self,
        story_id: &str,
        evidence: crate::evidence::UowEvidenceRecord,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let has_critical = evidence.is_sign_off_blocked();
        let summary =
            format!(
            "SOC-2 evidence record attached for run {}: {} gate event(s), {} scoped finding(s){}.",
            evidence.run_id,
            evidence.history.len(),
            evidence.scoped_scan.as_ref().map(|s| s.total_findings).unwrap_or(0),
            if has_critical { " — CRITICAL finding blocks sign-off" } else { "" },
        );
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.evidence = Some(evidence);
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "evidence".to_string(),
                text: summary,
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Stamp the frozen gate provenance from a completed run onto a story's UoW and
    /// append a `provenance` history entry. The durable QA-review record (the in-memory
    /// run may be gone; this survives). Does NOT change the stage — call
    /// [`Self::finish_development`] for that.
    ///
    /// Asserts (debug only, BUG-10) that `provenance.total_bounces == provenance.deny_count`.
    /// Prefer [`GateProvenance::new`] over struct literals to prevent mismatches.
    pub fn record_gate_provenance(&self, story_id: &str, provenance: GateProvenance) -> UnitOfWork {
        // BUG-10: total_bounces and deny_count must be identical (same semantic; different
        // vocabulary). Assert in debug mode to catch callers that set them inconsistently.
        debug_assert_eq!(
            provenance.total_bounces, provenance.deny_count,
            "GateProvenance invariant violated: total_bounces ({}) != deny_count ({}). \
             Use GateProvenance::new() to build provenance records.",
            provenance.total_bounces, provenance.deny_count,
        );
        let now = Self::now_rfc3339();
        let summary = format!(
            "Gate provenance recorded for {}: {} allowed, {} denied ({} bounces).",
            provenance.run_id,
            provenance.allow_count,
            provenance.deny_count,
            provenance.total_bounces
        );
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.gate_provenance = Some(provenance);
            uow.history.push(HistoryEntry {
                ts: now.clone(),
                kind: "provenance".to_string(),
                text: summary,
            });
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    // ── Attachment methods ─────────────────────────────────────────────────────

    /// Add or replace a named attachment on a UoW. If an attachment with the same
    /// `name` already exists it is replaced (last-writer-wins per name). Persists.
    pub fn add_attachment(&self, story_id: &str, attachment: UowAttachment) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            if let Some(pos) = uow
                .attachments
                .iter()
                .position(|a| a.name == attachment.name)
            {
                uow.attachments[pos] = attachment;
            } else {
                uow.attachments.push(attachment);
            }
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Remove a named attachment from a UoW. Idempotent. Persists.
    pub fn remove_attachment(&self, story_id: &str, name: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.attachments.retain(|a| a.name != name);
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Store (or replace) the AI-generated Mermaid diagram text for a UoW.
    /// Idempotent: calling again with a different text replaces the previous diagram.
    pub fn set_diagram(&self, story_id: &str, text: String) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.diagram = Some(text);
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Clear the stored diagram for a UoW. Idempotent when none is set.
    pub fn clear_diagram(&self, story_id: &str) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    ..UnitOfWork::keyed(story_id)
                });
            uow.diagram = None;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    // ── Design-tree methods ────────────────────────────────────────────────────

    /// Create a blank DRAFT UoW that is a node in a design tree. Analogous to
    /// `create_blank_with_parent` but sets `node_type` (the schema type) and
    /// `draft_parent_id` (the parent node's draft story_id, forming the N-level
    /// tree pre-publish). The `authoring` state is initialized so the node can
    /// receive per-node author turns. Persists immediately.
    pub fn create_blank_design(
        &self,
        node_type: Option<String>,
        draft_parent_id: Option<String>,
        project_id: Option<String>,
    ) -> UnitOfWork {
        let id = format!("draft-{}", Self::next_draft_token());
        let now = Self::now_rfc3339();
        // A design node with NO draft parent IS the design root: stamp the explicit
        // marker + default the design status to draft. A child node (draft_parent_id
        // set) is never a root, so it carries neither.
        let is_design_root = draft_parent_id.is_none();
        let design_status = if is_design_root {
            Some("draft".to_string())
        } else {
            None
        };
        let uow = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = UnitOfWork {
                story_id: id.clone(),
                authoring: Some(AuthoringState::default()),
                node_type,
                draft_parent_id,
                project_id,
                is_design_root,
                design_status,
                updated: now,
                ..Default::default()
            };
            map.insert(id.clone(), uow.clone());
            uow
        };
        self.flush();
        uow
    }

    /// Replace the proposed children on a design node. Called after the design-mode
    /// author endpoint parses the AI's response. Clears any previously-dropped set (a
    /// fresh author turn recomputes both). Persists immediately.
    pub fn set_proposed_children(
        &self,
        story_id: &str,
        children: Vec<ProposedChild>,
    ) -> UnitOfWork {
        self.set_proposed_and_dropped_children(story_id, children, Vec::new())
    }

    /// Replace BOTH the kept (`proposed_children`) and dropped (`dropped_children`) sets
    /// on a design node in one write. The design-mode author endpoint computes the
    /// dropped set (children whose `node_type` is not allowed under this node's type) and
    /// the kept set (the remainder) and persists them together so the Design Canvas can
    /// render the drop as a visible outcome rather than showing nothing. Persists
    /// immediately.
    pub fn set_proposed_and_dropped_children(
        &self,
        story_id: &str,
        proposed: Vec<ProposedChild>,
        dropped: Vec<ProposedChild>,
    ) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            uow.proposed_children = proposed;
            uow.dropped_children = dropped;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Replace the per-node publish repo assignment (`owner/repo` targets). An empty list
    /// means "not chosen yet"; publish then falls back to the design's project repos.
    /// Creates the UoW if needed. Returns the updated UoW. Persists immediately.
    pub fn set_publish_repos(&self, story_id: &str, repos: Vec<String>) -> UnitOfWork {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map
                .entry(story_id.to_string())
                .or_insert_with(|| UnitOfWork {
                    authoring: Some(AuthoringState::default()),
                    ..UnitOfWork::keyed(story_id)
                });
            uow.publish_repos = repos;
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        updated
    }

    /// Walk the design tree rooted at `root_id` and return all nodes in BFS order
    /// (root first, then children at increasing depth). Returns an empty vec when the
    /// root is not found. Tracks visited ids to prevent infinite loops if a cycle is
    /// somehow present in the data.
    pub fn list_design_tree(&self, root_id: &str) -> Vec<UnitOfWork> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        let root = match map.get(root_id) {
            Some(r) => r.clone(),
            None => return vec![],
        };
        let mut result = vec![root];
        let mut visited: std::collections::HashSet<String> =
            std::collections::HashSet::from([root_id.to_string()]);
        let mut to_expand: std::collections::VecDeque<String> =
            std::collections::VecDeque::from([root_id.to_string()]);
        while let Some(parent_id) = to_expand.pop_front() {
            for uow in map.values() {
                if uow.draft_parent_id.as_deref() == Some(parent_id.as_str())
                    && !visited.contains(&uow.story_id)
                {
                    visited.insert(uow.story_id.clone());
                    to_expand.push_back(uow.story_id.clone());
                    result.push(uow.clone());
                }
            }
        }
        result
    }

    /// Remove the node `node_id` and all its descendants from the design tree.
    /// Returns the list of removed story ids. Idempotent: removing a non-existent
    /// node returns an empty list.
    pub fn remove_design_subtree(&self, node_id: &str) -> Vec<String> {
        // Single lock acquisition: BFS to collect all ids, then remove them all.
        let mut map = self.mem.lock().expect("uow mutex poisoned");
        if !map.contains_key(node_id) {
            return vec![];
        }
        let mut ids = vec![node_id.to_string()];
        let mut visited: std::collections::HashSet<String> =
            std::collections::HashSet::from([node_id.to_string()]);
        let mut idx = 0;
        while idx < ids.len() {
            let parent = ids[idx].clone();
            for uow in map.values() {
                if uow.draft_parent_id.as_deref() == Some(parent.as_str())
                    && !visited.contains(&uow.story_id)
                {
                    visited.insert(uow.story_id.clone());
                    ids.push(uow.story_id.clone());
                }
            }
            idx += 1;
        }
        for id in &ids {
            map.remove(id);
        }
        drop(map);
        if !ids.is_empty() {
            self.flush();
        }
        ids
    }

    /// Enumerate the DESIGN ROOTS owned by `project_id`.
    ///
    /// A UoW qualifies iff it is a design root (`is_design_root == true`), has no
    /// `draft_parent_id` (defensive: a root never has a parent), and was created by
    /// this project (`project_id == Some(project_id)`). This deliberately excludes
    /// child design nodes, other projects' designs, and non-design draft UoWs. The
    /// caller sorts (the design-list endpoint sorts newest-first by `updated`).
    pub fn list_design_roots_for_project(&self, project_id: &str) -> Vec<UnitOfWork> {
        self.mem
            .lock()
            .expect("uow mutex poisoned")
            .values()
            .filter(|u| {
                u.is_design_root
                    && u.draft_parent_id.is_none()
                    && u.project_id.as_deref() == Some(project_id)
            })
            .cloned()
            .collect()
    }

    /// Return the design ROOT for `story_id`, or `None` when the id is not a known
    /// design root (unknown id, or a UoW that is not a design root). Used by the
    /// design-status and design-delete endpoints to 404 non-design ids.
    pub fn get_design_root(&self, story_id: &str) -> Option<UnitOfWork> {
        let map = self.mem.lock().expect("uow mutex poisoned");
        map.get(story_id).filter(|u| u.is_design_root).cloned()
    }

    /// Set the Design-Canvas status (`"draft"` | `"published"` | `"archived"`) on a
    /// design ROOT. Returns the updated root, or `None` when `story_id` is not a design
    /// root (so the caller can 404). Validation of the status STRING is the caller's job
    /// (the endpoint rejects unknown values with 400); this method trusts its input.
    /// Persists on success.
    pub fn set_design_status(&self, story_id: &str, status: &str) -> Option<UnitOfWork> {
        let now = Self::now_rfc3339();
        let updated = {
            let mut map = self.mem.lock().expect("uow mutex poisoned");
            let uow = map.get_mut(story_id).filter(|u| u.is_design_root)?;
            uow.design_status = Some(status.to_string());
            uow.updated = now;
            uow.clone()
        };
        self.flush();
        Some(updated)
    }
}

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
