//! Runs: the PR-resolve run start, run fetch, provenance, governance events, cancel, sign-off, and
//! `DevStatus`.

use super::*;

/// Start the gated "resolve PR feedback" run for a UoW. Mirrors `start_update_branch_run`.
pub(in crate::cockpit) async fn start_pr_resolve_run(
    folder: &AppFolder,
    story_id: &str,
    model: &str,
) -> StartRunOutcome {
    let resp = match crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/uow/{}/pr/resolve",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&serde_json::json!({ "model": model })),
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
            .unwrap_or_else(|| "The resolve request was rejected.".to_string());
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

/// Fetch the current state of a run.
pub(in crate::cockpit) async fn fetch_run(run_id: &str) -> Option<RunView> {
    reqwest::get(format!("{}/api/runs/{}", crate::bff_base(), run_id))
        .await
        .ok()?
        .json::<RunView>()
        .await
        .ok()
}

/// A run's provenance summary as the BFF reports it (`GET /api/runs/:id/provenance`):
/// the rules in force, the gate deny/allow tallies, and total bounces (issue #21).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct RunProvenanceView {
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub story_id: String,
    #[serde(default)]
    pub mode: String,
    #[serde(default)]
    pub rules_in_force: Vec<String>,
    #[serde(default)]
    pub deny_count: usize,
    #[serde(default)]
    pub allow_count: usize,
    #[serde(default)]
    pub total_bounces: usize,
    #[serde(default)]
    pub rules_fired: Vec<String>,
}

/// Fetch the provenance summary for a run.
pub(in crate::cockpit) async fn fetch_provenance(run_id: &str) -> Option<RunProvenanceView> {
    reqwest::get(format!(
        "{}/api/runs/{}/provenance",
        crate::bff_base(),
        run_id
    ))
    .await
    .ok()?
    .json::<RunProvenanceView>()
    .await
    .ok()
}

/// One entry in the governance-event audit trail (Phase H3, `GET /api/runs/:id/events`)
/// — a faithful client-side mirror of the server's `camerata_persistence::GovernanceEvent`
/// wire shape. All fields default-tolerant, matching the read-only `RunProvenanceView`
/// idiom above.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(in crate::cockpit) struct GovernanceEventView {
    #[serde(default)]
    pub ts: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub severity: String,
    #[serde(default)]
    pub rule_id: Option<String>,
    #[serde(default)]
    pub reason: Option<String>,
}

/// Fetch the governance-event audit trail for a run (Phase H3). Empty (never an error)
/// when the request fails or no governance log is open server-side — the panel simply
/// renders nothing rather than surfacing a fetch error for what is a read-only diagnostic
/// view.
pub(in crate::cockpit) async fn fetch_governance_events(run_id: &str) -> Vec<GovernanceEventView> {
    let resp = match reqwest::get(format!("{}/api/runs/{}/events", crate::bff_base(), run_id)).await
    {
        Ok(r) => r,
        Err(_) => return Vec::new(),
    };
    resp.json::<Vec<GovernanceEventView>>()
        .await
        .unwrap_or_default()
}

/// Send a stop/cancel request for ANY active run (investigation / dev / update-branch /
/// resolve). Fire-and-forget: 204 = success; any other status or a network error is
/// treated as benign (the run may already be done). The server aborts the driving task,
/// reaping any live agent subprocess, and marks the run `cancelled` (a terminal state the
/// poller ends on).
pub(in crate::cockpit) async fn cancel_run(run_id: &str) -> bool {
    reqwest::Client::new()
        .post(format!("{}/api/runs/{}/cancel", crate::bff_base(), run_id))
        .send()
        .await
        .map(|r| r.status() == reqwest::StatusCode::NO_CONTENT)
        .unwrap_or(false)
}

/// Send a cancel request for an audit job. Fire-and-forget; 204 = success.
pub(in crate::cockpit) async fn cancel_audit_job(job_id: &str) -> bool {
    reqwest::Client::new()
        .post(format!(
            "{}/api/onboard/audit/job/{}/cancel",
            crate::bff_base(),
            job_id
        ))
        .send()
        .await
        .map(|r| r.status() == reqwest::StatusCode::NO_CONTENT)
        .unwrap_or(false)
}

/// The outcome of a sign-off attempt. `Blocked` carries the server's reason for a
/// Critical-finding 409 (issue #53) so the UI can prompt the architect to waive with a
/// justification instead of collapsing it into a dead-end "Could not sign off" toast.
pub(in crate::cockpit) enum SignOffOutcome {
    // dead_code (the payload): the caller refreshes via `uow_refresh` instead of reading the
    // returned UoW, but parsing it is what distinguishes a real 2xx from a garbage body
    // (-> `Failed`), and tests assert on it.
    #[allow(dead_code)]
    Ok(Box<UowView>),
    /// A Critical scoped-scan finding blocks sign-off until a non-empty `waive_reason`
    /// is supplied. Carries the server's human-readable reason.
    Blocked(String),
    Failed,
}

/// Sign off a run (issue #21). The architect's explicit gate after reviewing the
/// provenance; persists on the story's UoW. `waive_reason`, when `Some` and non-empty,
/// waives a Critical scoped-scan finding (issue #53) that would otherwise 409.
///
/// Maps the response: 2xx → the updated UoW; 409 → `Blocked(reason)` (the architect must
/// supply a waive reason); anything else → `Failed`.
pub(in crate::cockpit) async fn sign_off_run(
    run_id: &str,
    by: &str,
    note: Option<&str>,
    waive_reason: Option<&str>,
) -> SignOffOutcome {
    let resp = match reqwest::Client::new()
        .post(format!(
            "{}/api/runs/{}/sign-off",
            crate::bff_base(),
            run_id
        ))
        .json(&serde_json::json!({ "by": by, "note": note, "waive_reason": waive_reason }))
        .send()
        .await
    {
        Ok(r) => r,
        Err(_) => return SignOffOutcome::Failed,
    };
    if resp.status().as_u16() == 409 {
        let reason = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| v.get("reason").and_then(|r| r.as_str().map(String::from)))
            .unwrap_or_else(|| {
                "Sign-off is blocked by a Critical security finding. Supply a waiver reason."
                    .to_string()
            });
        return SignOffOutcome::Blocked(reason);
    }
    if !resp.status().is_success() {
        return SignOffOutcome::Failed;
    }
    match resp.json::<UowView>().await.ok() {
        Some(uow) => SignOffOutcome::Ok(Box::new(uow)),
        None => SignOffOutcome::Failed,
    }
}

/// Map a run status string to a label + badge CSS modifier.
pub(in crate::cockpit) fn run_status_badge(status: &str) -> (&'static str, &'static str) {
    match status {
        "planned" => ("PLANNED", "neutral"),
        "executing" => ("EXECUTING", "active"),
        "gating" => ("GATING", "active"),
        // Phase 3b: the gated agent raised a clarifying question; the run is parked
        // waiting on a human answer (it resumes when answered).
        "awaiting_clarification" => ("WAITING ON YOU", "warn"),
        // The run PAUSED on a human-review escalation (e.g. test-tamper); it resumes when the
        // review is resolved (Approve/Amend) or stops (Reject).
        "awaiting_review" => ("NEEDS YOUR REVIEW", "warn"),
        "awaiting_qa" => ("AWAITING QA", "warn"),
        "failed" => ("FAILED", "error"),
        "cancelled" => ("CANCELLED", "neutral"),
        _ => ("RUNNING", "active"),
    }
}

/// The dev status of a Unit of Work. Shown alongside the story's tracker status.
/// New = gray, In progress = accent, Done = green.
#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize, Default, Debug)]
#[serde(rename_all = "snake_case")]
pub(in crate::cockpit) enum DevStatus {
    #[default]
    New,
    InProgress,
    Done,
}

impl DevStatus {
    pub(in crate::cockpit) fn label(self) -> &'static str {
        match self {
            Self::New => "New",
            Self::InProgress => "In progress",
            Self::Done => "Done",
        }
    }

    /// Wire string for `POST /api/uow/:id/status`.
    pub(in crate::cockpit) fn wire_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::InProgress => "in_progress",
            Self::Done => "done",
        }
    }
}
