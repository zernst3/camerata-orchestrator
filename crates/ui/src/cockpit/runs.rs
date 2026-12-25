//! Run views and the calls that start a governed dev run or an investigation run.

use super::*;

/// A run as the BFF reports it (`GET /api/runs/:id`): status plus the REAL gate
/// verdicts produced so far.
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct RunView {
    #[serde(default)]
    pub(super) id: String,
    pub(super) story_id: String,
    pub(super) status: String,
    pub(super) events: Vec<RunGateEvent>,
    pub(super) done: bool,
    #[serde(default)]
    pub(super) mode: String,
    /// Milliseconds since last recorded run activity (0 when idle tracking unavailable).
    #[serde(default)]
    pub(super) idle_ms: u128,
    /// True when the run has been idle longer than `stall_threshold_ms`.
    #[serde(default)]
    pub(super) stalled: bool,
    /// The active stall threshold in milliseconds.
    #[serde(default)]
    pub(super) stall_threshold_ms: u128,
    /// Whether the run's policy on stall is to alert or auto-cancel.
    #[serde(default)]
    pub(super) stall_policy: String,
    /// Human-readable failure reason for a `failed` run (e.g. after auto-cancel on stall).
    #[serde(default)]
    pub(super) failure_reason: Option<String>,
}

/// One event in a run's development-activity stream. Reused for ALL observability
/// layers: the `layer` field ("layer-1" gate, "layer-2" check, "tier", "delegate",
/// "stage"/"fleet", "checks") plus `verdict` drive a distinct label + colour, so a live
/// dev run reads as a concise activity log. `layer` is `#[serde(default)]` so older /
/// scripted payloads that omit it deserialize unchanged (they fall back to the gate
/// layer).
#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct RunGateEvent {
    #[serde(default)]
    pub(super) layer: String,
    pub(super) verdict: String,
    pub(super) rule: Option<String>,
    pub(super) detail: String,
}

/// The outcome of attempting to start a governed run. The no-code-first gate (Pillar 2)
/// can BLOCK the start with a precise reason (server 409), which the cockpit surfaces as
/// a toast instead of silently doing nothing.
pub(super) enum StartRunOutcome {
    /// The run started; carries its id for polling.
    Started(String),
    /// The development gate blocked the start; carries the server's reason.
    Blocked(String),
    /// A client engagement refused the run (#913); carries the server's sentence, shown under
    /// the control that was clicked (`run_hold_notice::RunHoldNotice`).
    Refused(String),
    /// Transport / decode failure.
    Failed,
}

/// Start a governed DEVELOPMENT run for a story (the build phase, run from the
/// `DecisionsApproved` step).
///
/// Sends the per-UoW tier map so the fleet's orchestrator (the strongest tier)
/// leads and delegates simpler work to the balanced / fast tiers:
/// `POST /api/stories/:id/run` with body
/// `{ "tier_map": { "strongest": "<id>", "balanced": "<id>", "fast": "<id>" } }`.
///
/// Returns [`StartRunOutcome::Started`] with the run id on success, or
/// [`StartRunOutcome::Blocked`] (with the server's reason) when the no-code-first gate
/// refuses the start because the story's decisions are not all approved, or the unit has
/// no repository to work in (no Intake repo selected, no local clone). A transport
/// or decode failure maps to [`StartRunOutcome::Failed`].
/// Build the request body for a development run:
/// `{ "tier_map": { "strongest": "<id>", "balanced": "<id>", "fast": "<id>" } }`,
/// plus `"skip_layer2": true` ONLY when the one-time bootstrap toggle is on (omitted
/// otherwise, so the default-off behaviour is exactly today's). `skip_layer2` is the
/// bootstrap escape hatch: it skips ONLY the post-task layer-2 lint/test bounce so a
/// brownfield repo can install the tooling layer-2 needs. Layer 1 (the security gate)
/// and the no-code-first decisions gate still apply. Extracted as a pure fn so the wire
/// shape is unit-testable.
pub(super) fn dev_run_body(tier_map: &TierMapView, skip_layer2: bool) -> serde_json::Value {
    let mut body = serde_json::json!({
        "tier_map": {
            "strongest": tier_map.strongest,
            "balanced": tier_map.balanced,
            "fast": tier_map.fast,
        }
    });
    // Only include the flag when set, so a normal run's body is byte-for-byte today's.
    if skip_layer2 {
        body["skip_layer2"] = serde_json::Value::Bool(true);
    }
    body
}

/// Percent-encode a value for use as a single URL PATH SEGMENT.
///
/// UoW / story ids are `owner/repo#num`. Used raw in a path, the `/` breaks
/// single-segment routing and the `#` is even dropped by the client as a URL
/// fragment (so the server never sees it). Encode everything outside the RFC 3986
/// unreserved set; axum's `Path` extractor percent-decodes it back on the server.
pub(super) fn enc_seg(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(super) async fn start_dev_run(
    folder: &AppFolder,
    story_id: &str,
    tier_map: &TierMapView,
    skip_layer2: bool,
) -> StartRunOutcome {
    // The architect starting development confirms the unit's Intake repo: record its branch
    // so the run works in that repository (the server refuses a unit with none, with why).
    if let Err(message) = uow::ensure_run_branch(folder, story_id).await {
        return StartRunOutcome::Blocked(message);
    }
    let body = dev_run_body(tier_map, skip_layer2);
    let resp = match crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/stories/{}/run",
                crate::bff_base(),
                enc_seg(story_id)
            ))
            .json(&body),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => return StartRunOutcome::Failed,
    };
    if resp.status().as_u16() == 409 {
        let reason = resp
            .json::<serde_json::Value>()
            .await
            .ok()
            .and_then(|v| crate::server_line::refusal(&v).map(String::from))
            .unwrap_or_else(|| "The development gate blocked this run.".to_string());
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

/// The outcome of starting an INVESTIGATION run. Distinguishes the three cases the
/// caller must react to differently:
/// - `Started(run_id)` — the stage moved Intake → Investigating and a run was created;
///   the caller drives the live agent activity on it.
/// - `Blocked(reason)` — the server 409'd (the UoW was NOT at Intake, e.g. a prior
///   begin already advanced it). The caller surfaces the precise reason AND refreshes
///   the UoW so the now-stale "Begin investigation" button is replaced by the control
///   for the real stage. This is the fix for the "Could not begin the investigation
///   run" toast that appeared when the displayed button was stale (the stage signal had
///   defaulted to Intake while the fetch was still loading / had failed).
/// - `Failed` — a transport / decode error (no run created, no reason available).
pub(crate) enum BeginInvestigationOutcome {
    Started(String),
    Blocked(String),
    /// A client engagement refused the investigation (#913); carries the server's sentence.
    Refused(String),
    Failed,
}

/// Start an INVESTIGATION run for a story (the intake → investigating transition,
/// run from the `Intake` step).
///
/// `POST /api/uow/:story_id/begin-investigation` with body `{ "model": "<id>" }`.
/// On 2xx the server returns `{ "run_id", "story_id" }`; on a blocked transition it
/// 409s with `{ "reason": "<why>" }`. Maps the response into a
/// [`BeginInvestigationOutcome`] so the caller can react precisely (start / surface the
/// block reason + refresh / report a transport failure) instead of collapsing every
/// non-success into a single generic toast.
/// Shared response mapping for the begin/re-run investigation POSTs — both endpoints
/// return the identical shape (2xx `{run_id, story_id}`; 409 `{reason}`; anything else is a
/// transport/decode failure), so [`begin_investigation_run`] and (BUG B)
/// [`rerun_investigation_run`] both funnel through this.
async fn post_investigation_run(
    folder: &AppFolder,
    url: String,
    model: &str,
) -> BeginInvestigationOutcome {
    let resp = match crate::server_line::sent(
        folder,
        reqwest::Client::new()
            .post(url)
            .json(&serde_json::json!({ "model": model })),
    )
    .await
    {
        Ok(r) => r,
        Err(_) => return BeginInvestigationOutcome::Failed,
    };
    if resp.status().as_u16() == 409 {
        let body = resp.json::<serde_json::Value>().await.unwrap_or_default();
        // #913: a client engagement refuses the run; its sentence goes under the control.
        if let Some(notice) = crate::run_hold_notice::refusal_notice(&body) {
            return BeginInvestigationOutcome::Refused(notice);
        }
        // The server returns { "reason": "<why>" } for a blocked transition.
        let reason = crate::server_line::refusal(&body)
            .map(String::from)
            .unwrap_or_else(|| {
                "The investigation could not begin from the current stage.".to_string()
            });
        return BeginInvestigationOutcome::Blocked(reason);
    }
    if !resp.status().is_success() {
        return BeginInvestigationOutcome::Failed;
    }
    match resp
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| v.get("run_id").and_then(|r| r.as_str().map(String::from)))
    {
        Some(run_id) => BeginInvestigationOutcome::Started(run_id),
        None => BeginInvestigationOutcome::Failed,
    }
}

pub(super) async fn begin_investigation_run(
    folder: &AppFolder,
    story_id: &str,
    model: &str,
) -> BeginInvestigationOutcome {
    post_investigation_run(
        folder,
        format!(
            "{}/api/uow/{}/begin-investigation",
            crate::bff_base(),
            enc_seg(story_id)
        ),
        model,
    )
    .await
}

/// BUG B: re-run investigation for a story ALREADY past Intake — `POST
/// /api/uow/:story_id/rerun-investigation`. Same outcome mapping as
/// [`begin_investigation_run`]; the server endpoint differs only in that it does NOT
/// repeat the Intake → Investigating transition (see `uow_rerun_investigation` server-side),
/// so this is safe to call any time the UoW is in the Investigation & Refinement phase —
/// including right after a run that produced no output, or one that failed.
pub(crate) async fn rerun_investigation_run(
    folder: &AppFolder,
    story_id: &str,
    model: &str,
) -> BeginInvestigationOutcome {
    post_investigation_run(
        folder,
        format!(
            "{}/api/uow/{}/rerun-investigation",
            crate::bff_base(),
            enc_seg(story_id)
        ),
        model,
    )
    .await
}
