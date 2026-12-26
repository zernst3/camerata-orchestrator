//! The 3-phase cockpit types (`PhaseTab`, `UowMeta`, stage mapping), the UoW view types, the UoW
//! fetch, its run branch, and the status and lifecycle transition posts.

use super::*;

/// The governed-development lifecycle stage of a Unit of Work (Pillar 2) — the canonical
/// enum from the shared `camerata-api-types` leaf (Phase G cleanup: this was a hand-kept
/// mirror; the api-types version is the exact type the server serializes, with identical
/// serde names, `label()`, and `ordinal()`). Orthogonal to (and richer than) `DevStatus`.
pub(in crate::cockpit) use camerata_api_types::lifecycle::UowStage;

// ── 3-phase cockpit types ─────────────────────────────────────────────────────

/// Which of the three cockpit phases the user has selected to view.
/// Navigation is FREE — selecting only changes the view, never auto-advances.
#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub(in crate::cockpit) enum PhaseTab {
    #[default]
    Intake,
    Investigation,
    Development,
}

impl PhaseTab {
    pub(in crate::cockpit) fn label(self) -> &'static str {
        match self {
            Self::Intake => "Intake",
            Self::Investigation => "Investigation & Refinement",
            Self::Development => "Development",
        }
    }
}

/// Per-UoW metadata for the 3-phase cockpit shell.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct UowMeta {
    /// Informational UoW status (mirrors stage, informational only).
    #[serde(default)]
    pub status_label: String,
    /// Which phase the user last selected to view.
    #[serde(default)]
    pub viewed_phase: PhaseTab,
    /// Phase finish flags.
    #[serde(default)]
    pub intake_finished: bool,
    #[serde(default)]
    pub investigation_finished: bool,
    #[serde(default)]
    pub development_finished: bool,
    /// Done/archived flag (replaces SignedOff as a terminal state).
    #[serde(default)]
    pub done: bool,
}

/// Maps the old `UowStage` to the 3-phase `PhaseTab` for migration / initialisation.
///
/// - `Intake` → Intake
/// - `Investigating`, `DecisionsApproved` → Investigation
/// - `Development`, `AwaitingQa` → Development
/// - `SignedOff` → Development (+ caller should set `meta.done = true`)
pub(in crate::cockpit) fn stage_to_phase(stage: UowStage) -> PhaseTab {
    match stage {
        UowStage::Intake => PhaseTab::Intake,
        UowStage::Investigating | UowStage::DecisionsApproved => PhaseTab::Investigation,
        UowStage::Development | UowStage::AwaitingQa | UowStage::SignedOff => PhaseTab::Development,
    }
}

/// Returns a short, informational display label for the UoW's current lifecycle stage.
/// This is purely informational — it never drives control flow.
pub(in crate::cockpit) fn stage_to_status_label(stage: UowStage) -> &'static str {
    match stage {
        UowStage::Intake => "Intake",
        UowStage::Investigating => "Investigating",
        UowStage::DecisionsApproved => "Decisions Approved",
        UowStage::Development => "In Development",
        UowStage::AwaitingQa => "Awaiting QA",
        UowStage::SignedOff => "Signed Off",
    }
}

// ── End 3-phase cockpit types ─────────────────────────────────────────────────

/// A single entry in the AI development history — the canonical `camerata-api-types`
/// shape (Phase G cleanup; the `View` name is kept so call sites read unchanged).
pub(in crate::cockpit) use camerata_api_types::uow::HistoryEntry as HistoryEntryView;

/// The frozen gate provenance stamped onto a UoW after a governed run finishes.
/// Mirrors `camerata_api_types::uow::GateProvenance` (the `recorded` field is tolerated absent here).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct GateProvenanceView {
    pub run_id: String,
    pub mode: String,
    pub allow_count: usize,
    pub deny_count: usize,
    pub total_bounces: usize,
    #[serde(default)]
    pub rules_fired: Vec<String>,
    #[serde(default)]
    pub recorded: String,
}

/// An architect's sign-off on a story's governed run (issue #21) — the canonical
/// `camerata-api-types` shape (Phase G cleanup; the `View` name is kept for call sites).
pub(in crate::cockpit) use camerata_api_types::uow::SignOff as SignOffView;

/// One turn in a per-phase agent chat transcript (mirrors `camerata_api_types::uow::ChatTurn`, fields tolerated absent).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct ChatTurnView {
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub text: String,
}

/// One in-scope repo + its branch mode (mirrors `camerata_api_types::uow::RepoScope`). The
/// `branch` field is the tagged-enum `BranchMode` JSON, kept raw so the UI can read either
/// variant without a sum-type round-trip.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct RepoScopeView {
    #[serde(default)]
    pub repo: String,
    #[serde(default)]
    pub branch: serde_json::Value,
}

/// The persisted Intake state (mirrors `camerata_api_types::uow::IntakeState`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct IntakeStateView {
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub repos: Vec<RepoScopeView>,
}

/// The persisted Investigation state (mirrors `camerata_api_types::uow::InvestigationState`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct InvestigationStateView {
    #[serde(default)]
    pub chat: Vec<ChatTurnView>,
    #[serde(default)]
    pub contract: String,
    #[serde(default)]
    pub crosses_boundary: bool,
}

/// The persisted Development state (mirrors `camerata_api_types::uow::DevelopmentState`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Default)]
pub(in crate::cockpit) struct DevelopmentStateView {
    #[serde(default)]
    pub chat: Vec<ChatTurnView>,
}

/// The Unit of Work as returned by `GET /api/uow/:story_id`.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct UowView {
    pub story_id: String,
    /// The repository the unit works in (the server's own field for the unit, not parsed from
    /// the story id). `None` for a unit that names none yet.
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub dev_status: DevStatus,
    /// The governed-development lifecycle stage (Pillar 2).
    #[serde(default)]
    pub stage: UowStage,
    #[serde(default)]
    pub history: Vec<HistoryEntryView>,
    /// The frozen gate provenance from the most recent completed run, if any.
    #[serde(default)]
    pub gate_provenance: Option<GateProvenanceView>,
    #[serde(default)]
    pub sign_off: Option<SignOffView>,
    /// The Layer-3 reviewer findings recorded for this unit (gap 4). An open HIGH or MEDIUM one
    /// blocks sign-off until it is fixed or accepted with a reason.
    #[serde(default)]
    pub review_findings: Vec<super::review_findings::RecordedReviewFindingView>,
    /// Where the unit came from: the inspection findings it closes (roadmap 2c). `None` for every
    /// other unit.
    #[serde(default)]
    pub source: Option<super::remediation::UowSourceView>,
    /// What each delta retest said about those findings, oldest first.
    #[serde(default)]
    pub retests: Vec<super::remediation::RetestEvidenceView>,
    /// The project the unit belongs to (a rescan runs against it).
    #[serde(default)]
    pub project_id: Option<String>,
    /// The persisted Intake state (#105): free-text context + repo/branch scope (R6).
    #[serde(default)]
    pub intake: IntakeStateView,
    /// The persisted Investigation state (#105): refinement chat + prose contract (R3.g).
    #[serde(default)]
    pub investigation: InvestigationStateView,
    /// The persisted Development state (#105): dev-agent chat transcript.
    #[serde(default)]
    pub development: DevelopmentStateView,
    /// The 3-phase cockpit meta (#105): viewed phase, finished flags, done/archived.
    #[serde(default)]
    pub meta: UowMeta,
    #[serde(default)]
    pub updated: String,
}

/// Fetch the UoW for a single story (get-or-create semantics).
pub(in crate::cockpit) async fn fetch_uow(story_id: &str) -> Option<UowView> {
    reqwest::get(format!(
        "{}/api/uow/{}",
        crate::bff_base(),
        enc_seg(story_id)
    ))
    .await
    .ok()?
    .json::<UowView>()
    .await
    .ok()
}

/// The branch a development run works on for this unit, derived from its Intake Repos in
/// scope: the branch mode of the single in-scope repo or, with several, of the unit's own
/// repository (`unit_repo`, the `repo` the server reports for the unit: the repo a run works
/// in; the unit's id is never parsed for it). `None` when no such repo is in scope. Uses the shared [`camerata_api_types::uow::BranchMode::branch_for_story`], so the
/// branch matches the one the server derives for that repo's worktree.
pub(in crate::cockpit) fn run_branch_from_scope(
    story_id: &str,
    unit_repo: Option<&str>,
    repos: &[RepoScopeView],
) -> Option<String> {
    let entry = match repos {
        [only] => only,
        many => {
            let repo = unit_repo?;
            many.iter().find(|r| r.repo == repo)?
        }
    };
    // A malformed mode reads as the default (new branch from base), exactly as the server's
    // `#[serde(default)]` does.
    let mode: camerata_api_types::uow::BranchMode =
        serde_json::from_value(entry.branch.clone()).unwrap_or_default();
    Some(mode.branch_for_story(story_id))
}

/// `POST /api/uow/:story_id/branch` body `{ branch }`: record the unit's branch. `Err(message)`
/// when the server refuses (400 invalid branch name, 409 unit outside the active project: the
/// message is the server's reason) or cannot be reached.
pub(in crate::cockpit) async fn set_uow_branch(
    folder: &AppFolder,
    story_id: &str,
    branch: &str,
) -> Result<(), String> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/branch",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "branch": branch })),
    )
    .await
    .map_err(|_| "Could not reach the server to record the branch.".to_string())?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(rejection_message(resp, "The branch was not recorded").await)
    }
}

/// Before a development run starts: record the unit's branch from its Intake Repos in scope
/// when none is set yet, so the run works in the unit's real repository. Without a branch the
/// server has no repository to work in. An already-set branch is left alone here: the server
/// is the single owner of the branch, and a run re-derives it from the Intake scope and records
/// any change in the unit's history. When no repo is in scope nothing is recorded and the run
/// start goes ahead (the server refuses it with the reason). When the server REFUSES the
/// branch, `Err(message)` carries its reason so the console shows it instead of starting a run
/// that cannot work.
pub(in crate::cockpit) async fn ensure_run_branch(
    folder: &AppFolder,
    story_id: &str,
) -> Result<(), String> {
    let Some(uow) = fetch_uow(story_id).await else {
        return Ok(());
    };
    if uow.branch.as_deref().is_some_and(|b| !b.trim().is_empty()) {
        return Ok(());
    }
    match run_branch_from_scope(story_id, uow.repo.as_deref(), &uow.intake.repos) {
        Some(branch) => set_uow_branch(folder, story_id, &branch).await,
        None => Ok(()),
    }
}

/// POST a new dev-status for a story's UoW. Returns `Some(())` on a 2xx. The server
/// responds with the full `UnitOfWork` (not the UI's `UowView`), so we DO NOT try to
/// deserialize the body — the caller just bumps the refresh tick and re-fetches the UoW.
/// (Deserializing into `UowView` here was the bug behind a false "Could not update dev
/// status" toast even when the server succeeded.)
pub(in crate::cockpit) async fn post_uow_status(
    folder: &AppFolder,
    story_id: &str,
    status: DevStatus,
) -> Option<()> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/status",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "status": status.wire_str() })),
    )
    .await
    .ok()?;
    resp.status().is_success().then_some(())
}

/// The outcome of a lifecycle transition POST. `Ok` carries the updated UoW; `Blocked`
/// carries the server's human-readable reason (a 409); `Failed` is a transport error.
pub(in crate::cockpit) enum TransitionOutcome {
    /// The transition succeeded; the panel re-fetches the updated UoW via the refresh
    /// tick, so the updated body is not carried here.
    Ok,
    Blocked(String),
    Failed,
}

/// POST a lifecycle transition (`begin-investigation` / `approve-decisions`) and map the
/// response: 2xx → the updated UoW, 409 → the block reason, anything else → Failed.
pub(in crate::cockpit) async fn post_uow_transition(
    folder: &AppFolder,
    story_id: &str,
    action: &str,
) -> TransitionOutcome {
    let url = format!(
        "{}/api/uow/{}/{}",
        crate::bff_base(),
        enc_seg(story_id),
        action
    );
    let resp = match sent(folder, reqwest::Client::new().post(url)).await {
        Ok(r) => r,
        Err(_) => return TransitionOutcome::Failed,
    };
    if resp.status().is_success() {
        TransitionOutcome::Ok
    } else if resp.status().as_u16() == 409 {
        // The server returns { "reason": "<why>" } for a blocked transition.
        let reason = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v.get("reason").and_then(|r| r.as_str().map(String::from)))
            .unwrap_or_else(|| "Transition blocked.".to_string());
        TransitionOutcome::Blocked(reason)
    } else {
        TransitionOutcome::Failed
    }
}
