//! Merge-source branches, the update-branch run start, PR info and opening a PR for a UoW.

use super::*;

/// The branches a UoW can merge FROM (`POST /api/uow/:story_id/branches`), split by
/// where they live. Populates the "Update branch" picker.
#[derive(Clone, Default, PartialEq, serde::Deserialize)]
pub(in crate::cockpit) struct MergeSourceBranchesView {
    #[serde(default)]
    pub local: Vec<String>,
    #[serde(default)]
    pub origin: Vec<String>,
}

/// Fetch the mergeable branches for a UoW. Empty lists on any failure / no clone.
pub(in crate::cockpit) async fn fetch_uow_branches(story_id: &str) -> MergeSourceBranchesView {
    let resp = reqwest::Client::new()
        .post(format!(
            "{}/api/uow/{}/branches",
            crate::bff_base(),
            enc_seg(story_id)
        ))
        .send()
        .await;
    match resp {
        Ok(r) => r
            .json::<MergeSourceBranchesView>()
            .await
            .unwrap_or_default(),
        Err(_) => MergeSourceBranchesView::default(),
    }
}

/// Start an AI-assisted update-branch run for a UoW: merge `source_branch` (from
/// `source` = "local"/"origin") INTO the UoW's branch. Returns the run id to poll, or
/// a `Blocked` reason (server 4xx, e.g. no branch yet) surfaced as a toast.
pub(in crate::cockpit) async fn start_update_branch_run(
    folder: &AppFolder,
    story_id: &str,
    source_branch: &str,
    source: &str,
    model: &str,
) -> StartRunOutcome {
    let resp = match crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/update-branch",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({
                "source_branch": source_branch,
                "source": source,
                "model": model,
            })),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => return StartRunOutcome::Failed,
    };
    if resp.status().as_u16() == 409 {
        // #913: a client engagement refuses the run; its sentence goes under the control.
        let body = resp.json::<serde_json::Value>().await.unwrap_or_default();
        return match crate::run_hold_notice::refusal_notice(&body) {
            Some(notice) => StartRunOutcome::Refused(notice),
            None => match crate::server_line::refusal(&body) {
                Some(why) => StartRunOutcome::Blocked(why.to_string()),
                None => StartRunOutcome::Failed,
            },
        };
    }
    if resp.status().as_u16() == 400 {
        let reason = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v.get("error").and_then(|r| r.as_str().map(String::from)))
            .unwrap_or_else(|| "The update-branch request was rejected.".to_string());
        return StartRunOutcome::Blocked(reason);
    }
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return StartRunOutcome::Failed;
    };
    match v.get("run_id").and_then(|r| r.as_str()) {
        Some(id) => StartRunOutcome::Started(id.to_string()),
        None => StartRunOutcome::Failed,
    }
}

/// A pull request's state as the BFF returns it (`GET /api/uow/:id/pr` → `pr`).
#[derive(Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct PrInfoView {
    #[serde(default)]
    pub number: u64,
    #[serde(default)]
    pub state: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub head_branch: String,
    #[serde(default)]
    pub base_branch: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub mergeable: Option<bool>,
}

/// One PR comment (issue or review), normalized.
#[derive(Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct PrCommentView {
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub review: bool,
}

/// A PR head commit's CI summary.
#[derive(Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct PrChecksView {
    #[serde(default)]
    pub passed: usize,
    #[serde(default)]
    pub failed: usize,
    #[serde(default)]
    pub pending: usize,
    #[serde(default)]
    pub failing: Vec<String>,
}

/// The full `GET /api/uow/:id/pr` payload (graceful: `ok=false` + `pr=null` when no PR).
#[derive(Clone, Default, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct PrInfoResult {
    #[serde(default)]
    pub ok: bool,
    #[serde(default)]
    pub pr: Option<PrInfoView>,
    #[serde(default)]
    pub comments: Vec<PrCommentView>,
    #[serde(default)]
    pub checks: Option<PrChecksView>,
    #[serde(default)]
    pub message: String,
}

/// Pull the PR info for a UoW (state + comments + checks). Always returns a value: the
/// server degrades to `ok=false` rather than erroring, so a network failure maps to the
/// same "no PR" empty payload.
pub(in crate::cockpit) async fn fetch_uow_pr(story_id: &str) -> PrInfoResult {
    let resp = reqwest::get(format!(
        "{}/api/uow/{}/pr",
        crate::bff_base(),
        enc_seg(story_id)
    ))
    .await;
    match resp {
        Ok(r) => r.json::<PrInfoResult>().await.unwrap_or_default(),
        Err(_) => PrInfoResult::default(),
    }
}

/// The outcome of opening a PR: the stored number + url, or a reason to toast.
pub(in crate::cockpit) enum OpenPrOutcome {
    Opened(u64, String),
    Blocked(String),
    /// A client engagement: nothing was sent, and this is the notice to show under the control
    /// (#785).
    Refused(String),
    Failed,
}

/// Push the UoW branch + open a PR into `base_branch` (empty → server default branch).
pub(in crate::cockpit) async fn open_uow_pr(
    folder: &AppFolder,
    story_id: &str,
    base_branch: &str,
) -> OpenPrOutcome {
    let resp = match sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/pr/open",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "base_branch": base_branch })),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => return OpenPrOutcome::Failed,
    };
    if resp.status().as_u16() == 409 {
        // A delivery refusal (#785) carries the notice; any other 409 is a plain failure.
        let body = resp.json::<serde_json::Value>().await.unwrap_or_default();
        return match crate::delivery_notice::refusal_notice(&body) {
            Some(notice) => OpenPrOutcome::Refused(notice),
            None => OpenPrOutcome::Failed,
        };
    }
    if resp.status().as_u16() == 400 {
        let reason = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v.get("error").and_then(|r| r.as_str().map(String::from)))
            .unwrap_or_else(|| "The open-PR request was rejected.".to_string());
        return OpenPrOutcome::Blocked(reason);
    }
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return OpenPrOutcome::Failed;
    };
    match v.get("pr_number").and_then(|n| n.as_u64()) {
        Some(n) => OpenPrOutcome::Opened(
            n,
            v.get("pr_url")
                .and_then(|u| u.as_str())
                .unwrap_or_default()
                .to_string(),
        ),
        None => OpenPrOutcome::Failed,
    }
}
