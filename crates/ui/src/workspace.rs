//! The Workspace surface: the local-checkout control panel.
//!
//! This is where the "run it locally before you push" loop is operated. The architect
//! picks a visible workspace folder once; the active project's repos clone under it at
//! `<workspace>/<owner>/<repo>`. From here you clone/update the repos, see each working
//! copy's branch + dirty state, start a working branch, and ship (push + open a PR).
//!
//! Issue #37 adds a full git panel per repo: branch list (switch/create), commit log,
//! commit-all, push, pull, and cherry-pick (both via drag-and-drop and per-commit button).

use crate::cockpit::long_text::RuleWords;
use camerata_ui::app_folder::{use_app_folder_copy, AppFolder};
use camerata_ui_core::source::{
    badge_text, card_state, offers_delete, offers_rescan_changes, CardState, SourceView,
};
use dioxus::prelude::*;

use crate::server_line::sent;

use crate::source_ui::{
    DangerZone, DeletionRecordLink, FinishDeleting, FullReinspectionButton, RefetchDone,
    RefetchFlow, RescanChangesButton,
};

/// App settings as the BFF reports them (`/api/settings`).
#[derive(Clone, PartialEq, serde::Deserialize)]
struct SettingsView {
    #[serde(default)]
    workspace_root: Option<String>,
}

/// The active project (minimal shape: id / name / repos).
#[derive(Clone, PartialEq, serde::Deserialize)]
struct ProjectLite {
    id: String,
    name: String,
    #[serde(default)]
    repos: Vec<String>,
}

/// One repo's local checkout state (`/api/projects/:id/checkout`).
#[derive(Clone, PartialEq, serde::Deserialize)]
struct RepoCheckout {
    repo: String,
    cloned: bool,
    path: String,
    branch: Option<String>,
    dirty: bool,
    detail: String,
    /// The repo's source status (client source lifecycle). Absent from an older server, in which
    /// case the card falls back to the cloned / not-cloned reading of `cloned`.
    #[serde(default)]
    source: Option<SourceView>,
}

/// One commit from the git log panel.
#[derive(Clone, PartialEq, serde::Deserialize)]
struct CommitRow {
    sha: String,
    short: String,
    subject: String,
    author: String,
    date: String,
}

/// Branch list response from `/api/projects/:id/git/branches`.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
struct BranchListView {
    #[serde(default)]
    current: String,
    #[serde(default)]
    branches: Vec<String>,
}

/// Full git status from `/api/projects/:id/git/status`: branch, dirty flag,
/// ahead/behind counts, and a human-readable detail string.
#[derive(Clone, PartialEq, serde::Deserialize, Default)]
struct GitStatusView {
    #[serde(default)]
    branch: String,
    #[serde(default)]
    dirty: bool,
    #[serde(default)]
    ahead: Option<u32>,
    #[serde(default)]
    behind: Option<u32>,
    #[serde(default)]
    detail: String,
}

// ── BFF fetch helpers ─────────────────────────────────────────────────────────

async fn fetch_settings() -> Option<SettingsView> {
    reqwest::get(format!("{}/api/settings", crate::bff_base()))
        .await
        .ok()?
        .json::<SettingsView>()
        .await
        .ok()
}

async fn set_workspace(folder: &AppFolder, path: &str) -> Option<SettingsView> {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!("{}/api/settings/workspace", crate::bff_base()))
            .json(&serde_json::json!({ "path": path })),
    )
    .await
    .ok()?
    .json::<SettingsView>()
    .await
    .ok()
}

async fn fetch_active_project() -> Option<ProjectLite> {
    // The endpoint returns `null` when no project exists yet; Option parses that.
    reqwest::get(format!("{}/api/projects/active", crate::bff_base()))
        .await
        .ok()?
        .json::<Option<ProjectLite>>()
        .await
        .ok()
        .flatten()
}

async fn fetch_checkout(project_id: &str) -> Option<Vec<RepoCheckout>> {
    reqwest::get(format!(
        "{}/api/projects/{}/checkout",
        crate::bff_base(),
        project_id
    ))
    .await
    .ok()?
    .json::<Vec<RepoCheckout>>()
    .await
    .ok()
}

/// Public wrapper over the internal `clone_project` for the readiness gate's Clone path, which
/// reuses this exact checkout flow (do NOT reimplement cloning). Returns `true` when the checkout
/// call succeeded (a repo list came back).
pub async fn clone_project_public(folder: &AppFolder, project_id: &str) -> bool {
    clone_project(folder, project_id).await.is_ok()
}

/// Clone/update every repo in a project. On success, returns the list of checkout statuses. On
/// failure, returns the server's real error message (e.g. "no workspace folder is set...", "no
/// GitHub token set...") instead of a generic string, so the caller can tell the user WHY it
/// failed rather than toasting a blanket "could not clone" message.
async fn clone_project(folder: &AppFolder, project_id: &str) -> Result<Vec<RepoCheckout>, String> {
    let resp = sent(
        folder,
        reqwest::Client::new().post(format!(
            "{}/api/projects/{}/checkout",
            crate::bff_base(),
            project_id
        )),
    )
    .await
    .map_err(|e| format!("network error: {e}"))?;
    if resp.status().is_success() {
        crate::readiness_gate::project_changed();
        resp.json::<Vec<RepoCheckout>>()
            .await
            .map_err(|e| format!("could not read the server's response: {e}"))
    } else {
        let body: serde_json::Value = resp.json().await.unwrap_or_default();
        Err(body
            .get("error")
            .and_then(|e| e.as_str())
            .unwrap_or("clone or update failed")
            .to_string())
    }
}

async fn start_branch(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    branch: &str,
) -> Option<RepoCheckout> {
    sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/branch",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "repo": repo, "branch": branch })),
    )
    .await
    .ok()?
    .json::<RepoCheckout>()
    .await
    .ok()
}

/// What a Ship came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum ShipOutcome {
    /// The branch was pushed and a pull request opened: its URL.
    Opened(String),
    /// A client engagement: nothing was sent, and this is the notice to show (#785).
    Refused(String),
    /// The ship did not happen for any other reason.
    Failed,
}

/// Push the branch and open a pull request. On a client engagement the server refuses and
/// sends nothing (#785): the answer is [`ShipOutcome::Refused`] with the notice.
async fn ship(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    branch: &str,
    title: &str,
) -> ShipOutcome {
    let Ok(resp) = sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/ship",
                crate::bff_base(),
                project_id
            ))
            .json(
                &serde_json::json!({ "repo": repo, "branch": branch, "title": title, "body": "" }),
            ),
    )
    .await
    else {
        return ShipOutcome::Failed;
    };
    let Ok(v) = resp.json::<serde_json::Value>().await else {
        return ShipOutcome::Failed;
    };
    if let Some(notice) = crate::delivery_notice::refusal_notice(&v) {
        return ShipOutcome::Refused(notice);
    }
    match v.get("pr_url").and_then(|u| u.as_str()) {
        Some(url) if !url.is_empty() => ShipOutcome::Opened(url.to_string()),
        _ => ShipOutcome::Failed,
    }
}

// ── Git panel API calls (issue #37) ──────────────────────────────────────────

/// Minimal percent-encode for `owner/repo` paths in query strings (encodes `/` as `%2F`).
fn urlencoding_simple(s: &str) -> String {
    s.replace('/', "%2F").replace(' ', "%20")
}

/// What the workspace says about uncommitted changes. They are inspected with the rest of the
/// working copy, so it is said in every version; committing them for a pull request is the git
/// writes part's.
fn dirty_notice(git_writes: bool) -> &'static str {
    if git_writes {
        "Uncommitted changes in the working copy. Commit them before shipping."
    } else {
        "Uncommitted changes in the working copy. An inspection reads them too."
    }
}

/// Fetch the full git status (branch + dirty + ahead/behind) for `repo`.
/// Returns `None` when the repo is not locally resolved or git fails.
async fn api_git_status(project_id: &str, repo: &str) -> Option<GitStatusView> {
    let v: serde_json::Value = reqwest::get(format!(
        "{}/api/projects/{}/git/status?repo={}",
        crate::bff_base(),
        project_id,
        urlencoding_simple(repo),
    ))
    .await
    .ok()?
    .json()
    .await
    .ok()?;
    if v.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        serde_json::from_value(v).ok()
    } else {
        None
    }
}

async fn api_git_branches(project_id: &str, repo: &str) -> Option<BranchListView> {
    let v: serde_json::Value = reqwest::get(format!(
        "{}/api/projects/{}/git/branches?repo={}",
        crate::bff_base(),
        project_id,
        urlencoding_simple(repo),
    ))
    .await
    .ok()?
    .json()
    .await
    .ok()?;
    if v.get("ok").and_then(|v| v.as_bool()) == Some(true) {
        serde_json::from_value(v).ok()
    } else {
        None
    }
}

async fn api_git_log(project_id: &str, repo: &str, limit: usize) -> Vec<CommitRow> {
    let v: serde_json::Value = match reqwest::get(format!(
        "{}/api/projects/{}/git/log?repo={}&limit={}",
        crate::bff_base(),
        project_id,
        urlencoding_simple(repo),
        limit,
    ))
    .await
    .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return Vec::new(),
    };
    v.get("commits")
        .and_then(|c| serde_json::from_value(c.clone()).ok())
        .unwrap_or_default()
}

async fn api_git_checkout(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    branch: &str,
    create: bool,
) -> (bool, String) {
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/git/checkout",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "repo": repo, "branch": branch, "create": create })),
    )
    .await
    .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return (false, "network error".to_string()),
    };
    let ok = v.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let msg = v
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    (ok, msg)
}

async fn api_git_commit(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    message: &str,
) -> (bool, String) {
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/git/commit",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "repo": repo, "message": message })),
    )
    .await
    .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return (false, "network error".to_string()),
    };
    let ok = v.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let out = v
        .get("output")
        .or_else(|| v.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    (ok, out)
}

/// What a Push came to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum PushOutcome {
    Pushed,
    /// A client engagement: nothing was sent, and this is the notice to show (#785).
    Refused(String),
    /// The push failed: the server's message.
    Failed(String),
}

async fn api_git_push(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    branch: &str,
) -> PushOutcome {
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/git/push",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "repo": repo, "branch": branch })),
    )
    .await
    .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return PushOutcome::Failed("network error".to_string()),
    };
    if let Some(notice) = crate::delivery_notice::refusal_notice(&v) {
        return PushOutcome::Refused(notice);
    }
    let ok = v.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let msg = v
        .get("message")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    if ok {
        PushOutcome::Pushed
    } else {
        PushOutcome::Failed(msg)
    }
}

async fn api_git_pull(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    branch: &str,
) -> (bool, String) {
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/git/pull",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "repo": repo, "branch": branch })),
    )
    .await
    .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return (false, "network error".to_string()),
    };
    let ok = v.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let out = v
        .get("output")
        .or_else(|| v.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    (ok, out)
}

/// Fetch every branch from origin (no merge/checkout) so the branch list and ahead/behind counts
/// reflect what's on the remote, without touching the working tree.
async fn api_git_fetch(project_id: &str, repo: &str) -> (bool, String) {
    let v: serde_json::Value = match reqwest::Client::new()
        .post(format!(
            "{}/api/projects/{}/git/fetch",
            crate::bff_base(),
            project_id
        ))
        .json(&serde_json::json!({ "repo": repo }))
        .send()
        .await
        .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return (false, "network error".to_string()),
    };
    let ok = v.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let out = v
        .get("output")
        .or_else(|| v.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    (ok, out)
}

async fn api_git_cherry_pick(
    folder: &AppFolder,
    project_id: &str,
    repo: &str,
    sha: &str,
) -> (bool, String) {
    let v: serde_json::Value = match sent(
        folder,
        reqwest::Client::new()
            .post(format!(
                "{}/api/projects/{}/git/cherry-pick",
                crate::bff_base(),
                project_id
            ))
            .json(&serde_json::json!({ "repo": repo, "sha": sha })),
    )
    .await
    .ok()
    {
        Some(r) => r.json().await.unwrap_or_default(),
        None => return (false, "network error".to_string()),
    };
    let ok = v.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let out = v
        .get("output")
        .or_else(|| v.get("message"))
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    (ok, out)
}

/// Result of an "Export JSON" attempt. A user-cancelled save dialog is NOT a failure, so it is
/// kept distinct from a real error to avoid toasting a scary message on an intentional cancel.
enum ExportOutcome {
    Ok,
    Cancelled,
    Failed,
}

/// Export the active project as a JSON file via a native save dialog.
async fn export_project_json(id: &str, name: &str) -> ExportOutcome {
    let Ok(resp) = reqwest::get(format!("{}/api/projects/{}/export", crate::bff_base(), id)).await
    else {
        return ExportOutcome::Failed;
    };
    let Ok(text) = resp.text().await else {
        return ExportOutcome::Failed;
    };
    let slug: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let filename = format!("camerata-project-{slug}.json");
    use camerata_ui::platform::SaveOutcome;
    match camerata_ui::platform::current()
        .save_file(&filename, text.as_bytes())
        .await
    {
        SaveOutcome::Saved => ExportOutcome::Ok,
        SaveOutcome::Failed => ExportOutcome::Failed,
        SaveOutcome::Cancelled => ExportOutcome::Cancelled,
    }
}

// ── RepoHealthPanel ───────────────────────────────────────────────────────────

/// Compact health summary bar: cloned count, dirty count, shown as color-coded pills.
/// Renders nothing when `checkouts` is empty (no project or no repos).
#[component]
fn RepoHealthPanel(checkouts: Vec<RepoCheckout>) -> Element {
    if checkouts.is_empty() {
        return rsx! {};
    }
    let total = checkouts.len();
    let cloned = checkouts.iter().filter(|c| c.cloned).count();
    let dirty = checkouts.iter().filter(|c| c.dirty).count();
    let clone_cls = if cloned == total {
        "ws-health-stat ok"
    } else {
        "ws-health-stat warn"
    };
    let dirty_cls = if dirty == 0 {
        "ws-health-stat ok"
    } else {
        "ws-health-stat bad"
    };
    rsx! {
        div { class: "ws-health",
            div { class: clone_cls,
                span { class: "ws-health-dot" }
                span { "{cloned}/{total} cloned" }
            }
            div { class: dirty_cls,
                span { class: "ws-health-dot" }
                span { if dirty == 0 { "all clean" } else { "{dirty} dirty" } }
            }
        }
    }
}

// ── Top-level view ────────────────────────────────────────────────────────────

#[component]
pub fn WorkspaceView() -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();
    let mut refresh = use_signal(|| 0u32);
    let settings_res = use_resource(move || {
        let _dep = refresh();
        async move { fetch_settings().await }
    });
    let project_res = use_resource(move || {
        let _dep = refresh();
        async move { fetch_active_project().await }
    });

    let settings = settings_res.read().clone().flatten();
    let workspace_root = settings.and_then(|s| s.workspace_root);
    let project = project_res.read().clone().flatten();

    // Checkout status depends on both a workspace + a project; refetched on `refresh`.
    let checkout_res = use_resource(move || {
        let _dep = refresh();
        let pid = project_res.read().clone().flatten().map(|p| p.id);
        async move {
            match pid {
                Some(id) => fetch_checkout(&id).await,
                None => None,
            }
        }
    });
    let checkouts = checkout_res.read().clone().flatten().unwrap_or_default();
    // When the latest inspection finished, for the re-fetch dialog's "inspected commit" label.
    let inspection_res = use_resource(move || {
        let _dep = refresh();
        let pid = project_res.read().clone().flatten().map(|p| p.id);
        async move {
            match pid {
                Some(id) => crate::source_ui::fetch_source_listing(&id)
                    .await
                    .and_then(|l| l.inspection)
                    .map(|i| i.finished_at),
                None => None,
            }
        }
    });
    let inspected_at = inspection_res.read().clone().flatten();

    let busy = use_signal(|| false);

    // Which repo the page is scoped to. A project can hold several repos; rather than stacking a
    // RepoCard per repo, the page shows exactly one repo's slice (checkout + branches + commits +
    // sync) and a `<select>` switches between them. Empty string = "not yet chosen" → we fall back
    // to the first repo when rendering. Kept as the repo slug so it survives project refreshes.
    let mut selected_repo = use_signal(String::new);

    rsx! {
        div { class: "page page-wide",
            p { class: "eyebrow", "Local" }
            h1 { class: "h1", "Repository Workspace" }
            p { class: "lede",
                if crate::features::on(crate::features::Feature::RepoGitWrites) {
                    "Your repos are cloned into a folder you can open and run. The governed fleet edits these local working copies on a branch; you run and test them here; then you ship a branch (push + open a PR). Nothing pushes on its own."
                } else {
                    "Your repos are cloned into a folder you can open. Clone or update them here; an inspection only reads them."
                }
            }

            // ── Workspace folder picker ──────────────────────────────────────
            div { class: "ws-folder",
                p { class: "section-label", "Workspace folder" }
                match &workspace_root {
                    Some(path) => rsx! {
                        div { class: "ws-folder-row",
                            span { class: "ws-path", "{path}" }
                            button {
                                class: "btn-edit-sm",
                                onclick: move |_| {
                                    spawn(async move {
                                        if let Some(folder) = camerata_ui::platform::current()
                                            .pick_folder("Choose workspace folder")
                                            .await
                                        {
                                            let p = folder.to_string_lossy().to_string();
                                            if set_workspace(&app_folder(), &p).await.is_some() {
                                                refresh += 1;
                                            }
                                        }
                                    });
                                },
                                "Change…"
                            }
                        }
                    },
                    None => {
                        // No workspace folder chosen yet. When a repo already resolves to a real
                        // local clone via a per-repo path override ("Link to this folder"), derive
                        // a suggested workspace folder from that clone's PARENT directory instead of
                        // showing a bare empty-state — a repo is already linked somewhere, so
                        // re-asking "no folder chosen" is confusing. The user can accept it in one
                        // click or still pick a different folder.
                        let derived_parent: Option<String> = checkouts.iter().find_map(|c| {
                            if !c.cloned || c.path.is_empty() {
                                return None;
                            }
                            std::path::Path::new(&c.path)
                                .parent()
                                .filter(|p| !p.as_os_str().is_empty())
                                .map(|p| p.to_string_lossy().into_owned())
                        });
                        match derived_parent {
                            Some(parent) => rsx! {
                                div { class: "ws-folder-row",
                                    span { class: "ws-path", "{parent}" }
                                    button {
                                        class: "btn-run",
                                        onclick: {
                                            let parent = parent.clone();
                                            move |_| {
                                                let parent = parent.clone();
                                                spawn(async move {
                                                    if set_workspace(&app_folder(), &parent).await.is_some() {
                                                        refresh += 1;
                                                    }
                                                });
                                            }
                                        },
                                        "Use the repo's parent folder"
                                    }
                                    button {
                                        class: "btn-edit-sm",
                                        onclick: move |_| {
                                            spawn(async move {
                                                if let Some(folder) = camerata_ui::platform::current()
                                                    .pick_folder("Choose workspace folder")
                                                    .await
                                                {
                                                    let p = folder.to_string_lossy().to_string();
                                                    if set_workspace(&app_folder(), &p).await.is_some() {
                                                        refresh += 1;
                                                    }
                                                }
                                            });
                                        },
                                        "Choose a different folder…"
                                    }
                                }
                                p { class: "ws-hint", "Defaulting to the repo's parent folder, since a linked repo already lives there and no workspace folder is set yet." }
                            },
                            None => rsx! {
                                div { class: "ws-folder-row",
                                    span { class: "ws-path none", "No workspace folder chosen yet." }
                                    button {
                                        class: "btn-run",
                                        onclick: move |_| {
                                            spawn(async move {
                                                if let Some(folder) = camerata_ui::platform::current()
                                                    .pick_folder("Choose workspace folder")
                                                    .await
                                                {
                                                    let p = folder.to_string_lossy().to_string();
                                                    if set_workspace(&app_folder(), &p).await.is_some() {
                                                        refresh += 1;
                                                    }
                                                }
                                            });
                                        },
                                        "Choose folder…"
                                    }
                                }
                            },
                        }
                    },
                }
            }

            // ── Repo health summary ──────────────────────────────────────────
            if !checkouts.is_empty() {
                RepoHealthPanel { checkouts: checkouts.clone() }
            }

            // ── Project + repo checkouts ─────────────────────────────────────
            // Repos render whenever there's an active project — even with no workspace root — because
            // a repo can resolve via a per-repo path override ("Link to this folder"). A workspace
            // root is only needed for the derived `<owner>/<repo>` clone layout.
            match &project {
                None => rsx! {
                    p { class: "ws-hint", "No active project. Create a project (and add its repos) first, then come back to clone them here." }
                },
                Some(proj) => {
                    let pid = proj.id.clone();
                    rsx! {
                        div { class: "ws-project",
                            div { class: "ws-project-head",
                                div {
                                    p { class: "section-label", "Project: {proj.name}" }
                                    p { class: "ws-hint", "{proj.repos.len()} repo(s) in scope." }
                                }
                                div { class: "ws-project-actions",
                                    button {
                                        class: "btn-run",
                                        disabled: busy(),
                                        onclick: move |_| {
                                            let id = pid.clone();
                                            let mut busy = busy;
                                            busy.set(true);
                                            spawn(async move {
                                                let result = clone_project(&app_folder(), &id).await;
                                                busy.set(false);
                                                match result {
                                                    Ok(_) => refresh += 1,
                                                    Err(msg) => crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Could not clone or update the repos: {msg}")),
                                                }
                                            });
                                        },
                                        if busy() { "Cloning…" } else { "Clone / update all repos" }
                                    }
                                    {
                                        let export_id = proj.id.clone();
                                        let export_name = proj.name.clone();
                                        rsx! {
                                            button {
                                                class: "btn-edit-sm",
                                                title: "Export project config as JSON",
                                                onclick: move |_| {
                                                    let id = export_id.clone();
                                                    let name = export_name.clone();
                                                    spawn(async move {
                                                        match export_project_json(&id, &name).await {
                                                            ExportOutcome::Ok => crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Exported {name} to JSON.")),
                                                            ExportOutcome::Failed => crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, "Could not export the project JSON.".to_string()),
                                                            ExportOutcome::Cancelled => {}
                                                        }
                                                    });
                                                },
                                                "Export JSON"
                                            }
                                        }
                                    }
                                }
                            }

                            if proj.repos.is_empty() {
                                p { class: "ws-hint", "This project has no repos yet. Add repos to it (via onboarding) to clone them." }
                            }
                            if workspace_root.is_none() && !proj.repos.is_empty() {
                                p { class: "ws-hint", "No workspace folder set. You can still \"Link to this folder\" per repo below to point at an existing clone, or pick a workspace folder above to clone into the standard layout." }
                            }

                            // ── Per-repo scope selector ──────────────────────
                            // Pick which repo the page is about; only that repo's RepoCard renders
                            // below. Defaults to the first repo when nothing is chosen yet.
                            if !proj.repos.is_empty() {
                                {
                                    let repos = proj.repos.clone();
                                    let chosen = selected_repo();
                                    let active_repo = repos
                                        .iter()
                                        .find(|r| **r == chosen)
                                        .cloned()
                                        .unwrap_or_else(|| repos[0].clone());
                                    let active_for_select = active_repo.clone();
                                    let status = checkouts.iter().find(|c| c.repo == active_repo).cloned();
                                    let project_id = proj.id.clone();
                                    rsx! {
                                        div { class: "ws-repo-select",
                                            label { class: "ws-repo-select-label", "Repo" }
                                            select {
                                                class: "ws-repo-select-input",
                                                value: "{active_for_select}",
                                                onchange: move |e| selected_repo.set(e.value()),
                                                for r in repos.iter() {
                                                    option {
                                                        key: "{r}",
                                                        value: "{r}",
                                                        selected: *r == active_for_select,
                                                        "{r}"
                                                    }
                                                }
                                            }
                                        }
                                        // The `key` must sit on the FIRST node of its own rsx block to take
                                        // effect (Dioxus ignores it on later siblings), so the card is built
                                        // in a nested block: switching repos then remounts it and drops its
                                        // local state.
                                        {rsx! {
                                            RepoCard {
                                                key: "{active_repo}",
                                                repo: active_repo.clone(),
                                                project_id,
                                                status,
                                                inspected_at: inspected_at.clone(),
                                                refresh: Some(refresh),
                                                on_linked: move |_| { refresh += 1; },
                                            }
                                        }}
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ── RepoCard ──────────────────────────────────────────────────────────────────

/// The card state of one repo. The server's source status decides when it is present; a server
/// that predates the source lifecycle (no `source`) reads as the old two-state card.
fn card_state_of(status: Option<&RepoCheckout>) -> CardState {
    match status {
        Some(RepoCheckout {
            source: Some(view), ..
        }) => card_state(view),
        Some(s) if s.cloned => CardState::PresentUncompared { sha: None },
        Some(s) => CardState::Unresolved {
            reason: s.detail.clone(),
        },
        None => CardState::Unresolved {
            reason: "not cloned yet".to_string(),
        },
    }
}

#[component]
fn RepoCard(
    repo: String,
    project_id: String,
    status: Option<RepoCheckout>,
    /// When the project's latest inspection finished (labels the re-fetch dialog's "inspected
    /// commit" option).
    #[props(default)]
    inspected_at: Option<String>,
    #[props(default)] refresh: Option<Signal<u32>>,
    on_linked: EventHandler<()>,
) -> Element {
    let app_folder = use_app_folder_copy();
    // Shared page refresh so a Start-branch / Ship here re-fetches the checkout status AND the
    // embedded GitPanel (branch list, ahead/behind). Falls back to a private signal when rendered
    // standalone (tests) so the hook count stays stable and no context is required.
    let local_refresh = use_signal(|| 0u32);
    let mut refresh = refresh.unwrap_or(local_refresh);
    let mut branch = use_signal(|| "camerata/work".to_string());
    let mut title = use_signal(|| "Camerata: changes".to_string());
    let mut pr_url = use_signal(String::new);
    let mut msg = use_signal(String::new);
    let mut working = use_signal(|| false);
    // The notice under Ship when the server refuses it on a client engagement (#785).
    let mut ship_notice = use_signal(|| Option::<String>::None);
    // Inline error surfaced from a rejected "Link to this folder" (origin mismatch / not-a-git
    // folder). Cleared on the next attempt; never mutates the checkout status on failure.
    let mut link_err = use_signal(String::new);
    let mut linking = use_signal(|| false);
    // #788: a link that would change the folder other projects use waits for the confirm:
    // (the folder picked, the confirm text naming those projects).
    let mut link_confirm = use_signal(|| None::<(String, String)>);

    let cloned = status.as_ref().map(|s| s.cloned).unwrap_or(false);
    let detail = status
        .as_ref()
        .map(|s| s.detail.clone())
        .unwrap_or_else(|| "not cloned yet".to_string());
    let dirty = status.as_ref().map(|s| s.dirty).unwrap_or(false);
    let path = status.as_ref().map(|s| s.path.clone()).unwrap_or_default();

    // The source lifecycle reading of this repo (pure mapping, tested in ui-core). An older
    // server reports no `source`; then the card is exactly the old cloned / not-cloned card.
    let state = card_state_of(status.as_ref());
    let present = offers_delete(&state);
    let badge = match &state {
        CardState::Unresolved { .. } => String::new(),
        other => badge_text(other),
    };
    let (deleted_summary, record_id, deleted_path, deleted_sha, sessions_left) =
        match status.as_ref().and_then(|s| s.source.as_ref()) {
            Some(SourceView::Deleted {
                record_id,
                path,
                inspected_sha,
                sessions_left,
                ..
            }) => (
                match &state {
                    CardState::Deleted { summary, .. } => summary.clone(),
                    _ => String::new(),
                },
                record_id.clone(),
                path.clone(),
                inspected_sha.clone(),
                *sessions_left,
            ),
            _ => (String::new(), String::new(), String::new(), None, false),
        };
    let deleted = !record_id.is_empty();
    let rescan = offers_rescan_changes(&state);
    let unreachable = matches!(state, CardState::InspectedUnreachable { .. });
    let badge_class = match &state {
        CardState::Deleted { .. } => "ws-repo-source deleted",
        CardState::Mismatch { .. } => "ws-repo-source mismatch",
        _ => "ws-repo-source",
    };

    rsx! {
        div { class: "ws-repo",
            div { class: "ws-repo-head",
                span { class: "ws-repo-name", "{repo}" }
                span {
                    class: if present { "ws-repo-state cloned" } else if deleted { "ws-repo-state deleted" } else { "ws-repo-state" },
                    "{detail}"
                }
            }
            if !path.is_empty() {
                p { class: "ws-repo-path", "{path}" }
            }
            if !badge.is_empty() {
                p { class: "{badge_class}", "{badge}" }
            }
            if deleted {
                p { class: "ws-repo-source-summary", "{deleted_summary}; record {record_id}" }
                div { class: "ws-repo-actions",
                    RefetchFlow {
                        project_id: project_id.clone(),
                        repo: repo.clone(),
                        destination: deleted_path.clone(),
                        inspected_sha: deleted_sha.clone(),
                        inspected_at: inspected_at.clone(),
                        on_done: {
                            let repo = repo.clone();
                            move |done: RefetchDone| {
                                let mut note = Vec::new();
                                if let Some(new_name) = done.renamed_to {
                                    note.push(format!(
                                        "GitHub now calls this repository {new_name}; the project still records {repo}."
                                    ));
                                }
                                if let Some(notice) = done.notice {
                                    note.push(notice);
                                }
                                msg.set(note.join(" "));
                                on_linked.call(());
                            }
                        },
                    }
                    DeletionRecordLink {
                        project_id: project_id.clone(),
                        record_id: record_id.clone(),
                    }
                }
                if sessions_left {
                    FinishDeleting {
                        project_id: project_id.clone(),
                        repo: repo.clone(),
                        on_done: move |line: String| {
                            msg.set(line);
                            on_linked.call(());
                        },
                    }
                }
                if !msg().is_empty() {
                    p { class: "ws-repo-msg", RuleWords { text: msg() } }
                }
            } else if cloned {
                if rescan || unreachable {
                    div { class: "ws-repo-actions ws-source-actions",
                        if rescan {
                            RescanChangesButton { project_id: project_id.clone(), repo: repo.clone() }
                        }
                        FullReinspectionButton { primary: unreachable }
                    }
                }
                if crate::features::on(crate::features::Feature::RepoGitWrites) {
                div { class: "ws-repo-actions",
                    label { class: "sched-field",
                        span { "Branch" }
                        input {
                            class: "addressee-input ws-branch",
                            value: "{branch}",
                            oninput: move |e| branch.set(e.value()),
                        }
                    }
                    button {
                        class: "btn-edit-sm",
                        disabled: working(),
                        onclick: {
                            let (pid, rp) = (project_id.clone(), repo.clone());
                            move |_| {
                                let (pid, rp, br) = (pid.clone(), rp.clone(), branch());
                                working.set(true);
                                spawn(async move {
                                    match start_branch(&app_folder(), &pid, &rp, &br).await {
                                        Some(_) => {
                                            msg.set(format!("on branch {br}"));
                                            refresh += 1;
                                        }
                                        None => msg.set("could not switch branch".to_string()),
                                    }
                                    working.set(false);
                                });
                            }
                        },
                        "Start branch"
                    }
                    label { class: "sched-field ws-title-field",
                        span { "PR title" }
                        input {
                            class: "addressee-input",
                            value: "{title}",
                            oninput: move |e| title.set(e.value()),
                        }
                    }
                    div { class: "delivery-control",
                        button {
                            class: "btn-run",
                            "data-control": crate::delivery_notice::CTRL_SHIP,
                            disabled: working(),
                            onclick: {
                                let (pid, rp) = (project_id.clone(), repo.clone());
                                move |_| {
                                    let (pid, rp, br, ti) = (pid.clone(), rp.clone(), branch(), title());
                                    working.set(true);
                                    pr_url.set(String::new());
                                    msg.set(String::new());
                                    ship_notice.set(None);
                                    spawn(async move {
                                        match ship(&app_folder(), &pid, &rp, &br, &ti).await {
                                            ShipOutcome::Opened(url) => {
                                                pr_url.set(url);
                                                refresh += 1;
                                            }
                                            ShipOutcome::Refused(notice) => ship_notice.set(Some(notice)),
                                            ShipOutcome::Failed => msg.set("ship failed (check the branch has commits and the token can push)".to_string()),
                                        }
                                        working.set(false);
                                    });
                                }
                            },
                            if working() { "Working…" } else { "Ship (push + PR)" }
                        }
                        if let Some(notice) = ship_notice() {
                            crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_SHIP.to_string() }
                        }
                    }
                }
                }
                if dirty {
                    p { class: "ws-repo-dirty", {dirty_notice(crate::features::on(crate::features::Feature::RepoGitWrites))} }
                }
                if !pr_url().is_empty() {
                    p { class: "ws-repo-pr",
                        "Opened PR: "
                        a { href: "{pr_url}", "{pr_url}" }
                    }
                }
                if !msg().is_empty() {
                    p { class: "ws-repo-msg", RuleWords { text: msg() } }
                }

                // ── Git panel (issue #37) ─────────────────────────────────
                GitPanel {
                    repo: repo.clone(),
                    project_id: project_id.clone(),
                    refresh: Some(refresh),
                }

                // ── Danger zone: only while matching source is on disk ────
                if present {
                    DangerZone {
                        project_id: project_id.clone(),
                        repo: repo.clone(),
                        on_changed: move |_| on_linked.call(()),
                    }
                }
            } else {
                p { class: "ws-hint", "Not cloned. Use \"Clone / update all repos\" above to create a local working copy, or link an existing clone below." }
                div { class: "ws-repo-actions",
                    button {
                        class: "btn-edit-sm",
                        "data-control": crate::cockpit::scan::repo_picker::mark::LINK_FOLDER,
                        disabled: linking(),
                        title: "Point this repo at an existing local clone (validates the clone's origin)",
                        onclick: {
                            let (pid, rp) = (project_id.clone(), repo.clone());
                            move |_| {
                                let (pid, rp) = (pid.clone(), rp.clone());
                                link_err.set(String::new());
                                link_confirm.set(None);
                                spawn(async move {
                                    let Some(folder) = camerata_ui::platform::current()
                                        .pick_folder("Select the existing local clone of this repo")
                                        .await
                                    else {
                                        return; // user cancelled — no state change
                                    };
                                    let path = folder.to_string_lossy().to_string();
                                    linking.set(true);
                                    match crate::readiness_gate::link_repo(&app_folder(), &pid, &rp, &path, false).await {
                                        crate::readiness_gate::LinkOutcome::Linked(_) => {
                                            // Re-fetch checkout status so the row flips to
                                            // cloned/linked with its real resolved path.
                                            on_linked.call(());
                                        }
                                        crate::readiness_gate::LinkOutcome::Rejected(e) => {
                                            link_err.set(e);
                                        }
                                        crate::readiness_gate::LinkOutcome::Confirm(message) => {
                                            link_confirm.set(Some((path, message)));
                                        }
                                    }
                                    linking.set(false);
                                });
                            }
                        },
                        if linking() { "Linking…" } else { "Link to this folder…" }
                    }
                }
                if !link_err().is_empty() {
                    p { class: "ws-repo-msg ws-repo-link-err", RuleWords { text: link_err() } }
                }
                if let Some((folder, message)) = link_confirm() {
                    {
                        let (pid, rp, path) = (project_id.clone(), repo.clone(), folder.clone());
                        rsx! {
                            crate::cockpit::scan::repo_picker::PathNoticeView {
                                notice: crate::cockpit::scan::repo_picker::PathNotice::Confirm {
                                    repo: repo.clone(),
                                    folder,
                                    message,
                                },
                                busy: linking(),
                                on_use: move |_| {},
                                on_change_all: move |_| {
                                    // One link at a time: a double click sends one.
                                    if *linking.peek() {
                                        return;
                                    }
                                    linking.set(true);
                                    let (pid, rp, path) = (pid.clone(), rp.clone(), path.clone());
                                    spawn(async move {
                                        link_confirm.set(None);
                                        match crate::readiness_gate::link_repo(&app_folder(), &pid, &rp, &path, true).await {
                                            crate::readiness_gate::LinkOutcome::Linked(_) => on_linked.call(()),
                                            crate::readiness_gate::LinkOutcome::Rejected(e)
                                            | crate::readiness_gate::LinkOutcome::Confirm(e) => link_err.set(e),
                                        }
                                        linking.set(false);
                                    });
                                },
                                on_cancel: move |_| link_confirm.set(None),
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod branch_choice_tests;
#[cfg(test)]
mod link_confirm_tests;

// ── GitPanel ──────────────────────────────────────────────────────────────────

/// The full local git control panel for one repo. Embedded inside RepoCard when cloned.
/// Provides branch list, commit log, commit-all, push, pull, and cherry-pick.
#[component]
fn GitPanel(
    repo: String,
    project_id: String,
    #[props(default)] refresh: Option<Signal<u32>>,
) -> Element {
    let app_folder = use_app_folder_copy();
    let toasts = use_context::<Signal<Vec<crate::toast::Toast>>>();

    // ── refresh counter (bumped after any mutating git op) ────────────────
    // Shared with the parent page when provided so a commit / branch switch here also refreshes the
    // RepoCard checkout status + health pills (and vice-versa). Falls back to a private signal when
    // rendered standalone (tests).
    let local_refresh = use_signal(|| 0u32);
    let mut git_refresh = refresh.unwrap_or(local_refresh);

    // Branch panel state
    let mut new_branch_input = use_signal(String::new);
    let mut branch_working = use_signal(|| false);
    // In-flight guard for cherry-pick (both the drop target and the per-commit button) so a
    // double-fire cannot apply the same commit twice.
    let mut cherry_working = use_signal(|| false);

    // Commit panel state
    let mut commit_msg = use_signal(String::new);
    let mut commit_working = use_signal(|| false);

    // Push / pull state
    let mut net_working = use_signal(|| false);
    // The notice under Push when the server refuses it on a client engagement (#785).
    let mut push_notice = use_signal(|| Option::<String>::None);

    // Filter queries: narrow the branch chips + commit rows by a case-insensitive substring. The
    // pure predicates live in `camerata_ui_core::git`; here we just hold the query text.
    let mut branch_filter = use_signal(String::new);
    let mut commit_filter = use_signal(String::new);

    // Drag-and-drop: stash the SHA of the row being dragged
    let mut dragged_sha = use_signal(String::new);

    // ── data fetches ─────────────────────────────────────────────────────────
    let pid_s = project_id.clone();
    let rp_s = repo.clone();
    let status_res = use_resource(move || {
        let _dep = git_refresh();
        let pid = pid_s.clone();
        let rp = rp_s.clone();
        async move { api_git_status(&pid, &rp).await }
    });

    let pid_b = project_id.clone();
    let rp_b = repo.clone();
    let branches_res = use_resource(move || {
        let _dep = git_refresh();
        let pid = pid_b.clone();
        let rp = rp_b.clone();
        async move { api_git_branches(&pid, &rp).await }
    });

    let pid_l = project_id.clone();
    let rp_l = repo.clone();
    let log_res = use_resource(move || {
        let _dep = git_refresh();
        let pid = pid_l.clone();
        let rp = rp_l.clone();
        async move { api_git_log(&pid, &rp, 30).await }
    });

    let git_status = status_res.read().clone().flatten();
    let mut branch_list = branches_res.read().clone().flatten().unwrap_or_default();
    // Pin main/master first so the default branch is always easiest to find in a long list
    // (pure helper in ui-core so the sort itself is unit-testable).
    branch_list.branches = camerata_ui_core::git::sort_branches(&branch_list.branches);
    let commits: Vec<CommitRow> = log_res
        .read()
        .as_ref()
        .map(|v| v.clone())
        .unwrap_or_default();
    let current_branch = branch_list.current.clone();

    // Branch, commit, cherry-pick and push are not drawn while git writes are switched off.
    let git_writes = crate::features::on(crate::features::Feature::RepoGitWrites);
    rsx! {
        div { class: "git-panel",
            // Repo the git/sync area is scoped to — echoed at the top of the sync area (not just the
            // checkout head above) so the active repo is unambiguous while operating the git panel.
            div { class: "git-panel-repo",
                span { class: "git-panel-repo-label", "repo:" }
                span { class: "git-panel-repo-name", "{repo}" }
            }
            // ── Status bar (branch · ahead/behind · dirty) ────────────────
            {
                let status_detail = git_status.as_ref().map(|s| s.detail.clone()).unwrap_or_default();
                let is_dirty = git_status.as_ref().map(|s| s.dirty).unwrap_or(false);
                let ahead = git_status.as_ref().and_then(|s| s.ahead);
                let behind = git_status.as_ref().and_then(|s| s.behind);
                let has_status = !status_detail.is_empty();
                rsx! {
                    if has_status {
                        div { class: "git-status-bar",
                            span { class: "git-status-detail", "{status_detail}" }
                            if is_dirty {
                                span { class: "git-status-badge git-status-dirty", "dirty" }
                            }
                            if ahead == Some(0) && behind == Some(0) {
                                span { class: "git-status-badge git-status-sync", "in sync" }
                            } else {
                                if let Some(a) = ahead {
                                    if a > 0 {
                                        span { class: "git-status-badge git-status-ahead", "{a} ahead" }
                                    }
                                }
                                if let Some(b) = behind {
                                    if b > 0 {
                                        span { class: "git-status-badge git-status-behind", "{b} behind" }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // ── Branch list ───────────────────────────────────────────────
            div { class: "git-section",
                p { class: "git-section-label", "Branches" }

                // Filter branches by a case-insensitive substring (pure predicate in ui-core).
                input {
                    class: "addressee-input git-filter-input",
                    placeholder: "Filter branches…",
                    value: "{branch_filter}",
                    oninput: move |e| branch_filter.set(e.value()),
                }

                // Existing branches: click to switch; each is also a drop target for cherry-pick
                div { class: "git-branch-list",
                    for br in branch_list.branches.iter().filter(|b| camerata_ui_core::git::branch_matches(b, &branch_filter())) {
                        {
                            let br_name = br.clone();
                            let is_current = *br == current_branch;
                            let pid_sw = project_id.clone();
                            let rp_sw = repo.clone();
                            rsx! {
                                div {
                                    key: "{br_name}",
                                    class: if is_current { "git-branch current drop-target" } else { "git-branch" },
                                    "data-control": "branch-{br_name}",
                                    // Drop target: the server cherry-picks onto HEAD, so ONLY the current
                                    // branch chip accepts a drop. Non-current chips do not `prevent_default`
                                    // in `ondragover`, so the browser rejects the drop there entirely (a drop
                                    // onto `release/x` while on `main` can no longer silently land on `main`).
                                    ondragover: move |evt| { if is_current { evt.prevent_default(); } },
                                    ondrop: {
                                        let pid = pid_sw.clone();
                                        let rp = rp_sw.clone();
                                        move |evt| {
                                            evt.prevent_default();
                                            if !is_current || !git_writes { return; }
                                            let sha = dragged_sha();
                                            // Clear the stashed SHA immediately so a stray second drop of
                                            // unrelated content cannot re-fire the same cherry-pick.
                                            dragged_sha.set(String::new());
                                            if sha.is_empty() { return; }
                                            if cherry_working() { return; }
                                            let pid = pid.clone();
                                            let rp = rp.clone();
                                            cherry_working.set(true);
                                            spawn(async move {
                                                let (ok, out) = api_git_cherry_pick(&app_folder(), &pid, &rp, &sha).await;
                                                cherry_working.set(false);
                                                if ok {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Cherry-picked {sha} onto current branch."));
                                                    git_refresh += 1;
                                                } else {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Cherry-pick failed: {out}"));
                                                }
                                            });
                                        }
                                    },
                                    // Click to switch branches
                                    onclick: {
                                        let pid = pid_sw.clone();
                                        let rp = rp_sw.clone();
                                        let br2 = br_name.clone();
                                        move |_| {
                                            if is_current { return; }
                                            if branch_working() { return; }
                                            let pid = pid.clone();
                                            let rp = rp.clone();
                                            let br2 = br2.clone();
                                            branch_working.set(true);
                                            spawn(async move {
                                                let (ok, err_msg) = api_git_checkout(&app_folder(), &pid, &rp, &br2, false).await;
                                                branch_working.set(false);
                                                if ok {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Switched to {br2}"));
                                                    git_refresh += 1;
                                                } else {
                                                    crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Switch failed: {err_msg}"));
                                                }
                                            });
                                        }
                                    },
                                    span { class: "git-branch-name", "{br_name}" }
                                    if is_current {
                                        span { class: "git-branch-current-mark", "HEAD" }
                                    }
                                }
                            }
                        }
                    }
                    if branch_list.branches.is_empty() {
                        p { class: "ws-hint", "No local branches (clone / update first)." }
                    } else if !branch_list.branches.iter().any(|b| camerata_ui_core::git::branch_matches(b, &branch_filter())) {
                        p { class: "ws-hint", "No branches match this filter." }
                    }
                }

                // New branch input + create button
                if git_writes {
                div { class: "git-new-branch-row",
                    input {
                        class: "addressee-input git-new-branch-input",
                        placeholder: "new-branch-name",
                        value: "{new_branch_input}",
                        oninput: move |e| new_branch_input.set(e.value()),
                    }
                    button {
                        class: "btn-edit-sm",
                        disabled: branch_working() || new_branch_input().trim().is_empty(),
                        onclick: {
                            let pid = project_id.clone();
                            let rp = repo.clone();
                            move |_| {
                                let br = new_branch_input().trim().to_string();
                                if br.is_empty() { return; }
                                let pid = pid.clone();
                                let rp = rp.clone();
                                branch_working.set(true);
                                spawn(async move {
                                    let (ok, err_msg) = api_git_checkout(&app_folder(), &pid, &rp, &br, true).await;
                                    branch_working.set(false);
                                    if ok {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Created and switched to {br}"));
                                        new_branch_input.set(String::new());
                                        git_refresh += 1;
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Create branch failed: {err_msg}"));
                                    }
                                });
                            }
                        },
                        if branch_working() { "Working…" } else { "New branch" }
                    }
                }
                }
            }

            // ── Commit-all ────────────────────────────────────────────────
            if git_writes {
            div { class: "git-section",
                p { class: "git-section-label", "Commit" }
                div { class: "git-commit-row",
                    input {
                        class: "addressee-input git-commit-input",
                        placeholder: "Commit message",
                        value: "{commit_msg}",
                        oninput: move |e| commit_msg.set(e.value()),
                    }
                    button {
                        class: "btn-edit-sm",
                        disabled: commit_working() || commit_msg().trim().is_empty(),
                        onclick: {
                            let pid = project_id.clone();
                            let rp = repo.clone();
                            move |_| {
                                let msg_txt = commit_msg().trim().to_string();
                                if msg_txt.is_empty() { return; }
                                let pid = pid.clone();
                                let rp = rp.clone();
                                commit_working.set(true);
                                spawn(async move {
                                    let (ok, out) = api_git_commit(&app_folder(), &pid, &rp, &msg_txt).await;
                                    commit_working.set(false);
                                    if ok {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Committed: {out}"));
                                        commit_msg.set(String::new());
                                        git_refresh += 1;
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Commit failed: {out}"));
                                    }
                                });
                            }
                        },
                        if commit_working() { "Committing…" } else { "Commit all" }
                    }
                }
            }
            }

            // ── Push / Pull ───────────────────────────────────────────────
            div { class: "git-section git-net-row",
                p { class: "git-section-label", "Sync ({current_branch})" }
                div { class: "git-net-btns",
                    button {
                        class: "btn-edit-sm",
                        disabled: net_working() || current_branch.is_empty(),
                        onclick: {
                            let pid = project_id.clone();
                            let rp = repo.clone();
                            let br = current_branch.clone();
                            move |_| {
                                let pid = pid.clone();
                                let rp = rp.clone();
                                let br = br.clone();
                                net_working.set(true);
                                spawn(async move {
                                    let (ok, out) = api_git_pull(&app_folder(), &pid, &rp, &br).await;
                                    net_working.set(false);
                                    if ok {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Pulled {br}: {out}"));
                                        git_refresh += 1;
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Pull failed: {out}"));
                                    }
                                });
                            }
                        },
                        if net_working() { "Working…" } else { "Pull" }
                    }
                    if git_writes {
                    div { class: "delivery-control",
                        button {
                            class: "btn-run-sm",
                            "data-control": crate::delivery_notice::CTRL_PUSH,
                            disabled: net_working() || current_branch.is_empty(),
                            onclick: {
                                let pid = project_id.clone();
                                let rp = repo.clone();
                                let br = current_branch.clone();
                                move |_| {
                                    let pid = pid.clone();
                                    let rp = rp.clone();
                                    let br = br.clone();
                                    net_working.set(true);
                                    push_notice.set(None);
                                    spawn(async move {
                                        let outcome = api_git_push(&app_folder(), &pid, &rp, &br).await;
                                        net_working.set(false);
                                        match outcome {
                                            PushOutcome::Pushed => {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Pushed {br} to origin."));
                                                git_refresh += 1;
                                            }
                                            PushOutcome::Refused(notice) => push_notice.set(Some(notice)),
                                            PushOutcome::Failed(out) => {
                                                crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Push failed: {out}"));
                                            }
                                        }
                                    });
                                }
                            },
                            if net_working() { "Working…" } else { "Push" }
                        }
                        if let Some(notice) = push_notice() {
                            crate::delivery_notice::DeliveryNotice { notice, control: crate::delivery_notice::CTRL_PUSH.to_string() }
                        }
                    }
                    }
                    button {
                        class: "btn-edit-sm",
                        disabled: net_working(),
                        title: "Fetch every branch from origin (no merge, no checkout)",
                        onclick: {
                            let pid = project_id.clone();
                            let rp = repo.clone();
                            move |_| {
                                let pid = pid.clone();
                                let rp = rp.clone();
                                net_working.set(true);
                                spawn(async move {
                                    let (ok, out) = api_git_fetch(&pid, &rp).await;
                                    net_working.set(false);
                                    if ok {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, "Fetched all branches from origin.".to_string());
                                        git_refresh += 1;
                                    } else {
                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Fetch failed: {out}"));
                                    }
                                });
                            }
                        },
                        if net_working() { "Working…" } else { "Fetch all" }
                    }
                }
            }

            // ── Commit log ────────────────────────────────────────────────
            div { class: "git-section",
                p { class: "git-section-label",
                    "Recent commits"
                    span { class: "git-log-hint", " (drag a row onto the current branch to cherry-pick it onto HEAD, or use the button)" }
                }
                // Search commits by a case-insensitive substring over short-sha / subject / author
                // (pure predicate in ui-core).
                input {
                    class: "addressee-input git-filter-input",
                    placeholder: "Search commits…",
                    value: "{commit_filter}",
                    oninput: move |e| commit_filter.set(e.value()),
                }
                div { class: "git-log",
                    for commit in commits.iter().filter(|c| camerata_ui_core::git::commit_matches(&c.short, &c.subject, &c.author, &commit_filter())) {
                        {
                            let sha = commit.sha.clone();
                            let short = commit.short.clone();
                            let subject = commit.subject.clone();
                            let author = commit.author.clone();
                            let date = commit.date.clone();
                            let pid_cp = project_id.clone();
                            let rp_cp = repo.clone();
                            let sha_drag = sha.clone();
                            let sha_btn = sha.clone();
                            rsx! {
                                div {
                                    key: "{sha}",
                                    class: "git-commit-row-log",
                                    // Draggable: stash SHA on drag start so drop targets can read it
                                    draggable: if git_writes { "true" } else { "false" },
                                    ondragstart: {
                                        let sha_d = sha_drag.clone();
                                        move |_| { dragged_sha.set(sha_d.clone()); }
                                    },
                                    div { class: "git-commit-meta",
                                        span { class: "git-commit-short", "{short}" }
                                        span { class: "git-commit-date", "{date}" }
                                        span { class: "git-commit-author", "{author}" }
                                    }
                                    div { class: "git-commit-subject", "{subject}" }
                                    // Per-commit cherry-pick button: fallback when drag is
                                    // unavailable, and a convenience shortcut regardless
                                    if git_writes {
                                    button {
                                        class: "btn-edit-sm git-cherry-btn",
                                        disabled: cherry_working(),
                                        title: "Cherry-pick {short} onto current branch",
                                        onclick: {
                                            let pid = pid_cp.clone();
                                            let rp = rp_cp.clone();
                                            let sha = sha_btn.clone();
                                            move |_| {
                                                if cherry_working() { return; }
                                                let pid = pid.clone();
                                                let rp = rp.clone();
                                                let sha = sha.clone();
                                                cherry_working.set(true);
                                                spawn(async move {
                                                    let (ok, out) = api_git_cherry_pick(&app_folder(), &pid, &rp, &sha).await;
                                                    cherry_working.set(false);
                                                    if ok {
                                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Info, format!("Cherry-picked {sha}."));
                                                        git_refresh += 1;
                                                    } else {
                                                        crate::toast::push_toast(toasts, crate::toast::ToastKind::Error, format!("Cherry-pick conflict: {out}"));
                                                    }
                                                });
                                            }
                                        },
                                        "Cherry-pick"
                                    }
                                    }
                                }
                            }
                        }
                    }
                    if commits.is_empty() {
                        p { class: "ws-hint", "No commits yet." }
                    } else if !commits.iter().any(|c| camerata_ui_core::git::commit_matches(&c.short, &c.subject, &c.author, &commit_filter())) {
                        p { class: "ws-hint", "No commits match this search." }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Pure-logic: the query-string encoder used for every git/* request ─────────
    #[test]
    fn urlencoding_simple_encodes_slash_and_space() {
        assert_eq!(urlencoding_simple("zernst3/agora"), "zernst3%2Fagora");
        assert_eq!(urlencoding_simple("a b/c"), "a%20b%2Fc");
        // Nothing else is touched — a plain repo slug round-trips unchanged.
        assert_eq!(urlencoding_simple("plainrepo"), "plainrepo");
    }

    // ── Tier 2: network-helper tests (wiremock) ──────────────────────────────────
    // Each points the helper at a fake BFF via the CAMERATA_BFF_URL seam and asserts the
    // request CONTRACT (method + path + exact body for mutations). The env override is
    // process-global, so these must not run concurrently with each other; cargo runs the
    // tests in this module in-process and they each set+remove the var around one await.

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_settings_parses_workspace_root() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/settings"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "workspace_root": "/tmp/ws" })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_settings().await;

        let out = out.expect("settings parse");
        assert_eq!(out.workspace_root.as_deref(), Some("/tmp/ws"));
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn set_workspace_posts_the_path() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/settings/workspace"))
            .and(body_json(serde_json::json!({ "path": "/tmp/ws" })))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "workspace_root": "/tmp/ws" })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::set_workspace(&AppFolder::default(), "/tmp/ws").await;

        assert_eq!(
            out.expect("settings echo").workspace_root.as_deref(),
            Some("/tmp/ws")
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_active_project_parses_null_as_none() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/active"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!(null)))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_active_project().await;

        assert!(out.is_none(), "a null body means no active project");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_active_project_parses_a_project() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/active"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "id": "proj-7",
                "name": "Acme",
                "repos": ["zernst3/agora"],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_active_project().await;

        let proj = out.expect("project parsed");
        assert_eq!(proj.id, "proj-7");
        assert_eq!(proj.name, "Acme");
        assert_eq!(proj.repos, vec!["zernst3/agora".to_string()]);
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn fetch_checkout_hits_project_scoped_path() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/checkout"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                    "repo": "zernst3/agora",
                    "cloned": true,
                    "path": "/tmp/ws/zernst3/agora",
                    "branch": "main",
                    "dirty": false,
                    "detail": "on main",
                }])),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::fetch_checkout("proj-7").await;

        let rows = out.expect("checkout list");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].repo, "zernst3/agora");
        assert!(rows[0].cloned);
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn clone_project_posts_to_checkout() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/checkout"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!([{
                    "repo": "zernst3/agora",
                    "cloned": true,
                    "path": "/tmp/ws/zernst3/agora",
                    "branch": "main",
                    "dirty": false,
                    "detail": "cloned",
                }])),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::clone_project(&AppFolder::default(), "proj-7").await;

        let rows = out.expect("clone result");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].detail, "cloned");
    }

    // A server error must surface as `Err(message)` — carrying the server's real error text —
    // so the caller can toast WHY it failed (workspace-F4) instead of a generic message.
    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn clone_project_returns_err_with_server_message_on_failure() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/checkout"))
            .respond_with(
                ResponseTemplate::new(500)
                    .set_body_json(serde_json::json!({ "error": "no GitHub token set" })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::clone_project(&AppFolder::default(), "proj-7").await;

        match out {
            Err(msg) => assert_eq!(msg, "no GitHub token set"),
            Ok(_) => panic!("a non-2xx response must yield Err so the caller can toast a failure"),
        }
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn start_branch_posts_repo_and_branch() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/branch"))
            .and(body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "branch": "camerata/work",
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "cloned": true,
                "path": "/tmp/ws/zernst3/agora",
                "branch": "camerata/work",
                "dirty": false,
                "detail": "on branch camerata/work",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::start_branch(
            &AppFolder::default(),
            "proj-7",
            "zernst3/agora",
            "camerata/work",
        )
        .await;

        assert_eq!(
            out.expect("checkout").branch.as_deref(),
            Some("camerata/work")
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn ship_posts_full_body_and_returns_pr_url() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/ship"))
            .and(body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "branch": "camerata/work",
                "title": "Camerata: changes",
                "body": "",
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "pr_url": "https://github.com/zernst3/agora/pull/42",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::ship(
            &AppFolder::default(),
            "proj-7",
            "zernst3/agora",
            "camerata/work",
            "Camerata: changes",
        )
        .await;

        assert_eq!(
            out,
            super::ShipOutcome::Opened("https://github.com/zernst3/agora/pull/42".to_string())
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_status_requires_ok_true_and_encodes_repo() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        // wiremock decodes the query param, so the matcher sees the raw "owner/repo".
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/git/status"))
            .and(query_param("repo", "zernst3/agora"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "branch": "main",
                "dirty": true,
                "ahead": 2,
                "behind": 0,
                "detail": "ahead 2",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::api_git_status("proj-7", "zernst3/agora").await;

        let st = out.expect("status parsed when ok=true");
        assert_eq!(st.branch, "main");
        assert!(st.dirty);
        assert_eq!(st.ahead, Some(2));
        assert_eq!(st.behind, Some(0));
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_status_returns_none_when_not_ok() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/git/status"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": false })),
            )
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::api_git_status("proj-7", "zernst3/agora").await;

        assert!(out.is_none(), "ok=false collapses to None");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_branches_parses_current_and_list() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/git/branches"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "current": "main",
                "branches": ["main", "camerata/work"],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::api_git_branches("proj-7", "zernst3/agora").await;

        let bl = out.expect("branches parsed");
        assert_eq!(bl.current, "main");
        assert_eq!(
            bl.branches,
            vec!["main".to_string(), "camerata/work".to_string()]
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_log_extracts_commits_array() {
        use wiremock::matchers::{method, path, query_param};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/git/log"))
            .and(query_param("limit", "30"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "commits": [{
                    "sha": "abcdef0123",
                    "short": "abcdef0",
                    "subject": "Initial commit",
                    "author": "Zach",
                    "date": "2026-06-30",
                }],
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::api_git_log("proj-7", "zernst3/agora", 30).await;

        assert_eq!(out.len(), 1);
        assert_eq!(out[0].sha, "abcdef0123");
        assert_eq!(out[0].subject, "Initial commit");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_checkout_posts_create_flag_and_returns_ok_message() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/checkout"))
            .and(body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "branch": "feature/x",
                "create": true,
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "message": "created feature/x",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let (ok, msg) = super::api_git_checkout(
            &AppFolder::default(),
            "proj-7",
            "zernst3/agora",
            "feature/x",
            true,
        )
        .await;

        assert!(ok);
        assert_eq!(msg, "created feature/x");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_commit_posts_message_and_reads_output() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/commit"))
            .and(body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "message": "wip",
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "output": "1 file changed",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let (ok, out) =
            super::api_git_commit(&AppFolder::default(), "proj-7", "zernst3/agora", "wip").await;

        assert!(ok);
        assert_eq!(out, "1 file changed");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_push_posts_branch() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/push"))
            .and(body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "branch": "camerata/work",
            })))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
            )
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let out = super::api_git_push(
            &AppFolder::default(),
            "proj-7",
            "zernst3/agora",
            "camerata/work",
        )
        .await;

        assert_eq!(out, super::PushOutcome::Pushed);
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_pull_reports_failure_message() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/pull"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": false,
                "message": "merge conflict",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let (ok, out) =
            super::api_git_pull(&AppFolder::default(), "proj-7", "zernst3/agora", "main").await;

        assert!(!ok);
        assert_eq!(out, "merge conflict");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_fetch_posts_repo() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/fetch"))
            .and(body_json(serde_json::json!({ "repo": "zernst3/agora" })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "output": "fetched",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let (ok, out) = super::api_git_fetch("proj-7", "zernst3/agora").await;

        assert!(ok);
        assert_eq!(out, "fetched");
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_fetch_reports_failure_message() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/fetch"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": false,
                "message": "no GitHub token set. Set CAMERATA_GITHUB_TOKEN to fetch.",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let (ok, out) = super::api_git_fetch("proj-7", "zernst3/agora").await;

        assert!(!ok);
        assert_eq!(
            out,
            "no GitHub token set. Set CAMERATA_GITHUB_TOKEN to fetch."
        );
    }

    #[tokio::test]
    #[serial_test::serial(process_env)]
    async fn api_git_cherry_pick_posts_sha() {
        use wiremock::matchers::{body_json, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/projects/proj-7/git/cherry-pick"))
            .and(body_json(serde_json::json!({
                "repo": "zernst3/agora",
                "sha": "abcdef0123",
            })))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true,
                "output": "applied",
            })))
            .expect(1)
            .mount(&server)
            .await;

        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let (ok, out) = super::api_git_cherry_pick(
            &AppFolder::default(),
            "proj-7",
            "zernst3/agora",
            "abcdef0123",
        )
        .await;

        assert!(ok);
        assert_eq!(out, "applied");
    }

    // ── Tier 1: render tests (dioxus-ssr) ────────────────────────────────────────

    #[test]
    fn repo_health_panel_all_cloned_and_clean() {
        fn harness() -> Element {
            rsx! {
                RepoHealthPanel {
                    checkouts: vec![
                        super::RepoCheckout {
                            repo: "acme/alpha".to_string(),
                            cloned: true,
                            path: "/ws/acme/alpha".to_string(),
                            branch: Some("main".to_string()),
                            dirty: false,
                            detail: String::new(),
                            source: None,
                        },
                        super::RepoCheckout {
                            repo: "acme/beta".to_string(),
                            cloned: true,
                            path: "/ws/acme/beta".to_string(),
                            branch: Some("main".to_string()),
                            dirty: false,
                            detail: String::new(),
                            source: None,
                        },
                    ],
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("2/2 cloned"), "cloned pill shows 2/2");
        assert!(html.contains("all clean"), "dirty pill shows all clean");
        assert!(html.contains("ws-health-stat ok"), "ok class present");
    }

    #[test]
    fn repo_health_panel_partially_cloned_and_dirty() {
        fn harness() -> Element {
            rsx! {
                RepoHealthPanel {
                    checkouts: vec![
                        super::RepoCheckout {
                            repo: "acme/alpha".to_string(),
                            cloned: true,
                            path: "/ws/acme/alpha".to_string(),
                            branch: Some("main".to_string()),
                            dirty: true,
                            detail: String::new(),
                            source: None,
                        },
                        super::RepoCheckout {
                            repo: "acme/beta".to_string(),
                            cloned: false,
                            path: String::new(),
                            branch: None,
                            dirty: false,
                            detail: "not cloned".to_string(),
                            source: None,
                        },
                    ],
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("1/2 cloned"), "cloned pill shows 1/2");
        assert!(html.contains("1 dirty"), "dirty pill shows 1");
        assert!(
            html.contains("ws-health-stat warn"),
            "warn class for partial clone"
        );
        assert!(html.contains("ws-health-stat bad"), "bad class for dirty");
    }

    #[test]
    fn repo_health_panel_empty_renders_nothing() {
        fn harness() -> Element {
            rsx! { RepoHealthPanel { checkouts: vec![] } }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(
            !html.contains("ws-health"),
            "empty checkouts renders nothing"
        );
    }

    // ── RepoCard source states (client source lifecycle) ─────────────────────────

    const SHA_A: &str = "3f2a9c14e0b7aaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const SHA_B: &str = "9b7e21c0000bbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    fn present_source(
        head: &str,
        inspected: &str,
        newer: Option<u64>,
        reachable: bool,
    ) -> SourceView {
        SourceView::Present {
            repo: "acme/app".to_string(),
            path: "/w/acme/app".to_string(),
            head_sha: Some(head.to_string()),
            head_branch: Some("main".to_string()),
            dirty: false,
            inspected_sha: Some(inspected.to_string()),
            inspected_at: Some("2026-10-24T10:05:00Z".to_string()),
            newer_commits: newer,
            inspected_commit_reachable: reachable,
            has_deletion_history: false,
        }
    }

    fn deleted_source() -> SourceView {
        SourceView::Deleted {
            repo: "acme/app".to_string(),
            path: "/w/acme/app".to_string(),
            deleted_at: "2026-10-24T17:40:19Z".to_string(),
            record_id: "del-p1-acme-app-20261024T174019Z".to_string(),
            inspected_sha: Some(SHA_A.to_string()),
            total_files: 2729,
            total_bytes: 182_900_000,
            summary: "2,729 files, 182.9 MB removed".to_string(),
            sessions_left: false,
        }
    }

    fn checkout_with(source: SourceView) -> RepoCheckout {
        let cloned = matches!(source, SourceView::Present { .. });
        RepoCheckout {
            repo: "acme/app".to_string(),
            cloned,
            path: "/w/acme/app".to_string(),
            branch: cloned.then(|| "main".to_string()),
            dirty: false,
            detail: if cloned {
                "on main, clean".to_string()
            } else {
                "source deleted on 24 Oct 2026; use Re-fetch source".to_string()
            },
            source: Some(source),
        }
    }

    fn render_card(source: SourceView) -> String {
        fn harness(source: SourceView) -> Element {
            use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
            rsx! {
                RepoCard {
                    repo: "acme/app".to_string(),
                    project_id: "p1".to_string(),
                    status: Some(checkout_with(source)),
                    on_linked: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new_with_props(harness, source);
        vdom.rebuild_in_place();
        dioxus_ssr::render(&vdom)
    }

    /// Uncommitted changes come along to another branch and are inspected with it, so the card says
    /// they are there also in a version that cannot commit them.
    #[test]
    fn the_card_says_there_are_uncommitted_changes_with_git_writes_on_and_off() {
        fn card(on: &[crate::features::Feature]) -> Element {
            crate::features::provide_only(on);
            use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
            let mut status = checkout_with(present_source(SHA_A, SHA_A, None, true));
            status.dirty = true;
            rsx! {
                RepoCard {
                    repo: "acme/app".to_string(),
                    project_id: "p1".to_string(),
                    status: Some(status),
                    on_linked: move |_| {},
                }
            }
        }
        let html = |app: fn() -> Element| {
            let mut vdom = VirtualDom::new(app);
            vdom.rebuild_in_place();
            dioxus_ssr::render(&vdom)
        };
        let off = html(|| card(&[]));
        assert!(off.contains("Uncommitted changes in the working copy."));
        assert!(!off.contains("shipping"), "{off}");
        let on = html(|| card(&crate::features::Feature::ALL));
        assert!(on.contains("Commit them before shipping."), "{on}");
    }

    /// A deleted card offers "Finish deleting" exactly when the deletion left a Claude Code
    /// session file, list or saved run behind (#889).
    #[test]
    fn a_deleted_card_offers_finish_deleting_only_while_sessions_are_left() {
        let clear = render_card(deleted_source());
        assert!(!clear.contains("Finish deleting"), "{clear}");
        let mut left = deleted_source();
        if let SourceView::Deleted { sessions_left, .. } = &mut left {
            *sessions_left = true;
        }
        let html = render_card(left);
        assert!(html.contains("Finish deleting"), "{html}");
        assert!(html.contains("Re-fetch source"), "{html}");
    }

    #[test]
    fn repo_card_deleted_renders_badge_summary_and_refetch_primary() {
        let html = render_card(deleted_source());
        assert!(html.contains("Source deleted on 24 Oct 2026"), "{html}");
        assert!(html.contains("ws-repo-source deleted"), "danger styling");
        assert!(
            html.contains("2,729 files, 182.9 MB removed; record del-p1-acme-app-20261024T174019Z"),
            "{html}"
        );
        assert!(html.contains("Re-fetch source"));
        assert!(html.contains("btn-run"), "re-fetch is the primary action");
        assert!(html.contains("View deletion record"));
        // Nothing that needs the source on disk.
        assert!(!html.contains("Danger zone"));
        assert!(!html.contains("Start branch"));
        assert!(!html.contains("git-panel"));
        assert!(!html.contains("Ship (push + PR)"));
    }

    #[test]
    fn repo_card_newer_renders_commits_newer_and_rescan_changes_primary() {
        let html = render_card(present_source(SHA_B, SHA_A, Some(14), true));
        assert!(
            html.contains("Source at 9b7e21c, 14 commits newer than the inspection (3f2a9c1)"),
            "{html}"
        );
        assert!(html.contains("Rescan changes"));
        assert!(html.contains("Full re-inspection"));
        assert!(
            html.contains("Danger zone"),
            "source is on disk, so it can be deleted"
        );
    }

    #[test]
    fn repo_card_at_inspected_commit_renders_badge_and_danger_zone() {
        let html = render_card(present_source(SHA_A, SHA_A, Some(0), true));
        assert!(
            html.contains("Source at 3f2a9c1 (the inspected commit)"),
            "{html}"
        );
        assert!(html.contains("Danger zone"));
        assert!(html.contains("Delete source code from this machine"));
        assert!(html.contains(
            "Removes the checkout and every other copy Camerata holds. Findings and exports stay."
        ));
        assert!(
            html.contains("Rescan changes"),
            "the code is the same, but the rules may have changed (#1635): {html}"
        );
        assert!(html.contains("Full re-inspection"), "{html}");
        assert!(!html.contains("Re-fetch source"));
        assert!(
            html.contains("Start branch"),
            "the git workflow is unchanged"
        );
    }

    #[test]
    fn repo_card_unreachable_commit_offers_only_full_reinspection() {
        let html = render_card(present_source(SHA_B, SHA_A, None, false));
        assert!(html.contains("history was rewritten"), "{html}");
        assert!(html.contains("Full re-inspection"));
        assert!(!html.contains("Rescan changes"));
        assert!(html.contains("Danger zone"));
    }

    // RepoCard with status=None renders the "not cloned" branch, which does NOT mount
    // GitPanel (that only renders when cloned) and issues no fetches — so it's cleanly
    // renderable in isolation with only props.
    #[test]
    fn repo_card_uncloned_renders_repo_name_and_hint() {
        fn harness() -> Element {
            rsx! {
                RepoCard {
                    repo: "zernst3/agora".to_string(),
                    project_id: "proj-7".to_string(),
                    status: None,
                    on_linked: move |_| {},
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("zernst3/agora"), "repo name renders");
        assert!(html.contains("not cloned yet"), "uncloned detail renders");
        assert!(html.contains("Not cloned"), "the not-cloned hint renders");
        assert!(
            html.contains("Link to this folder"),
            "the link-existing-clone affordance renders on an uncloned repo"
        );
    }

    // GitPanel uses use_context::<Signal<Vec<Toast>>> and three use_resource fetches.
    // The fetches are pending on first SSR render (so the loading/empty branches show),
    // but the static section scaffolding (labels, buttons, placeholders) renders. The
    // harness MUST provide the toast context or the component panics.
    #[test]
    fn git_panel_renders_static_section_scaffold() {
        fn harness() -> Element {
            use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
            rsx! {
                GitPanel {
                    repo: "zernst3/agora".to_string(),
                    project_id: "proj-7".to_string(),
                }
            }
        }
        let mut vdom = VirtualDom::new(harness);
        vdom.rebuild_in_place();
        let html = dioxus_ssr::render(&vdom);
        assert!(html.contains("git-panel"), "panel root renders");
        // The scoped repo is echoed at the top of the sync/git area (not just the checkout head).
        assert!(
            html.contains("git-panel-repo"),
            "repo header renders in the git panel"
        );
        assert!(
            html.contains("zernst3/agora"),
            "the scoped repo slug renders in the git-panel repo header"
        );
        // The branch/commit filter inputs render above their respective lists.
        assert!(
            html.contains("Filter branches…"),
            "the branch filter input renders"
        );
        assert!(
            html.contains("Search commits…"),
            "the commit search input renders"
        );
        assert!(html.contains("Branches"), "branches section label renders");
        assert!(html.contains("Commit"), "commit section label renders");
        assert!(html.contains("Recent commits"), "log section label renders");
        // Resources are pending on first render → the empty-state branches show.
        assert!(
            html.contains("No local branches (clone / update first)."),
            "empty branch list hint renders while branches fetch is pending"
        );
        assert!(
            html.contains("No commits yet."),
            "empty log hint renders while log fetch is pending"
        );
    }

    // ── Delivery controls on a client engagement (#785), Tier 3 ──────────────────────────────

    use crate::delivery_notice::click_support::{
        assert_refused_and_nothing_else_sent, escaped, posts, refusal_body, Mounted,
    };
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn git_panel_page() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! { GitPanel { repo: "acme/app".to_string(), project_id: "proj-7".to_string() } }
    }

    fn repo_card_page() -> Element {
        use_context_provider(|| Signal::new(Vec::<crate::toast::Toast>::new()));
        rsx! {
            RepoCard {
                repo: "acme/app".to_string(),
                project_id: "proj-7".to_string(),
                status: Some(checkout_with(present_source("abc1234", "abc1234", None, true))),
                on_linked: move |_| {},
            }
        }
    }

    /// A stub server that answers the git panel's reads and `route` with `answer`.
    async fn stub_for(route: &str, answer: ResponseTemplate) -> MockServer {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/projects/proj-7/git/branches"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "ok": true, "current": "main", "branches": ["main"],
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path(route.to_string()))
            .respond_with(answer)
            .mount(&server)
            .await;
        server
    }

    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn clicking_push_on_a_client_engagement_shows_the_notice_and_sends_nothing_more() {
        let server = stub_for(
            "/api/projects/proj-7/git/push",
            ResponseTemplate::new(409).set_body_json(refusal_body()),
        )
        .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(git_panel_page);
        page.until("the current branch", |h| h.contains("git-branch current"))
            .await;
        assert!(
            !page
                .html()
                .contains(&escaped(crate::delivery_notice::NOTICE)),
            "no notice before the click"
        );
        page.click("push");
        assert_refused_and_nothing_else_sent(
            &mut page,
            &server,
            "push",
            "/api/projects/proj-7/git/push",
        )
        .await;
        // The control stays visible and enabled, and no failure toast text replaced the notice.
        let html = page.html();
        assert!(html.contains(">Push<"), "{html}");
        assert!(!html.contains("Push failed"), "{html}");
    }

    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn clicking_push_on_an_internal_project_pushes_and_shows_no_notice() {
        let server = stub_for(
            "/api/projects/proj-7/git/push",
            ResponseTemplate::new(200).set_body_json(serde_json::json!({ "ok": true })),
        )
        .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(git_panel_page);
        page.until("the current branch", |h| h.contains("git-branch current"))
            .await;
        page.click("push");
        page.pump(300).await;
        assert_eq!(posts(&server).await.len(), 1);
        assert!(!page.html().contains("delivery-notice"), "{}", page.html());
    }

    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn clicking_ship_on_a_client_engagement_shows_the_notice_and_sends_nothing_more() {
        let server = stub_for(
            "/api/projects/proj-7/ship",
            ResponseTemplate::new(409).set_body_json(refusal_body()),
        )
        .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(repo_card_page);
        page.pump(200).await;
        page.click("ship");
        assert_refused_and_nothing_else_sent(
            &mut page,
            &server,
            "ship",
            "/api/projects/proj-7/ship",
        )
        .await;
        let html = page.html();
        assert!(
            html.contains("Ship (push + PR)"),
            "the control stays: {html}"
        );
        assert!(!html.contains("ship failed"), "{html}");
        assert!(!html.contains("Opened PR"), "{html}");
    }

    #[tokio::test(flavor = "current_thread")]
    #[serial_test::serial(process_env)]
    async fn clicking_ship_on_an_internal_project_opens_the_pull_request_with_no_notice() {
        let server = stub_for(
            "/api/projects/proj-7/ship",
            ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "pr_url": "https://github.com/acme/app/pull/9",
            })),
        )
        .await;
        let _env = camerata_test_env::EnvGuard::set("CAMERATA_BFF_URL", server.uri());
        let mut page = Mounted::mount(repo_card_page);
        page.pump(200).await;
        page.click("ship");
        let html = page.until("the PR link", |h| h.contains("pull/9")).await;
        assert!(!html.contains("delivery-notice"), "{html}");
    }
}
