//! BFF HTTP helpers for projects: fetch, create, and the per-project setting writes.

use super::*;

/// GET a JSON resource from the BFF, retrying on a connection failure so a fetch that
/// races the embedded server's startup is not rendered as "empty". The desktop app boots
/// its server in-process; the first request(s) can land before it accepts connections,
/// which previously showed the projects list empty until a remount re-fetched. Retries for
/// ~2.5s, then gives up (returns None) so a genuinely-down server still fails. A successful
/// request whose body is empty / `null` is NOT retried — that is real data, not a race.
async fn bff_get_json<T: serde::de::DeserializeOwned>(path: &str) -> Option<T> {
    let url = format!("{}{}", crate::bff_base(), path);
    for attempt in 0..10u32 {
        match reqwest::get(url.as_str()).await {
            Ok(resp) => return resp.json::<T>().await.ok(),
            Err(_) if attempt < 9 => {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            Err(_) => return None,
        }
    }
    None
}

pub(super) async fn fetch_projects() -> Option<Vec<ProjectView>> {
    bff_get_json::<Vec<ProjectView>>("/api/projects").await
}

/// One model's slice of the cumulative usage breakdown.
#[derive(Clone, PartialEq, Default, serde::Deserialize)]
pub(super) struct ModelUsageView {
    #[serde(default)]
    pub(super) model: String,
    #[serde(default)]
    pub(super) tokens: u64,
    #[serde(default)]
    pub(super) cost: f64,
    #[serde(default)]
    pub(super) calls: u64,
}

/// The last rate-limit event the server observed.
#[derive(Clone, PartialEq, Default, serde::Deserialize)]
pub(super) struct RateLimitEventView {
    #[serde(default)]
    when_unix: u64,
    #[serde(default)]
    pub(super) detail: String,
}

/// The cumulative session-wide usage snapshot from `GET /api/usage`.
#[derive(Clone, PartialEq, Default, serde::Deserialize)]
pub(super) struct UsageView {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    cache_read: u64,
    #[serde(default)]
    cache_creation: u64,
    #[serde(default)]
    pub(super) total_cost_usd: f64,
    #[serde(default)]
    pub(super) calls: u64,
    #[serde(default)]
    pub(super) by_model: Vec<ModelUsageView>,
    #[serde(default)]
    pub(super) rate_limited: bool,
    #[serde(default)]
    pub(super) last_rate_limit: Option<RateLimitEventView>,
}

impl UsageView {
    /// Total tokens (input + output) for the compact headline figure.
    pub(super) fn total_tokens(&self) -> u64 {
        self.input_tokens + self.output_tokens
    }
}

pub(super) async fn fetch_usage() -> Option<UsageView> {
    bff_get_json::<UsageView>("/api/usage").await
}

/// Format a token count compactly: 12 / 3.4k / 1.2M.
pub(super) fn fmt_tokens(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub(super) async fn fetch_active_project() -> Option<ProjectView> {
    bff_get_json("/api/projects/active").await?
}

/// The id of the project that is open in `folder`, blank when none is and `None` when its server did
/// not say. What a screen starts, shows and saves belongs to this project, so only the server of the
/// window's own folder is asked.
pub(super) async fn open_project_id(folder: &AppFolder) -> Option<String> {
    let request = reqwest::Client::new().get(format!("{}/api/projects/active", crate::bff_base()));
    let resp = sent(folder, request).await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let open: Option<ProjectView> = resp.json().await.ok()?;
    Some(open.map(|p| p.id).unwrap_or_default())
}

pub(super) async fn create_project(
    folder: &AppFolder,
    name: &str,
    repos: Vec<String>,
) -> Option<ProjectView> {
    let request = reqwest::Client::new()
        .post(format!("{}/api/projects", crate::bff_base()))
        .json(&serde_json::json!({ "name": name, "repos": repos }));
    let v: serde_json::Value = sent(folder, request).await.ok()?.json().await.ok()?;
    serde_json::from_value(v.get("project")?.clone()).ok()
}

pub(super) async fn set_active_project(folder: &AppFolder, id: &str) -> bool {
    let request = reqwest::Client::new()
        .post(format!("{}/api/projects/active", crate::bff_base()))
        .json(&serde_json::json!({ "id": id }));
    let opened = sent(folder, request)
        .await
        .is_ok_and(|r| r.status().is_success());
    if opened {
        crate::readiness_gate::project_changed();
    }
    opened
}

/// Update the project's model-tier map (fast / balanced / strongest / vision model ids).
/// Uses the `POST /api/projects/:id/tier-map` endpoint added in #63. Patch semantics:
/// all bands are always sent so a single round-trip sets the whole map.
pub(super) async fn set_project_tier_map(folder: &AppFolder, id: &str, map: &TierMapView) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/tier-map",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({
                "fast":     map.fast,
                "balanced": map.balanced,
                "strongest": map.strongest,
                "vision":   map.vision,
            })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Toggle the Designer (vision) band for a project.
/// Uses `POST /api/projects/:id/vision-enabled {enabled: bool}`.
pub(crate) async fn set_project_vision_enabled(
    folder: &AppFolder,
    id: &str,
    enabled: bool,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/vision-enabled",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({ "enabled": enabled })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Set a project's AI backend (`docs/design/2026-09-22_per-project-backend.md`). This is the
/// source of truth for EVERY project-scoped model call: the scan, the alternative-recommendation
/// pass, the disagreement rescan, and the governed dev loop. `Cli` runs on the operator's Claude
/// Code subscription (no key needed, the zero-setup default); `Api` runs on the Anthropic API
/// and hard-blocks (never silently falls back to CLI) when no key is configured.
///
/// Uses `POST /api/projects/:id/backend { backend }`, mirroring `set_step_model`'s response
/// shape exactly: `{ "ok": true, "project": {...} }` on success, `{ "ok": false, "message":
/// "..." }` on failure — see `set_backend_handler` in `crates/server/src/lib.rs`. Unlike the
/// sibling mutators above (which only check the HTTP status), this one PARSES the response and
/// hands back the server's own echoed `backend`, not the value the caller asked for: this is a
/// compliance-relevant setting, so the UI must reflect what the server actually persisted, never
/// an optimistic guess that silently drifted from it. Returns `None` on any failure (network,
/// non-2xx, unparseable body, unknown project, or an explicit `ok: false`).
pub(crate) async fn set_project_backend(
    folder: &AppFolder,
    id: &str,
    backend: ProjectBackend,
) -> Option<ProjectBackend> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/projects/{}/backend", crate::bff_base(), id))
            .json(&serde_json::json!({ "backend": backend.as_wire() })),
    )
    .await
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    if body.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    serde_json::from_value(body.get("project")?.get("backend")?.clone()).ok()
}

/// Set whether a project is a client engagement and whether the operator opts in to running the
/// client's own tooling (`POST /api/projects/:id/client-engagement`, see
/// `set_client_engagement_handler`). Like [`set_project_backend`], this is compliance-relevant, so
/// it returns the server's ECHOED `(client_engagement, client_tooling_opt_in)`, never the values
/// asked for. `None` on any failure.
pub(crate) async fn set_project_client_engagement(
    folder: &AppFolder,
    id: &str,
    client_engagement: bool,
    client_tooling_opt_in: bool,
) -> Option<(bool, bool)> {
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/client-engagement",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({
                "client_engagement": client_engagement,
                "client_tooling_opt_in": client_tooling_opt_in,
            })),
    )
    .await
    .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let body: serde_json::Value = resp.json().await.ok()?;
    if body.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        return None;
    }
    let project = body.get("project")?;
    Some((
        project.get("client_engagement")?.as_bool()?,
        project.get("client_tooling_opt_in")?.as_bool()?,
    ))
}

/// Set the model for ONE non-fleet AI step on a project. Uses the
/// `POST /api/projects/:id/step-models` endpoint (patch semantics: one step per call). The
/// `id` is the SCOPED project id passed into the editor — never a global — so the mutation
/// targets exactly that project (per-project isolation is preserved end to end).
/// `pub(super)` so both `rules.rs` (Settings) and `scan.rs` (onboarding) can call the same
/// endpoint and keep Audit + Calibration bidirectionally synced.
pub(crate) async fn set_project_step_model(
    folder: &AppFolder,
    id: &str,
    step: &str,
    model: &str,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/step-models",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({ "step": step, "model": model })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Save the project's free-text product brief (#112).
pub(super) async fn set_product_brief(folder: &AppFolder, id: &str, brief: &str) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/product-brief",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({ "product_brief": brief })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Save the inspection setup's client name. `Err` carries the server's reason (too long, a line
/// break, an unknown project) or the transport error, for the caller to toast.
pub(super) async fn set_client_name(
    folder: &AppFolder,
    id: &str,
    client_name: &str,
) -> Result<(), String> {
    const NO_ANSWER: &str = "The server did not answer. Leave the field once more to try again.";
    const NOT_READ: &str =
        "The answer of the server could not be read, so it is not known whether the \
         name was saved. Leave the field once more to try again.";
    let resp = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/client-name",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({ "client_name": client_name })),
    )
    .await
    .map_err(|_| NO_ANSWER.to_string())?;
    let body: serde_json::Value = resp.json().await.map_err(|_| NOT_READ.to_string())?;
    if body.get("ok").and_then(serde_json::Value::as_bool) == Some(true) {
        Ok(())
    } else {
        Err(body
            .get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("The client name was not saved.")
            .to_string())
    }
}

/// Add a project-memory entry (#112, Layer 3) — human-added, persisted as Approved.
pub(super) async fn add_memory_entry(folder: &AppFolder, id: &str, kind: &str, text: &str) -> bool {
    let request = reqwest::Client::new()
        .post(format!("{}/api/projects/{}/memory", crate::bff_base(), id))
        .json(&serde_json::json!({ "kind": kind, "text": text }));
    sent(folder, request)
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Patch a memory entry's status (`"approved"` | `"archived"` | `"proposed"`).
pub(super) async fn patch_memory_status(
    folder: &AppFolder,
    id: &str,
    eid: &str,
    status: &str,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/memory/{}",
                crate::bff_base(),
                id,
                eid
            ))
            .json(&serde_json::json!({ "status": status })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Save an edit to a memory entry's text + kind (the view/edit modal).
pub(super) async fn save_memory_edit(
    folder: &AppFolder,
    id: &str,
    eid: &str,
    kind: &str,
    text: &str,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/memory/{}",
                crate::bff_base(),
                id,
                eid
            ))
            .json(&serde_json::json!({ "kind": kind, "text": text })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Delete a memory entry (discard a proposal, or prune).
pub(super) async fn delete_memory_entry(folder: &AppFolder, id: &str, eid: &str) -> bool {
    sent(
        folder,
        reqwest::Client::new().delete(format!(
            "{}/api/projects/{}/memory/{}",
            crate::bff_base(),
            id,
            eid
        )),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// One curation action on a memory entry (keeps the per-button onclicks tiny).
#[derive(Clone, Copy)]
pub(super) enum MemAction {
    Approve,
    Archive,
    Delete,
}

/// Run a memory curation action, then bump `refresh` so the settings view re-fetches.
pub(super) fn run_mem_action(
    folder: AppFolder,
    id: String,
    eid: String,
    action: MemAction,
    mut busy: Signal<bool>,
    mut refresh: Signal<u32>,
    toasts: Signal<Vec<crate::toast::Toast>>,
) {
    busy.set(true);
    spawn(async move {
        let ok = match action {
            MemAction::Approve => patch_memory_status(&folder, &id, &eid, "approved").await,
            MemAction::Archive => patch_memory_status(&folder, &id, &eid, "archived").await,
            MemAction::Delete => delete_memory_entry(&folder, &id, &eid).await,
        };
        busy.set(false);
        if ok {
            refresh += 1;
        } else {
            crate::toast::push_toast(
                toasts,
                crate::toast::ToastKind::Error,
                "That memory action failed.",
            );
        }
    });
}

/// Save the project's operating principles (#112) — the full toggled/edited list.
pub(super) async fn set_operating_principles(
    folder: &AppFolder,
    id: &str,
    principles: &[OperatingPrincipleView],
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/operating-principles",
                crate::bff_base(),
                id
            ))
            .json(&serde_json::json!({ "operating_principles": principles })),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Set the L3 agentic code-review gate configuration for a project.
/// Uses the `POST /api/projects/:id/l3-review` endpoint (R7). Posts the whole config:
/// `enabled`, `model` and the reviewer policy (`on_error`, `fix_rounds`, `tier`).
pub(super) async fn set_project_l3_review(
    folder: &AppFolder,
    id: &str,
    config: &L3ReviewView,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/l3-review",
                crate::bff_base(),
                id
            ))
            .json(config),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

/// Fetch the proposed model assignments for a profile WITHOUT applying them.
pub(crate) async fn preview_model_profile(
    project_id: &str,
    profile: &str,
) -> Option<serde_json::Value> {
    reqwest::get(format!(
        "{}/api/projects/{}/model-profile/preview?profile={}",
        crate::bff_base(),
        project_id,
        profile
    ))
    .await
    .ok()?
    .json::<serde_json::Value>()
    .await
    .ok()
}

/// Apply a profile to a project (set profile + cascade + auto-save).
pub(crate) async fn apply_model_profile(
    folder: &AppFolder,
    project_id: &str,
    profile: &str,
) -> Option<serde_json::Value> {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/model-profile",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "profile": profile })),
    )
    .await
    .ok()?
    .json::<serde_json::Value>()
    .await
    .ok()
}

/// Set the stall-detection thresholds for a project.
/// Uses the `POST /api/projects/:id/stall-thresholds` endpoint.
pub(super) async fn set_project_stall_thresholds(
    folder: &AppFolder,
    id: &str,
    watched_secs: u64,
    routine_secs: u64,
) -> bool {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/stall-thresholds",
                crate::bff_base(),
                id
            ))
            .json(
                &serde_json::json!({ "watched_secs": watched_secs, "routine_secs": routine_secs }),
            ),
    )
    .await
    .map(|r| r.status().is_success())
    .unwrap_or(false)
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct AppliedOptionView {
    pub(super) id: String,
    pub(super) label: String,
    #[serde(default)]
    pub(super) directive: String,
}

#[derive(Clone, PartialEq, serde::Deserialize, serde::Serialize)]
pub(super) struct AppliedRuleView {
    pub(super) id: String,
    pub(super) repo: String,
    pub(super) title: String,
    #[serde(default)]
    pub(super) summary: String,
    #[serde(default)]
    pub(super) chosen_option: Option<String>,
    #[serde(default)]
    chosen_label: Option<String>,
    #[serde(default)]
    pub(super) options: Vec<AppliedOptionView>,
    #[serde(default)]
    pub(super) is_custom: bool,
    #[serde(default)]
    pub(super) in_corpus: bool,
}

/// Reconcile the project's repos with the rule-bank: what's actually applied,
/// rehydrated with the full source rule (alternatives + context).
pub(super) async fn fetch_reconcile(
    folder: &AppFolder,
    project_id: &str,
) -> Option<Vec<AppliedRuleView>> {
    let v: serde_json::Value = sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/projects/{}/reconcile",
            crate::bff_base(),
            project_id
        )),
    )
    .await
    .ok()?
    .json()
    .await
    .ok()?;
    if !v.get("ok").and_then(|b| b.as_bool()).unwrap_or(false) {
        return None;
    }
    serde_json::from_value(v.get("applied").cloned()?).ok()
}

/// The active work-tracker connection as the BFF reports it (`GET /api/provider`).
#[derive(serde::Deserialize, Clone, PartialEq)]
pub(super) struct ProviderView {
    /// Human label, e.g. "native (in-process)" or "github (token; …)".
    pub(super) provider: String,
    /// True when a real external tracker (GitHub) is wired.
    pub(super) live: bool,
}

/// Fetch the active provider/connection from the BFF.
pub(super) async fn fetch_provider() -> Option<ProviderView> {
    reqwest::get(format!("{}/api/provider", crate::bff_base()))
        .await
        .ok()?
        .json::<ProviderView>()
        .await
        .ok()
}
