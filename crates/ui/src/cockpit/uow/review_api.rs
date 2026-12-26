//! The decisions-review view types and the investigation review, decisions, and reviewed calls.

use super::*;

// ── Decisions-review surface (Investigating stage) ───────────────────────────────

/// The provenance of an investigation artifact / decision revision (who + when).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct RevisionProvenanceView {
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub at: String,
}

/// A story's investigation note as the BFF serializes it
/// (`camerata_worktracker::investigation::InvestigationArtifact`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct InvestigationNoteView {
    #[serde(default)]
    pub story_id: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub reviewed: bool,
    #[serde(default)]
    pub provenance: RevisionProvenanceView,
}

/// A decision record's approval outcome. The wire form is an internally-tagged enum
/// (`{ "state": "pending" | "approved" | "rejected", "reason"? }`).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(in crate::cockpit) enum DecisionOutcomeView {
    #[default]
    Pending,
    Approved,
    Rejected {
        #[serde(default)]
        reason: String,
    },
}

impl DecisionOutcomeView {
    pub(in crate::cockpit) fn label(&self) -> &'static str {
        match self {
            DecisionOutcomeView::Pending => "Pending",
            DecisionOutcomeView::Approved => "Approved",
            DecisionOutcomeView::Rejected { .. } => "Rejected",
        }
    }
    pub(in crate::cockpit) fn css(&self) -> &'static str {
        match self {
            DecisionOutcomeView::Pending => "neutral",
            DecisionOutcomeView::Approved => "done",
            DecisionOutcomeView::Rejected { .. } => "error",
        }
    }
    pub(in crate::cockpit) fn is_approved(&self) -> bool {
        matches!(self, DecisionOutcomeView::Approved)
    }
}

/// One decision record (mirrors `camerata_worktracker::investigation::DecisionRecord`).
/// Round-trips through serde so the UI can POST the full set back to `/decisions`.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug)]
pub(in crate::cockpit) struct DecisionRecordView {
    pub artifact_id: String,
    pub story_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub rationale: String,
    #[serde(default)]
    pub alternatives_considered: Vec<String>,
    pub outcome: DecisionOutcomeView,
    #[serde(default)]
    pub provenance: RevisionProvenanceView,
    /// One-line option descriptions (recommended or chosen first, then the alternatives).
    /// Carried so posting the whole list back does not erase them.
    #[serde(default)]
    pub option_descriptions: Vec<String>,
}

/// The `GET /api/uow/:id/investigation` envelope.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize, Debug, Default)]
pub(in crate::cockpit) struct InvestigationReviewView {
    #[serde(default)]
    pub story_id: String,
    #[serde(default)]
    pub note_present: bool,
    #[serde(default)]
    pub note: Option<InvestigationNoteView>,
    #[serde(default)]
    pub decisions: Vec<DecisionRecordView>,
    /// BUG B: set when the MOST RECENT investigation run ended `Failed` — the reason, so
    /// the empty-state UI can show "Investigation failed: {reason}" instead of a generic
    /// "no note recorded" message that hides a real error.
    #[serde(default)]
    pub last_run_failed_reason: Option<String>,
    /// BUG B: whether live mode is currently enabled, so the empty state can say precisely
    /// why there's no real note yet (defaults `false` so an old/stale server response reads
    /// as "off" rather than silently implying live mode is on).
    #[serde(default)]
    pub live_mode_enabled: bool,
}

/// Fetch the investigation note + decisions for the decisions-review surface.
pub(in crate::cockpit) async fn fetch_investigation_review(
    story_id: &str,
) -> Option<InvestigationReviewView> {
    reqwest::get(format!(
        "{}/api/uow/{}/investigation",
        crate::bff_base(),
        enc_seg(story_id)
    ))
    .await
    .ok()?
    .json::<InvestigationReviewView>()
    .await
    .ok()
}

/// Replace the full decision-record set for a story (`POST /api/uow/:id/decisions`). The
/// server stores them as the source of truth the development gate reads. Returns `true`
/// on a 2xx.
pub(in crate::cockpit) async fn post_decisions(
    folder: &AppFolder,
    story_id: &str,
    decisions: &[DecisionRecordView],
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/decisions",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(decisions),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Mark the story's investigation note reviewed (`POST /api/uow/:id/investigation/review`).
/// Returns `true` when the server reports `ok` (a new reviewed revision was written).
pub(in crate::cockpit) async fn mark_investigation_reviewed(
    folder: &AppFolder,
    story_id: &str,
) -> bool {
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/uow/{}/investigation/review",
            crate::bff_base(),
            enc_seg(story_id)
        )),
    )
    .await
    {
        Ok(r) => r.json().await.unwrap_or(serde_json::json!({})),
        Err(_) => return false,
    };
    v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false)
}
