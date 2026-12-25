//! Cockpit state persistence: intake context and repos, phase chat appends, the contract, meta, and
//! PR comments.

use super::*;

// ── 3-phase cockpit state persistence (#105) ──────────────────────────────────

/// Persist the Intake free-text context for the investigation agent (3-phase doc §3).
/// Fire-and-forget: returns `true` on a 2xx, `false` on any failure (the UI keeps the
/// local value either way).
pub(in crate::cockpit) async fn save_intake_context(
    folder: &AppFolder,
    story_id: &str,
    context: &str,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/intake/context",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "context": context })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// The message a server refusal carries: its `reason` (else its `error`), or `fallback` plus the
/// HTTP status when the body has neither. What the console shows when a save is refused (400
/// invalid branch name, 409 repository outside the active project) instead of failing silently.
pub(in crate::cockpit) async fn rejection_message(
    resp: reqwest::Response,
    fallback: &str,
) -> String {
    let status = resp.status();
    let body = resp.json::<serde_json::Value>().await.ok();
    body.as_ref()
        .and_then(|v| v.get("reason").or_else(|| v.get("error")))
        .and_then(|m| m.as_str())
        .filter(|m| !m.trim().is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{fallback} (HTTP {status})."))
}

/// Persist the per-story repo/branch scope (R6). `repos` is the full in-scope set; each
/// entry is `{ repo, branch }` where `branch` is the tagged `BranchMode` JSON
/// (`{"mode":"existing","branch_name":…}` or `{"mode":"new_from_base","base":…,"new_name":…}`).
/// `Err(message)` when the server refuses (the message is the server's reason, for a toast) or
/// cannot be reached.
pub(in crate::cockpit) async fn save_intake_repos(
    folder: &AppFolder,
    story_id: &str,
    repos: serde_json::Value,
) -> Result<(), String> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/intake/repos",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "repos": repos })),
    )
    .await
    .map_err(|_| "Could not reach the server to save the repo scope.".to_string())?;
    if resp.status().is_success() {
        Ok(())
    } else {
        Err(rejection_message(resp, "The repo scope was not saved").await)
    }
}

/// Append one turn (`role` = `"user"` | `"agent"`) to the investigation/refinement agent
/// chat transcript (3-phase doc §4). Returns `true` on a 2xx.
pub(in crate::cockpit) async fn append_investigation_chat(
    story_id: &str,
    role: &str,
    text: &str,
) -> bool {
    reqwest::Client::new()
        .post(format!(
            "{}/api/uow/{}/investigation/chat",
            crate::bff_base(),
            enc_seg(story_id)
        ))
        .json(&serde_json::json!({ "role": role, "text": text }))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Append one turn (`role` = `"user"` | `"agent"`) to the development agent chat
/// transcript (3-phase doc §5). Returns `true` on a 2xx.
pub(in crate::cockpit) async fn append_development_chat(
    story_id: &str,
    role: &str,
    text: &str,
) -> bool {
    reqwest::Client::new()
        .post(format!(
            "{}/api/uow/{}/development/chat",
            crate::bff_base(),
            enc_seg(story_id)
        ))
        .json(&serde_json::json!({ "role": role, "text": text }))
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Extract the approved-decision one-liners from an investigation review, for grounding the
/// phase-chat system prompts. Each is rendered `label: rationale` (rationale omitted when
/// blank). Only `Approved` decisions are included (the run is bound to those).
pub(in crate::cockpit) fn approved_decision_lines(review: &InvestigationReviewView) -> Vec<String> {
    review
        .decisions
        .iter()
        .filter(|d| d.outcome.is_approved())
        .map(|d| {
            let label = if d.label.trim().is_empty() {
                d.question.trim()
            } else {
                d.label.trim()
            };
            if d.rationale.trim().is_empty() {
                label.to_string()
            } else {
                format!("{label}: {}", d.rationale.trim())
            }
        })
        .filter(|s| !s.trim().is_empty())
        .collect()
}

/// Persist the prose interface contract + the boundary flag (R3.g / §4.6). Returns `true`
/// on a 2xx.
pub(in crate::cockpit) async fn save_contract(
    folder: &AppFolder,
    story_id: &str,
    contract: &str,
    crosses_boundary: bool,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/contract",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(
                &serde_json::json!({ "contract": contract, "crosses_boundary": crosses_boundary }),
            ),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Patch the 3-phase cockpit meta (any subset of viewed phase + finished flags +
/// done/archived). `body` is the JSON object with only the fields to change. Returns
/// `true` on a 2xx.
pub(in crate::cockpit) async fn save_meta(
    folder: &AppFolder,
    story_id: &str,
    body: serde_json::Value,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/meta",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&body),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Post a comment on the UoW's PR. Returns the created comment url on success.
pub(in crate::cockpit) async fn comment_on_uow_pr(
    folder: &AppFolder,
    story_id: &str,
    body: &str,
) -> crate::delivery_notice::Delivery<String> {
    use crate::delivery_notice::Delivery;
    let Some(resp) = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/pr/comment",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "body": body })),
    )
    .await
    .ok() else {
        return Delivery::Failed;
    };
    let success = resp.status().is_success();
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return Delivery::Failed;
    };
    Delivery::from_answer(&v, |v| {
        if !success {
            return None;
        }
        v.get("url").and_then(|u| u.as_str()).map(String::from)
    })
}
